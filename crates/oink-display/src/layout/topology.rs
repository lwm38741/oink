//! Display coordinates and per-source scaling. Motion uses native monitors only.
use super::{
    EffectiveLayout, EffectiveScreen, EffectiveSettings, Layout, OwnerLayoutPreferences, ScreenId, ScreenPlacement,
    ScreenPos,
};
use oink_foundation::{DeviceId, Point, Rect};
use std::collections::HashMap;

/// 半开矩形右、下边界内缩的距离（plane）。
const EPS: f64 = 1e-6 / 686.0;
/// 按屏幕比例模式的参考对角线（plane，约 27 寸）。只影响 `reference_per_native_unit` 的绝对值，不影响手感。
pub(super) const PROPORTIONAL_REFERENCE_DIAGONAL: f64 = 1.0;
#[derive(Clone, Debug)]
pub struct Topology {
    screens: Vec<EffectiveScreen>,
    index: HashMap<ScreenId, usize>,
    active: Vec<bool>,
    /// 视平面 plane / 手部 plane。
    scale: Vec<f64>,
    settings: EffectiveSettings,
    source_origins: HashMap<DeviceId, Point>,
    source_scales: HashMap<ScreenId, f64>,
}

impl Topology {
    /// 编译，所有设备都视为在线。无效的放置（尺寸非正、非有限值）被忽略。
    pub fn new(layout: &Layout, owners: &std::collections::BTreeMap<DeviceId, OwnerLayoutPreferences>) -> Self {
        Self::with_online(layout, owners, |_| true)
    }

    /// 编译，只有 `online` 返回 `true` 的设备的屏幕启用。调用方（`core`）在设备连接、断开时
    /// 重新编译；本机要算在线。
    pub fn with_online(
        layout: &Layout,
        owners: &std::collections::BTreeMap<DeviceId, OwnerLayoutPreferences>,
        online: impl Fn(&DeviceId) -> bool,
    ) -> Self {
        Self::from_effective(&layout.effective(owners), online)
    }

    pub fn from_effective(layout: &EffectiveLayout, online: impl Fn(&DeviceId) -> bool) -> Self {
        let screens: Vec<_> = layout.screens().iter().filter(|s| s.is_valid()).cloned().collect();
        let active: Vec<bool> = screens.iter().map(|s| s.enabled && online(&s.id.device)).collect();
        let st = layout.settings();
        let scale = screens.iter().map(super::plane_gain).collect();
        let index = screens.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        Self {
            screens,
            index,
            active,
            scale,
            settings: st.clone(),
            source_origins: layout.source_origins.clone(),
            source_scales: layout.source_scales.clone(),
        }
    }

    /// 这块屏幕是否启用（启用且所属设备在线）。未知屏幕为 `false`。
    pub fn is_active(&self, id: &ScreenId) -> bool {
        self.index.get(id).is_some_and(|&i| self.active[i])
    }

    pub fn screens(&self) -> &[EffectiveScreen] {
        &self.screens
    }

    pub fn screen(&self, id: &ScreenId) -> Option<&EffectiveScreen> {
        self.index.get(id).map(|&i| &self.screens[i])
    }

    pub fn settings(&self) -> &EffectiveSettings {
        &self.settings
    }

    pub fn contains_device(&self, device: DeviceId) -> bool {
        self.screens
            .iter()
            .zip(&self.active)
            .any(|(s, active)| *active && s.id.device == device)
    }

    /// Hiding a screen does not require changing the device's focus holder.
    pub fn source_requires_target(&self, _device: DeviceId) -> bool {
        false
    }
    /// Stored anchor used only to choose a destination for an input source.
    pub fn source_origin(&self, device: DeviceId) -> Option<Point> {
        self.source_origins.get(&device).copied()
    }
    pub fn source_reference_per_native_unit(&self, id: &ScreenId) -> Option<f64> {
        self.source_scales.get(id).copied()
    }

    /// 本机坐标 → 视平面 plane（不裁剪）。未知屏幕为 `None`。
    pub fn to_plane(&self, pos: &ScreenPos) -> Option<Point> {
        Some(self.screen(&pos.screen)?.local_to_plane(pos.local))
    }

    /// 视平面 plane → 该屏幕的本机坐标，先裁剪到屏幕范围内（结果一定在 `DisplayInfo::bounds` 内）。
    ///
    /// 本机坐标是连续值；平台实现换成整数像素时应向下取整（右、下边界是开区间）。
    pub fn from_plane(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        let s = self.screen(screen)?;
        Some(to_local_clamped(s, plane))
    }

    /// Extrapolate a plane point into this screen's native coordinates without
    /// clipping. Geometry callers must retain off-screen direction until after
    /// intersection; ordinary pointer placement continues to use `from_plane`.
    pub fn from_plane_unclamped(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        Some(self.screen(screen)?.plane_to_local(plane))
    }

    /// 手部 plane / 本机坐标单位（含按屏增益与速度模式）。源机把截获的位移乘以它得到 `step` 的输入；
    /// x、y 比例不同时取几何平均。
    pub fn reference_per_native_unit(&self, screen: &ScreenId) -> Option<f64> {
        let &i = self.index.get(screen)?;
        let (sx, sy) = self.screens[i].physical_scale();
        Some((sx * sy).sqrt() / self.scale[i])
    }

    /// 视平面 plane / 手部 plane（按屏增益 × 速度模式系数）。
    pub fn plane_gain(&self, screen: &ScreenId) -> Option<f64> {
        self.index.get(screen).map(|&i| self.scale[i])
    }

    /// 这个点（plane）落在哪块参与的屏幕上。编辑器的命中测试用 [`Layout::screen_at`]（含离线屏幕）。
    pub fn screen_at(&self, plane: Point) -> Option<&ScreenId> {
        self.screens
            .iter()
            .zip(&self.active)
            .find(|(s, a)| **a && s.rect.contains(plane))
            .map(|(s, _)| &s.id)
    }

    /// The source-reference scale remains independent of this target-only factor.
    pub fn pointer_gain(&self, screen: &ScreenId, source: DeviceId) -> Option<f64> {
        Some(self.motion_gain(*self.index.get(screen)?, Some(source)))
    }

    fn motion_gain(&self, index: usize, source: Option<DeviceId>) -> f64 {
        let screen = &self.screens[index];
        self.scale[index]
            * if source.is_some_and(|source| source != screen.id.device) {
                screen.remote_gain
            } else {
                1.0
            }
    }
}

/// 把点限制在半开矩形 `[x, right) × [y, bottom)` 内。
fn clamp_in(r: &Rect, p: Point) -> Point {
    let x = if p.x.is_finite() { p.x } else { r.x };
    let y = if p.y.is_finite() { p.y } else { r.y };
    Point::new(
        x.clamp(r.x, (r.right() - EPS).max(r.x)),
        y.clamp(r.y, (r.bottom() - EPS).max(r.y)),
    )
}

fn to_local_clamped(s: &ScreenPlacement, plane: Point) -> Point {
    // 视平面的 EPS 换算到本机坐标后可能被舍入到边界上，再裁剪一次。
    clamp_local(&s.local, s.plane_to_local(clamp_in(&s.rect, plane)))
}

/// 把本机坐标限制在半开矩形内（已在内部的点原样返回）。
fn clamp_local(r: &Rect, l: Point) -> Point {
    let e = (r.w.abs().max(r.h.abs()) * 1e-12).max(1e-9);
    let x = if l.x.is_finite() { l.x } else { r.x };
    let y = if l.y.is_finite() { l.y } else { r.y };
    Point::new(
        x.clamp(r.x, (r.right() - e).max(r.x)),
        y.clamp(r.y, (r.bottom() - e).max(r.y)),
    )
}
