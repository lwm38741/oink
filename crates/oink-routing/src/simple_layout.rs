//! [`LayoutQuery`] 的简单实现：每块屏幕是视平面上的一个轴对齐矩形，本机坐标到视平面是缩放 + 平移。

use oink_foundation::{DeviceId, Point, Rect};

use crate::layout::{LayoutQuery, ScreenId, ScreenPos};

#[derive(Clone, Debug, PartialEq)]
pub struct SimpleScreen {
    pub id: ScreenId,
    /// 本机全局坐标中的矩形（`DisplayInfo::bounds`）。
    pub local: Rect,
    /// 视平面中的矩形（plane）。
    pub plane: Rect,
}

impl SimpleScreen {
    fn scale(&self) -> f64 {
        if self.local.w > 0.0 {
            self.plane.w / self.local.w
        } else {
            1.0
        }
    }

    fn local_to_plane(&self, p: Point) -> Point {
        let sx = self.plane.w / self.local.w;
        let sy = self.plane.h / self.local.h;
        Point::new(
            self.plane.x + (p.x - self.local.x) * sx,
            self.plane.y + (p.y - self.local.y) * sy,
        )
    }

    fn plane_to_local(&self, q: Point) -> Point {
        let sx = self.local.w / self.plane.w;
        let sy = self.local.h / self.plane.h;
        Point::new(
            self.local.x + (q.x - self.plane.x) * sx,
            self.local.y + (q.y - self.plane.y) * sy,
        )
    }
}

#[derive(Clone, Debug)]
pub struct SimpleLayout {
    screens: Vec<SimpleScreen>,
}

impl Default for SimpleLayout {
    fn default() -> Self {
        Self { screens: Vec::new() }
    }
}

impl SimpleLayout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_screen(&mut self, id: ScreenId, local: Rect, plane: Rect) -> &mut Self {
        self.screens.retain(|s| s.id != id);
        self.screens.push(SimpleScreen { id, local, plane });
        self
    }

    pub fn screens(&self) -> &[SimpleScreen] {
        &self.screens
    }

    fn find(&self, id: &ScreenId) -> Option<usize> {
        self.screens.iter().position(|s| &s.id == id)
    }
}

impl LayoutQuery for SimpleLayout {
    fn focus_candidates(&self, from: DeviceId) -> Vec<ScreenPos> {
        let mut screens: Vec<_> = self.screens.iter().filter(|screen| screen.id.device != from).collect();
        screens.sort_by(|a, b| a.id.device.cmp(&b.id.device).then(a.id.display.cmp(&b.id.display)));
        screens
            .into_iter()
            .map(|screen| ScreenPos::new(screen.id.clone(), screen.local.center()))
            .collect()
    }

    fn contains_device(&self, device: DeviceId) -> bool {
        self.screens.iter().any(|s| s.id.device == device)
    }
    fn to_plane(&self, pos: &ScreenPos) -> Option<Point> {
        self.find(&pos.screen)
            .map(|i| self.screens[i].local_to_plane(pos.local))
    }

    fn from_plane(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        self.find(screen).map(|i| {
            let screen = &self.screens[i];
            let plane = Point::new(
                if plane.x.is_finite() { plane.x } else { screen.plane.x },
                if plane.y.is_finite() { plane.y } else { screen.plane.y },
            );
            screen.local.clamp(screen.plane_to_local(screen.plane.clamp(plane)))
        })
    }

    fn from_plane_unclamped(&self, screen: &ScreenId, plane: Point) -> Option<Point> {
        self.find(screen).map(|i| self.screens[i].plane_to_local(plane))
    }

    fn reference_per_native_unit(&self, screen: &ScreenId) -> Option<f64> {
        self.find(screen).map(|i| self.screens[i].scale())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    /// Example: 上方 600/686 reference units 宽的屏幕，下方两块 250/686 reference units 宽的屏幕居中放置、间隔 20/686 reference units。
    fn three() -> SimpleLayout {
        let mut l = SimpleLayout::new();
        l.add_screen(
            ScreenId::new(dev(1), "top"),
            Rect::new(0.0, 0.0, 2400.0, 1000.0),
            Rect::new(0.0 / 686.0, 0.0 / 686.0, 600.0 / 686.0, 250.0 / 686.0),
        );
        l.add_screen(
            ScreenId::new(dev(2), "bl"),
            Rect::new(0.0, 0.0, 1000.0, 600.0),
            Rect::new(40.0 / 686.0, 260.0 / 686.0, 250.0 / 686.0, 150.0 / 686.0),
        );
        l.add_screen(
            ScreenId::new(dev(3), "br"),
            Rect::new(0.0, 0.0, 1000.0, 600.0),
            Rect::new(310.0 / 686.0, 260.0 / 686.0, 250.0 / 686.0, 150.0 / 686.0),
        );
        l
    }

    #[test]
    fn roundtrip_plane() {
        let l = three();
        let p = ScreenPos::new(ScreenId::new(dev(2), "bl"), Point::new(500.0, 300.0));
        let plane = l.to_plane(&p).unwrap();
        assert!((plane.x - 165.0 / 686.0).abs() < 1e-12 && (plane.y - 335.0 / 686.0).abs() < 1e-12);
        let back = l.from_plane(&p.screen, plane).unwrap();
        assert!((back.x - p.local.x).abs() < 1e-9 && (back.y - p.local.y).abs() < 1e-9);
    }
}
