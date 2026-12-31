//! [`LayoutQuery`] 的正式实现：适配「屏幕与布局」的 [`oink_display::layout`]（calib 负责）。
//!
//! - [`TopologyLayout`]：把编译好的 [`Topology`] 包成 [`LayoutQuery`]（ID 与结果类型的转换；
//!   `Topology` 对未知屏幕返回 `None` 时原地不动）。
//! - [`LayoutModel`]：路由持有的布局数据——各设备的显示器、用户编辑过的布局、在线设备集合，
//!   任何一项变化后重新编译出 [`TopologyLayout`]（配置模块发布给路由）。
//!

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use oink_display::layout::{self as dl, Layout, Topology};
use oink_foundation::display::DisplayInfo;
use oink_foundation::{DeviceId, Point};

use crate::layout::{LayoutQuery, ScreenId, ScreenPos};

fn to_dl_id(id: &ScreenId) -> dl::ScreenId {
    dl::ScreenId::new(id.device, id.display.clone())
}

fn from_dl_id(id: dl::ScreenId) -> ScreenId {
    ScreenId::new(id.device, id.display)
}

fn to_dl_pos(p: &ScreenPos) -> dl::ScreenPos {
    dl::ScreenPos {
        screen: to_dl_id(&p.screen),
        local: p.local,
    }
}

/// [`Topology`] 的 [`LayoutQuery`] 适配。
#[derive(Clone, Debug)]
pub struct TopologyLayout {
    topo: Arc<Topology>,
    online: Option<Arc<BTreeSet<DeviceId>>>,
}

impl TopologyLayout {
    pub fn new(topo: Topology) -> Self {
        Self {
            topo: Arc::new(topo),
            online: None,
        }
    }

    /// 直接从布局数据编译（不做在线过滤）。
    pub fn from_layout(layout: &Layout, owners: &BTreeMap<DeviceId, dl::OwnerLayoutPreferences>) -> Self {
        Self::new(Topology::new(layout, owners))
    }

    pub fn from_effective(layout: &dl::EffectiveLayout, online: impl Fn(&DeviceId) -> bool) -> Self {
        Self::new(Topology::from_effective(layout, online))
    }

    /// Apply input-owner availability to precompiled portals without changing geometry.
    pub fn with_online(&self, online: BTreeSet<DeviceId>) -> Self {
        Self {
            topo: self.topo.clone(),
            online: Some(Arc::new(online)),
        }
    }

    fn online(&self, device: &DeviceId) -> bool {
        self.online.as_ref().is_none_or(|online| online.contains(device))
    }

    pub fn input_online(&self, device: DeviceId) -> bool {
        self.online(&device)
    }
    pub fn topology(&self) -> &Topology {
        &self.topo
    }
}

impl LayoutQuery for TopologyLayout {
    fn contains_device(&self, device: DeviceId) -> bool {
        self.topo.contains_device(device)
    }
    fn source_requires_target(&self, device: DeviceId) -> bool {
        self.topo.source_requires_target(device)
    }
    fn source_reference_per_native_unit(&self, screen: &ScreenId) -> Option<f64> {
        self.topo.source_reference_per_native_unit(&to_dl_id(screen))
    }
    fn focus_candidates(&self, from: DeviceId) -> Vec<ScreenPos> {
        let origin = self.topo.source_origin(from).unwrap_or(Point::new(0., 0.));
        let mut screens: Vec<_> = self
            .topo
            .screens()
            .iter()
            .filter(|s| s.id.device != from && self.topo.is_active(&s.id) && self.online(&s.id.device))
            .collect();
        screens.sort_by(|a, b| {
            let distance = |s: &dl::ScreenPlacement| {
                let p = s.rect.center();
                (p.x - origin.x).hypot(p.y - origin.y)
            };
            distance(a)
                .total_cmp(&distance(b))
                .then(a.id.device.cmp(&b.id.device))
                .then(a.id.display.cmp(&b.id.display))
        });
        screens
            .into_iter()
            .map(|s| ScreenPos::new(from_dl_id(s.id.clone()), s.local.center()))
            .collect()
    }
    fn pointer_destination(&self, from: DeviceId, target: DeviceId) -> Option<ScreenPos> {
        // Preserve the existing enabled-screen choice on mixed-visibility devices.
        self.focus_candidates(from)
            .into_iter()
            .find(|p| p.screen.device == target)
            .or_else(|| {
                let origin = self.topo.source_origin(from).unwrap_or(Point::new(0., 0.));
                self.topo
                    .screens()
                    .iter()
                    .filter(|s| s.id.device == target && !s.enabled && self.online(&target))
                    .min_by(|a, b| {
                        let distance = |s: &dl::ScreenPlacement| {
                            let p = s.rect.center();
                            (p.x - origin.x).hypot(p.y - origin.y)
                        };
                        distance(a)
                            .total_cmp(&distance(b))
                            .then(a.id.display.cmp(&b.id.display))
                    })
                    .map(|s| ScreenPos::new(from_dl_id(s.id.clone()), s.local.center()))
            })
    }
    fn remote_pointer_gain(&self, screen: &ScreenId, source: DeviceId) -> f64 {
        if source == screen.device {
            1.0
        } else {
            self.topo.screen(&to_dl_id(screen)).map_or(1.0, |s| s.remote_gain)
        }
    }
    fn display_topology(&self) -> Option<&Topology> {
        Some(&self.topo)
    }

    fn to_plane(&self, pos: &ScreenPos) -> Option<Point> {
        self.topo.to_plane(&to_dl_pos(pos))
    }

    fn from_plane(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        self.topo.from_plane(&to_dl_id(screen), plane)
    }

    fn from_plane_unclamped(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        self.topo.from_plane_unclamped(&to_dl_id(screen), plane)
    }

    fn reference_per_native_unit(&self, screen: &ScreenId) -> Option<f64> {
        self.topo.reference_per_native_unit(&to_dl_id(screen))
    }
}

/// 路由用的布局数据：已知设备的显示器、布局（自动排列或用户编辑过的）、在线设备集合。
#[derive(Clone, Debug, Default)]
pub struct LayoutModel {
    layout: Layout,
    /// 各设备最近一次通告的显示器。
    displays: BTreeMap<DeviceId, Vec<DisplayInfo>>,
    online: BTreeSet<DeviceId>,
    /// `true`：尚未采用共享布局或用户编辑。新显示器增量加入，已有屏幕不重排。
    /// 用户编辑过（[`LayoutModel::set_layout`]）之后为 `false`，变化按 [`Layout::sync_device`] 增量处理。
    auto: bool,
    /// 本机设备（[`LayoutModel::set_local`]）。非自动模式下只有本机的显示器会改动布局数据：每台设备
    /// 只负责把**自己的**屏幕合进共享布局并发布新版本，别的设备的显示器只记下来，等它的主人发布。
    /// 这样同一个布局版本在组内每台设备上都完全相同（接收方只采用、不再变换）。`None`：不区分（测试）。
    local: Option<DeviceId>,
}

impl LayoutModel {
    /// 初始排列：新设备依次放到已有屏幕右边，不重排已经存在的屏幕。
    pub fn auto() -> Self {
        Self {
            auto: true,
            ..Self::default()
        }
    }

    /// 使用给定的布局（用户编辑或加载的）。之后新出现的设备按 [`Layout::sync_device`] 放到右边。
    pub fn from_layout(layout: Layout) -> Self {
        Self {
            layout,
            auto: false,
            ..Self::default()
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn is_auto(&self) -> bool {
        self.auto
    }

    pub fn online(&self) -> &BTreeSet<DeviceId> {
        &self.online
    }

    /// 设定本机设备（见字段说明）。
    pub fn set_local(&mut self, device: DeviceId) {
        self.local = Some(device);
    }

    /// 非自动模式下 `device` 的显示器是否由本机合进布局。
    fn owns(&self, device: DeviceId) -> bool {
        self.local.is_none_or(|me| me == device)
    }

    /// 替换为用户编辑后的（或从其他设备同步来的）布局，之后不再自动重排。
    ///
    /// 布局原样采用；随后只把**本机**的显示器按 [`Layout::sync_device`] 合进去（例如收到的布局里还没有
    /// 本机的屏幕，或本机的分辨率已经变了）。返回合并后的布局与 `layout` 是否不同——不同时调用方
    /// 要以新版本发布。
    pub fn set_layout(&mut self, layout: Layout) -> bool {
        self.layout = layout.clone();
        self.auto = false;
        for (d, displays) in &self.displays {
            if self.local.is_none_or(|me| me == *d) {
                self.layout.sync_device(*d, displays);
            }
        }
        self.layout != layout
    }

    /// 修改布局数据（界面编辑），之后不再自动重排。
    pub fn edit(&mut self, f: impl FnOnce(&mut Layout)) {
        f(&mut self.layout);
        self.auto = false;
    }

    /// 某台设备的显示器列表（本机启动 / 变化时，或收到对端的显示事实）。
    /// 返回布局是否变化。
    pub fn set_device_displays(&mut self, device: DeviceId, displays: Vec<DisplayInfo>) -> bool {
        if self.displays.get(&device) == Some(&displays) {
            return false;
        }
        if self.auto || self.owns(device) {
            self.layout.sync_device(device, &displays);
            self.displays.insert(device, displays);
        } else {
            // 别的设备的屏幕由它自己合进布局并发布（见 `local`）：这里只记下来。
            self.displays.insert(device, displays);
            return false;
        }
        true
    }

    /// 设备离开设备组：删除它的所有屏幕。
    pub fn remove_device(&mut self, device: DeviceId) {
        self.displays.remove(&device);
        self.layout.remove_device(device);
    }

    /// 更新在线设备集合（本机也要包含在内）。返回是否变化。
    pub fn set_online(&mut self, online: BTreeSet<DeviceId>) -> bool {
        if self.online == online {
            return false;
        }
        self.online = online;
        true
    }

    /// 编译：离线设备的屏幕视为不存在（`Layout::topology_online`）。
    pub fn compile(&self, owners: &BTreeMap<DeviceId, dl::OwnerLayoutPreferences>) -> TopologyLayout {
        TopologyLayout::new(self.layout.topology_online(owners, |d| self.online.contains(d)))
    }

    /// 给界面的绘制数据（离线设备的屏幕画成熄屏）。
    pub fn view(&self, owners: &BTreeMap<DeviceId, dl::OwnerLayoutPreferences>) -> dl::LayoutView {
        self.layout.view(owners, |d| self.online.contains(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oink_foundation::{Rect, Size};

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn display(key: &str, w: f64, h: f64, plane: (f64, f64)) -> DisplayInfo {
        DisplayInfo {
            key: key.into(),
            name: key.into(),
            bounds: Rect::new(0.0, 0.0, w, h),
            pixel_width: w as u32,
            pixel_height: h as u32,
            reference_extent: Some(Size::new(plane.0 / 686.0, plane.1 / 686.0)),
            rotation_deg: 0,
            is_primary: true,
            is_builtin: false,
            is_virtual: false,
        }
    }

    fn model3() -> LayoutModel {
        let mut m = LayoutModel::auto();
        m.set_device_displays(dev(1), vec![display("a", 1000.0, 1000.0, (300.0, 300.0))]);
        m.set_device_displays(dev(2), vec![display("x", 1000.0, 1000.0, (300.0, 300.0))]);
        m.set_device_displays(dev(3), vec![display("c", 1000.0, 1000.0, (300.0, 300.0))]);
        m
    }

    #[test]
    fn initial_layout_updates_do_not_repack_existing_screens() {
        let mut m = LayoutModel::auto();
        m.set_device_displays(dev(3), vec![display("c", 1000.0, 1000.0, (300.0, 300.0))]);
        let original = m.layout().screens[0].rect;
        m.set_device_displays(dev(1), vec![display("a", 1000.0, 1000.0, (300.0, 300.0))]);
        assert_eq!(m.layout().screens[0].rect, original);
        assert_eq!(m.layout().screens[1].rect.x, original.right());
        m.set_device_displays(dev(3), vec![]);
        assert_eq!(m.layout().screens[0].rect.x, original.right());
    }

    #[test]
    fn pointer_destination_uses_hidden_geometry_and_preserves_visible_candidates() {
        let mut model = model3();
        model.set_online([dev(1), dev(2), dev(3)].into());
        let owners = [(
            dev(2),
            dl::OwnerLayoutPreferences {
                screen_shared: false,
                ..Default::default()
            },
        )]
        .into();
        let query = model.compile(&owners);
        assert!(!query.contains_device(dev(2)));
        assert!(query.focus_candidates(dev(1)).iter().all(|p| p.screen.device != dev(2)));
        let landing = query.pointer_destination(dev(1), dev(2)).unwrap();
        assert_eq!(
            landing,
            ScreenPos::new(ScreenId::new(dev(2), "x"), Point::new(500., 500.))
        );
        assert_eq!(
            query.pointer_destination(dev(1), dev(3)),
            query.focus_candidates(dev(1)).into_iter().next()
        );
        assert!(
            query
                .with_online([dev(1), dev(3)].into())
                .pointer_destination(dev(1), dev(2))
                .is_none()
        );
        assert!(query.pointer_destination(dev(1), dev(99)).is_none());
    }

    #[test]
    fn pointer_destination_prefers_visible_screen_then_sorts_hidden_centres() {
        let mut d = display("near", 1000., 600., (300., 180.));
        d.bounds = Rect::new(-1000., -200., 1000., 600.);
        let far = display("far", 1000., 600., (300., 180.));
        let layout = Layout::auto(&[
            (dev(1), vec![display("source", 1000., 600., (300., 180.))]),
            (dev(2), vec![d.clone(), far]),
        ]);
        let owner = dl::OwnerLayoutPreferences {
            screens: [(
                "near".into(),
                dl::ScreenPreference {
                    enabled: false,
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        };
        let query = TopologyLayout::from_layout(&layout, &[(dev(2), owner.clone())].into());
        let enabled = query
            .focus_candidates(dev(1))
            .into_iter()
            .find(|p| p.screen.device == dev(2));
        assert_eq!(query.pointer_destination(dev(1), dev(2)), enabled);
        assert_eq!(enabled.unwrap().screen.display, "far");
        let query = TopologyLayout::from_layout(
            &layout,
            &[(
                dev(2),
                dl::OwnerLayoutPreferences {
                    screen_shared: false,
                    ..owner
                },
            )]
            .into(),
        );
        let landing = query.pointer_destination(dev(1), dev(2)).unwrap();
        assert_eq!(landing.screen.display, "near");
        assert_eq!(landing.local, d.bounds.center());
    }

    #[test]
    fn user_layout_keeps_positions_on_display_change() {
        let mut m = model3();
        let mut l = m.layout().clone();
        l.move_screen(&dl::ScreenId::new(dev(3), "c"), Point::new(0.0, 400.0));
        m.set_layout(l);
        assert!(!m.is_auto());
        // 无重叠的手动位置与间隙原样保留。
        let pos_c = |m: &LayoutModel| {
            let c = m.layout().screens.iter().find(|s| s.id.device == dev(3)).unwrap();
            (c.rect.x, c.rect.y)
        };
        let before = pos_c(&m);
        // 设备 1 的分辨率变了：其他设备的位置不动。
        m.set_device_displays(dev(1), vec![display("a", 2000.0, 2000.0, (300.0, 300.0))]);
        assert_eq!(pos_c(&m), before);
        // 相同的显示器列表不算变化。
        assert!(!m.set_device_displays(dev(1), vec![display("a", 2000.0, 2000.0, (300.0, 300.0))]));
    }

    #[test]
    fn conversions_match_topology() {
        let mut m = model3();
        m.set_online([dev(1), dev(2), dev(3)].into());
        let q = m.compile(&Default::default());
        let id = ScreenId::new(dev(2), "x");
        assert!((q.reference_per_native_unit(&id).unwrap() - 0.3 / 686.0).abs() < 1e-9);
        let p = ScreenPos::new(id.clone(), Point::new(500.0, 500.0));
        let plane = q.to_plane(&p).unwrap();
        let back = q.from_plane(&id, plane).unwrap();
        assert!((back.x - p.local.x).abs() < 1e-9 && (back.y - p.local.y).abs() < 1e-9);
    }

    /// 非自动模式下只有本机的显示器改动布局：收到的布局原样采用，别的设备的显示器只记下来。
    #[test]
    fn only_local_displays_change_a_shared_layout() {
        let shared = model3().layout().clone();
        let mut m = LayoutModel::from_layout(Layout::default());
        m.set_local(dev(1));
        // 别的设备（3）的分辨率变了：布局数据不动（等设备 3 自己发布）。
        assert!(!m.set_device_displays(dev(3), vec![display("c", 2000.0, 2000.0, (300.0, 300.0))]));
        // 采用收到的布局：设备 3 的新显示器不合进去，结果与收到的完全相同。
        assert!(!m.set_layout(shared.clone()));
        assert_eq!(m.layout(), &shared);
        // 本机（1）的显示器变了：合进去，布局随之改变（调用方发布新版本）。
        assert!(m.set_device_displays(dev(1), vec![display("a", 2000.0, 2000.0, (400.0, 400.0))]));
        assert_ne!(m.layout(), &shared);
        // 收到的布局里还没有本机的屏幕：采用后补上本机的屏幕，报告「与收到的不同」。
        let mut without_me = shared.clone();
        without_me.screens.retain(|s| s.id.device != dev(1));
        assert!(m.set_layout(without_me.clone()));
        assert!(m.layout().screens.iter().any(|s| s.id.device == dev(1)));
    }
}
