use super::*;
use oink_foundation::Size;
use proptest::prelude::*;

const A: DeviceId = DeviceId([1; 32]);
const B: DeviceId = DeviceId([2; 32]);
const X: DeviceId = DeviceId([3; 32]);

fn sid(dev: DeviceId, key: &str) -> ScreenId {
    ScreenId::new(dev, key)
}

/// 本机坐标 = 视平面 plane × `upm`（每 plane 的本机单位）的屏幕。
fn screen(dev: DeviceId, key: &str, rect: Rect, upm: f64) -> ScreenPlacement {
    ScreenPlacement {
        id: sid(dev, key),
        name: key.into(),
        local: Rect::new(rect.x * upm, rect.y * upm, rect.w * upm, rect.h * upm),
        rect,
        size_source: SizeSource::Manual,

        primary: false,
        builtin: false,
        device_hidden: false,
        screen_hidden: false,
        device_visibility_known: false,
        screen_visibility_known: false,
    }
}

fn layout(screens: Vec<ScreenPlacement>) -> Layout {
    Layout {
        screens,
        ..Default::default()
    }
}

/// 视平面 plane 位置 → ScreenPos。
fn at(t: &Topology, id: &ScreenId, plane: Point) -> ScreenPos {
    ScreenPos {
        screen: id.clone(),
        local: t.from_plane(id, plane).unwrap(),
    }
}

fn plane(t: &Topology, p: &ScreenPos) -> Point {
    t.to_plane(p).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < (1e-6 / 686.0)
}

/// 浮点位置比较。
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < (1e-3 / 686.0)
}

fn rect_of(l: &Layout, id: &ScreenId) -> Rect {
    l.screen(id).unwrap().rect
}

fn display(key: &str, bounds: Rect, px: (u32, u32), plane: Option<(f64, f64)>) -> DisplayInfo {
    DisplayInfo {
        key: key.into(),
        name: key.into(),
        bounds,
        pixel_width: px.0,
        pixel_height: px.1,
        reference_extent: plane.map(|(w, h)| Size::new(w, h)),
        rotation_deg: 0,
        is_primary: false,
        is_builtin: false,
        is_virtual: false,
    }
}

// ---------- 物理尺寸与自动排列 ----------

#[test]
fn physical_size_reported_estimated() {
    let good = display(
        "d",
        Rect::new(0.0, 0.0, 3840.0, 2160.0),
        (3840, 2160),
        Some(((597.0 / 686.0), (336.0 / 686.0))),
    );
    assert_eq!(estimate_reference_extent(&good).1, SizeSource::Reported);
    // 宽高比不对（投影仪常见的假尺寸）
    let bad = display(
        "d",
        Rect::new(0.0, 0.0, 3840.0, 2160.0),
        (3840, 2160),
        Some(((160.0 / 686.0), (160.0 / 686.0))),
    );
    let (s, src) = estimate_reference_extent(&bad);
    assert_eq!(src, SizeSource::Estimated);
    assert!((s.w - 3840.0 / 163.0 * (25.4 / 686.0)).abs() < (1e-9 / 686.0));
    // 没有尺寸
    let none = display("d", Rect::new(0.0, 0.0, 1920.0, 1080.0), (1920, 1080), None);
    let (s, src) = estimate_reference_extent(&none);
    assert_eq!(src, SizeSource::Estimated);
    assert!(s.w > (450.0 / 686.0) && s.w < (560.0 / 686.0), "24 寸左右：{s:?}");
    // 零尺寸
    let zero = display("d", Rect::new(0.0, 0.0, 1920.0, 1080.0), (1920, 1080), Some((0.0, 0.0)));
    assert_eq!(estimate_reference_extent(&zero).1, SizeSource::Estimated);
}

#[test]
fn auto_arranges_within_device_by_system_layout() {
    // Mac：内建屏 1512×982 pt，外接 4K 27 寸（点坐标 1920×1080）放在内建屏正上方、偏右。
    let mut builtin = display(
        "builtin",
        Rect::new(0.0, 0.0, 1512.0, 982.0),
        (3024, 1964),
        Some(((302.0 / 686.0), (196.0 / 686.0))),
    );
    builtin.is_primary = true;
    builtin.is_builtin = true;
    let ext = display(
        "ext",
        Rect::new(300.0, -1080.0, 1920.0, 1080.0),
        (3840, 2160),
        Some(((597.0 / 686.0), (336.0 / 686.0))),
    );
    let l = Layout::auto(&[(A, vec![builtin, ext])]);
    let b = l.screen(&sid(A, "builtin")).unwrap();
    let e = l.screen(&sid(A, "ext")).unwrap();
    assert!(b.primary && b.builtin && !e.primary && !e.builtin);
    assert!(near(e.rect.bottom(), b.rect.y), "外接屏在内建屏正上方");
    // 共享边段 [300, 1512] 的中点 906 在两块屏上对应同一个 x（plane）。
    let xb = b.local_to_plane(Point::new(906.0, 0.0)).x;
    let xe = e.local_to_plane(Point::new(906.0, 0.0)).x;
    assert!(near(xb, xe));
    // 两块屏之间形成传送门
    let t = l.topology(&Default::default());
    let r = t
        .step(
            &at(&t, &sid(A, "builtin"), Point::new(xb, b.rect.y + (5.0 / 686.0))),
            (0.0, -(10.0 / 686.0)),
        )
        .unwrap();
    assert_eq!(r.to.screen, sid(A, "ext"));
}

#[test]
fn auto_places_devices_side_by_side_and_syncs() {
    let mut mac = display(
        "m",
        Rect::new(0.0, 0.0, 1512.0, 982.0),
        (3024, 1964),
        Some(((302.0 / 686.0), (196.0 / 686.0))),
    );
    mac.is_primary = true;
    let win = display(
        "w",
        Rect::new(0.0, 0.0, 3840.0, 2160.0),
        (3840, 2160),
        Some(((597.0 / 686.0), (336.0 / 686.0))),
    );
    let mut rdp = display("rdp", Rect::new(3840.0, 0.0, 1920.0, 1080.0), (1920, 1080), None);
    rdp.is_virtual = true;
    let mut l = Layout::auto(&[(A, vec![mac.clone()]), (B, vec![win.clone(), rdp])]);
    let m = l.screen(&sid(A, "m")).unwrap().clone();
    let w = l.screen(&sid(B, "w")).unwrap().clone();
    assert!(near(w.rect.x, m.rect.right()));
    let group = bbox(l.screens.iter().filter(|s| s.id.device == B).map(|s| s.rect)).unwrap();
    assert!(near(group.center().y, m.rect.center().y));
    let mut owners = BTreeMap::new();
    let mut owner = OwnerLayoutPreferences::default();
    owner.screens.insert(
        "rdp".into(),
        ScreenPreference {
            remote_gain: 1.0,
            enabled: false,
            ..Default::default()
        },
    );
    owners.insert(B, owner);
    assert!(l.overlaps().is_empty());
    // 虚拟屏不参与传送门
    let t = l.topology(&owners);
    assert!(t.edges().iter().all(|e| e.segments.iter().all(|s| match &s.kind {
        SegmentKind::Portal { to, .. } => to.display != "rdp",
        SegmentKind::Wall => true,
    })));

    // 断开 w → detached，其他屏幕不动；重新接上 → 恢复原位置
    l.sync_device(B, &[]);
    assert!(l.screen(&sid(B, "w")).is_none());
    assert_eq!(rect_of(&l, &sid(A, "m")), m.rect);
    l.sync_device(B, std::slice::from_ref(&win));
    assert!(near(rect_of(&l, &sid(B, "w")).x, w.rect.x));

    // 分辨率变化：估算尺寸的屏幕按新分辨率重估，规整后仍与 w 相接
    let mut mac2 = mac.clone();
    mac2.reference_extent = None;
    mac2.bounds = Rect::new(0.0, 0.0, 1800.0, 1169.0);
    l.sync_device(A, &[mac2]);
    let m2 = l.screen(&sid(A, "m")).unwrap().clone();
    assert_eq!(m2.size_source, SizeSource::Estimated);
    assert_eq!(m2.local.w, 1800.0);
    assert_eq!(rect_of(&l, &sid(B, "w")), w.rect);
    assert!(near(m2.rect.w, m.rect.w * 1800.0 / 1512.0));
    assert!(near(m2.rect.right(), rect_of(&l, &sid(B, "w")).x) || near(m2.rect.bottom(), rect_of(&l, &sid(B, "w")).y));
    assert!(l.overlaps().is_empty());

    l.remove_device(B);
    assert!(l.screens.iter().all(|s| s.id.device == A));
}

#[test]
fn sync_adds_new_screen_next_to_existing() {
    let mut p = display(
        "p",
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        (1920, 1080),
        Some(((527.0 / 686.0), (296.0 / 686.0))),
    );
    p.is_primary = true;
    let mut l = Layout::auto(&[(A, vec![p.clone()])]);
    // 只有一块屏幕时可以随意移动
    l.move_screen(&sid(A, "p"), Point::new(1000.0 / 686.0, 500.0 / 686.0));
    let s2 = display(
        "s",
        Rect::new(1920.0, 0.0, 1920.0, 1080.0),
        (1920, 1080),
        Some(((527.0 / 686.0), (296.0 / 686.0))),
    );
    l.sync_device(A, &[p, s2]);
    let s = l.screen(&sid(A, "s")).unwrap();
    assert!(
        near(s.rect.x, 1527.0 / 686.0) && near(s.rect.y, 500.0 / 686.0),
        "{:?}",
        s.rect
    );
}

// ---------- 规整 ----------

/// 布局示例（物理布局）：上方 600/686 reference units 宽，下方两块 250/686 reference units，居中，中间隔 20/686 reference units，
/// 与上屏间隔 15/686 reference units。
fn research_physical() -> Layout {
    layout(vec![
        screen(A, "top", Rect::new(0.0, 0.0, 600.0 / 686.0, 340.0 / 686.0), 3.0 * 686.0),
        screen(
            B,
            "l",
            Rect::new(40.0 / 686.0, 355.0 / 686.0, 250.0 / 686.0, 160.0 / 686.0),
            4.0 * 686.0,
        ),
        screen(
            B,
            "r",
            Rect::new(310.0 / 686.0, 355.0 / 686.0, 250.0 / 686.0, 160.0 / 686.0),
            4.0 * 686.0,
        ),
    ])
}

fn research_example() -> Layout {
    let mut l = research_physical();
    // Routing tests below intentionally exercise positive gap travel.
    l.repair_overlaps();
    l
}

#[test]
fn removing_a_computer_keeps_the_remaining_gaps() {
    // Auto-compaction follows only a canvas edit. A computer leaving the group
    // is not one, so its gap and unrelated gaps stay as they are.
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0., 0., 100., 100.), 1.),
        screen(B, "b", Rect::new(100., 0., 100., 100.), 1.),
        screen(X, "x", Rect::new(260., 0., 100., 100.), 1.),
    ]);
    let before = l.clone();
    l.remove_device(B);
    assert_eq!(l.screens, [before.screens[0].clone(), before.screens[2].clone()]);
}

#[test]
fn repair_grid_overlaps() {
    // 2×2 网格：边框间隙各不相同，右下有 5/686 reference units 的测量重叠（c、d 左右压住）。
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 600.0 / 686.0, 340.0 / 686.0), 3.0 * 686.0),
        screen(
            A,
            "b",
            Rect::new(620.0 / 686.0, 5.0 / 686.0, 600.0 / 686.0, 340.0 / 686.0),
            3.0 * 686.0,
        ),
        screen(
            B,
            "c",
            Rect::new(2.0 / 686.0, 370.0 / 686.0, 600.0 / 686.0, 340.0 / 686.0),
            3.0 * 686.0,
        ),
        screen(
            B,
            "d",
            Rect::new(597.0 / 686.0, 380.0 / 686.0, 600.0 / 686.0, 340.0 / 686.0),
            3.0 * 686.0,
        ),
    ]);
    l.repair_overlaps();
    let r = |k: &str| {
        let dev = if k == "a" || k == "b" { A } else { B };
        rect_of(&l, &sid(dev, k))
    };
    // Native overlaps within a computer are OS-owned and never rearranged.
    assert!(near(r("d").x, 597.0 / 686.0));
    assert!(near(r("b").x, 620.0 / 686.0));
    assert!(near(r("c").y, 370.0 / 686.0));
    assert!(r("d").y - r("b").bottom() > (1.0 / 686.0), "{:?} {:?}", r("b"), r("d"));
    // 沿边的相对位置不变（d 比 c 低 10/686 reference units）
    assert!(near(r("d").y - r("c").y, 10.0 / 686.0));
    assert!(l.overlaps().is_empty());
}

#[test]
fn overlap_repair_leaves_all_non_overlapping_positions_unchanged() {
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 300.0 / 686.0, 200.0 / 686.0), 2.0 * 686.0),
        screen(
            A,
            "b",
            Rect::new(300.0 / 686.0, 0.0, 300.0 / 686.0, 200.0 / 686.0),
            2.0 * 686.0,
        ),
        screen(
            B,
            "c",
            Rect::new(700.0 / 686.0, 10.0 / 686.0, 300.0 / 686.0, 200.0 / 686.0),
            2.0 * 686.0,
        ),
        screen(
            X,
            "far",
            Rect::new(3000.0 / 686.0, -(400.0 / 686.0), 500.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    let before = l.clone();
    l.repair_overlaps();
    assert_eq!(l, before);
    l.repair_overlaps_around(&sid(X, "far"));
    assert_eq!(l, before);
    l.remove_device(A);
    assert_eq!(l.screens.len(), 2);
    assert!(l.overlaps().is_empty());
}

#[test]
fn tiny_real_overlap_is_separated_only_by_its_depth_with_reference_pinned() {
    for pin in [sid(A, "a"), sid(B, "b")] {
        let mut l = layout(vec![
            screen(A, "a", Rect::new(0.0, 0.0, 600.0 / 686.0, 340.0 / 686.0), 3.0 * 686.0),
            screen(
                B,
                "b",
                Rect::new(80.0 / 686.0, 339.8 / 686.0, 400.0 / 686.0, 250.0 / 686.0),
                2.0 * 686.0,
            ),
        ]);
        let before = l.clone();
        l.repair_overlaps_around(&pin);
        assert_eq!(rect_of(&l, &pin), rect_of(&before, &pin));
        assert!(close(l.screens[0].rect.bottom(), l.screens[1].rect.y));
        for (a, b) in l.screens.iter().zip(&before.screens) {
            assert!(close(a.rect.x, b.rect.x));
            assert!((a.rect.y - b.rect.y).abs() <= (0.200001 / 686.0));
        }
        assert_no_overlap(&l).unwrap();
    }
}

// ---------- 传送门 ----------

fn gain_and_speed_modes() {
    let l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 600.0 / 686.0, 340.0 / 686.0), 3.0 * 686.0),
        screen(
            B,
            "tv",
            Rect::new(600.0 / 686.0, 0.0, 1200.0 / 686.0, 680.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    let mut owners = BTreeMap::new();
    let mut owner = OwnerLayoutPreferences::default();
    owner.screens.insert(
        "tv".into(),
        ScreenPreference {
            remote_gain: 1.0,
            gain: 2.0,
            ..Default::default()
        },
    );
    owners.insert(B, owner);
    let t = l.topology(&owners);
    assert!(close(
        t.reference_per_native_unit(&sid(A, "a")).unwrap(),
        (1.0 / 686.0) / 3.0
    ));
    assert!(close(t.reference_per_native_unit(&sid(B, "tv")).unwrap(), 0.25 / 686.0));
    // 从 a 右边 10/686 reference units 处向右 20 手部 plane：a 上走 10/686 reference units，剩余 10 手部 plane 在电视上 × 2 = 20/686 reference units。
    let r = t
        .step(
            &at(&t, &sid(A, "a"), Point::new(590.0 / 686.0, 100.0 / 686.0)),
            ((20.0 / 686.0), 0.0),
        )
        .unwrap();
    assert_eq!(r.to.screen, sid(B, "tv"));
    assert!(close(plane(&t, &r.to).x, 620.0 / 686.0));

    for id in [A, B] {
        owners.insert(
            id,
            OwnerLayoutPreferences {
                speed_mode: SpeedMode::ScreenProportional,
                ..Default::default()
            },
        );
    }
    let t = l.topology(&owners);
    // 按比例模式：电视对角线是 a 的两倍 → 同样的手部位移走两倍的视平面距离。
    let ka = t.plane_gain(&sid(A, "a")).unwrap();
    let kt = t.plane_gain(&sid(B, "tv")).unwrap();
    assert!(close(kt / ka, 2.0));
    let hand_a = (600.0 / 686.0) / ka;
    let r = t
        .step(
            &at(&t, &sid(B, "tv"), Point::new(600.0 / 686.0, 10.0 / 686.0)),
            (hand_a * 0.5, 0.0),
        )
        .unwrap();
    assert!(close(plane(&t, &r.to).x, (600.0 / 686.0) + (600.0 / 686.0)));
}

#[test]
fn plane_roundtrip_and_clamping() {
    let t = layout(vec![
        screen(A, "top", Rect::new(0.0, 0.0, 600.0 / 686.0, 340.0 / 686.0), 3.0 * 686.0),
        screen(
            B,
            "l",
            Rect::new(40.0 / 686.0, 340.0 / 686.0, 250.0 / 686.0, 160.0 / 686.0),
            4.0 * 686.0,
        ),
    ])
    .topology(&Default::default());
    let id = sid(B, "l");
    let pos = ScreenPos {
        screen: id.clone(),
        local: Point::new(200.0, 1400.0),
    };
    let plane = t.to_plane(&pos).unwrap();
    assert!(close(plane.x, 50.0 / 686.0) && close(plane.y, 350.0 / 686.0));
    let back = t.from_plane(&id, plane).unwrap();
    assert!(close(back.x, 200.0) && close(back.y, 1400.0));
    // 屏外的 plane 被裁剪进屏内
    let c = t.from_plane(&id, Point::new(-(1e9 / 686.0), 1e9 / 686.0)).unwrap();
    let s = t.screen(&id).unwrap();
    assert!(s.local.contains(c));
    let unknown = ScreenPos {
        screen: sid(B, "zz"),
        local: Point::default(),
    };
    assert!(t.to_plane(&unknown).is_none());
    assert!(t.step(&unknown, ((1.0 / 686.0), (1.0 / 686.0))).is_none());
}

fn three_in_a_row() -> Layout {
    layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0), 2.0 * 686.0),
        screen(
            X,
            "x",
            Rect::new(500.0 / 686.0, 0.0, 400.0 / 686.0, 300.0 / 686.0),
            3.0 * 686.0,
        ),
        screen(
            B,
            "b",
            Rect::new(900.0 / 686.0, 20.0 / 686.0, 500.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
    ])
}

fn move_screen_preserves_free_positions_and_only_resolves_overlap() {
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0), 2.0 * 686.0),
        screen(
            B,
            "b",
            Rect::new(500.0 / 686.0, 0.0, 400.0 / 686.0, 250.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    // 保留底边 40/686 reference units 的缝，x 也不吸附
    assert_eq!(
        l.drop_position(&sid(B, "b"), Point::new(70.0 / 686.0, 340.0 / 686.0)),
        Some(Point::new(70.0 / 686.0, 340.0 / 686.0))
    );
    // 接近中线也不对齐
    let dropped = l
        .drop_position(&sid(B, "b"), Point::new(60.0 / 686.0, 340.0 / 686.0))
        .unwrap();
    assert!(close(dropped.x, 60.0 / 686.0) && close(dropped.y, 340.0 / 686.0));
    // 接近左边也不对齐
    let dropped = l
        .drop_position(&sid(B, "b"), Point::new(8.0 / 686.0, 320.0 / 686.0))
        .unwrap();
    assert!(close(dropped.x, 8.0 / 686.0) && close(dropped.y, 320.0 / 686.0));
    // 拖到与 a 重叠的地方：贴到最近的一条边外面
    assert_eq!(
        l.drop_position(&sid(B, "b"), Point::new(450.0 / 686.0, 100.0 / 686.0)),
        Some(Point::new(500.0 / 686.0, 100.0 / 686.0))
    );
    // 拖到远处：保持原始放下位置
    let p = l
        .drop_position(&sid(B, "b"), Point::new(3000.0 / 686.0, 120.0 / 686.0))
        .unwrap();
    assert_eq!(p, Point::new(3000.0 / 686.0, 120.0 / 686.0));
    // 预览不修改布局
    let before = l.clone();
    let pv = l
        .preview_move(&sid(B, "b"), Point::new(70.0 / 686.0, 340.0 / 686.0))
        .unwrap();
    assert_eq!(l, before);
    assert!(l.move_screen(&sid(B, "b"), Point::new(70.0 / 686.0, 340.0 / 686.0)));
    assert_eq!(l, pv);
    let b = rect_of(&l, &sid(B, "b"));
    let a = rect_of(&l, &sid(A, "a"));
    assert_eq!(
        b,
        Rect::new(70.0 / 686.0, 340.0 / 686.0, 400.0 / 686.0, 250.0 / 686.0),
        "被拖的屏幕留在放下的位置"
    );
    assert_eq!(a, Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0));
    assert!(l.overlaps().is_empty());
    assert!(!l.move_screen(&sid(B, "zz"), Point::default()));
}

#[test]
fn moving_screen_out_of_a_row_preserves_the_hole() {
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0), 2.0 * 686.0),
        screen(
            X,
            "x",
            Rect::new(500.0 / 686.0, 0.0, 400.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
        screen(
            B,
            "b",
            Rect::new(900.0 / 686.0, 0.0, 500.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    // 把中间的 x 拖到 a 的下方
    l.move_screen(&sid(X, "x"), Point::new(50.0 / 686.0, 320.0 / 686.0));
    let (a, x, b) = (
        rect_of(&l, &sid(A, "a")),
        rect_of(&l, &sid(X, "x")),
        rect_of(&l, &sid(B, "b")),
    );
    assert!(near(b.x, 900.0 / 686.0), "a、b 原地保留空位：{a:?} {b:?}");
    assert!(
        near(x.x, 50.0 / 686.0) && near(x.y, 320.0 / 686.0),
        "被拖的屏幕留在放下的位置：{x:?}"
    );
    assert!(near(a.x, 0.0) && near(a.y, 0.0), "其他屏幕不动");
    assert!(l.overlaps().is_empty());
}

#[test]
fn move_device_moves_all_its_screens() {
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0), 2.0 * 686.0),
        screen(
            B,
            "b1",
            Rect::new(500.0 / 686.0, 0.0, 400.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
        screen(
            B,
            "b2",
            Rect::new(900.0 / 686.0, 0.0, 400.0 / 686.0, 300.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    // 把设备 B 整体拖到 a 的左边
    assert!(l.move_device(B, Point::new(-(1310.0 / 686.0), 30.0 / 686.0)));
    let (a, b1, b2) = (
        rect_of(&l, &sid(A, "a")),
        rect_of(&l, &sid(B, "b1")),
        rect_of(&l, &sid(B, "b2")),
    );
    assert!(near(b2.right(), a.x - (10.0 / 686.0)) && near(b1.right(), b2.x));
    assert!(near(b1.y - a.y, 30.0 / 686.0) && near(b2.y, b1.y));
    assert!(!l.move_device(X, Point::default()));
}

#[test]
fn overlapping_device_drop_moves_only_the_dragged_group_to_a_legal_edge() {
    let mut l = layout(vec![
        screen(A, "a", Rect::new(0.0, 0.0, 500.0 / 686.0, 300.0 / 686.0), 2.0 * 686.0),
        screen(
            B,
            "b1",
            Rect::new(600.0 / 686.0, 50.0 / 686.0, 100.0 / 686.0, 100.0 / 686.0),
            2.0 * 686.0,
        ),
        screen(
            B,
            "b2",
            Rect::new(750.0 / 686.0, 50.0 / 686.0, 100.0 / 686.0, 100.0 / 686.0),
            2.0 * 686.0,
        ),
    ]);
    let a = l.screens[0].clone();
    let preview = l.preview_move_device(B, Point::new(-(150.2 / 686.0), 0.0)).unwrap();
    assert!(l.move_device(B, Point::new(-(150.2 / 686.0), 0.0)));
    assert_eq!(l, preview);
    assert_eq!(l.screens[0], a);
    assert_eq!(
        l.screens[1].rect,
        Rect::new(500.0 / 686.0, 50.0 / 686.0, 100.0 / 686.0, 100.0 / 686.0)
    );
    assert_eq!(
        l.screens[2].rect,
        Rect::new(650.0 / 686.0, 50.0 / 686.0, 100.0 / 686.0, 100.0 / 686.0)
    );
    assert_no_overlap(&l).unwrap();
    // A sub-reference unit overlap is pushed out by exactly that amount.
    let id = sid(B, "b1");
    assert_eq!(
        l.drop_position(&id, Point::new(499.8 / 686.0, 50.0 / 686.0)),
        Some(Point::new(500.0 / 686.0, 50.0 / 686.0))
    );
}

#[test]
fn new_display_preserves_native_group_and_moves_only_colliders() {
    let own = display(
        "own",
        Rect::new(0.0, 0.0, 1000.0, 600.0),
        (1000, 600),
        Some(((300.0 / 686.0), (180.0 / 686.0))),
    );
    let peer = display(
        "peer",
        Rect::new(0.0, 0.0, 1000.0, 600.0),
        (1000, 600),
        Some(((300.0 / 686.0), (180.0 / 686.0))),
    );
    let mut l = Layout::auto(&[(A, vec![own.clone()]), (B, vec![peer])]);
    let original = l.screens.clone();
    let second = display(
        "second",
        Rect::new(1000.0, 0.0, 1000.0, 600.0),
        (1000, 600),
        Some(((300.0 / 686.0), (180.0 / 686.0))),
    );
    l.sync_device(A, &[own.clone(), second]);
    assert_eq!(l.screen(&sid(A, "own")), Some(&original[0]));
    let retained = l.screen(&sid(A, "own")).unwrap().clone();
    let moved_peer = l.screen(&sid(B, "peer")).unwrap().clone();
    assert!(near(rect_of(&l, &sid(A, "second")).x - retained.rect.x, 300.0 / 686.0));
    assert_no_overlap(&l).unwrap();
    l.sync_device(A, &[own]);
    assert_eq!(l.screen(&sid(A, "own")), Some(&retained));
    assert_eq!(l.screen(&sid(B, "peer")), Some(&moved_peer));
}

#[test]
fn native_addition_pins_its_owner_and_distinguishes_overlap_from_corner_contact() {
    for corner in [false, true] {
        for (changed, stationary) in [(A, B), (B, A)] {
            let own = display("own", Rect::new(0.0, 0.0, 1000.0, 600.0), (1000, 600), None);
            let peer = display("peer", own.bounds, (1000, 600), None);
            let mut l = Layout::auto(&[(changed, vec![own.clone()]), (stationary, vec![peer])]);
            l.place_device(changed, Point::default(), 0.001, false);
            l.place_device(
                stationary,
                Point::new(1.0, if corner { 0.6 } else { 0.0 }),
                0.001,
                false,
            );
            let fixed = l.screen(&sid(stationary, "peer")).unwrap().clone();
            let added = display("added", Rect::new(1000.0, 0.0, 1000.0, 600.0), (1000, 600), None);
            l.sync_device(changed, &[own, added]);
            assert_eq!(l.device_transform(changed).unwrap().0, Point::default());
            assert!(l.overlaps().is_empty());
            let added = rect_of(&l, &sid(changed, "added"));
            if corner {
                // A corner already is geometrically attached; it is not overlap
                // and must not trigger an unrelated contact/compaction pass.
                assert_eq!(l.screen(&sid(stationary, "peer")), Some(&fixed));
            } else {
                // The colliding peer moves up one height, the nearest free
                // candidate (negative dy wins the equal-distance tie).
                assert_eq!(l.screen(&sid(stationary, "peer")).unwrap().rect.bottom(), added.y);
                assert_eq!(l.device_transform(stationary).unwrap().0, Point::new(1.0, -0.6));
            }
        }
    }
}

#[test]
fn native_addition_moves_only_the_colliding_neighbour() {
    let own = display("own", Rect::new(0.0, 0.0, 1000.0, 10000.0), (1000, 10000), None);
    let peer = display("peer", Rect::new(0.0, 0.0, 1000.0, 1000.0), (1000, 1000), None);
    let mut l = Layout::auto(&[(A, vec![own.clone()]), (B, vec![peer.clone()]), (X, vec![peer])]);
    l.place_device(A, Point::default(), 0.001, false);
    l.place_device(B, Point::new(-1.0, 4.5), 0.001, false);
    l.place_device(X, Point::new(1.0, 4.5), 0.001, false);
    let before = l.clone();
    // Only the right neighbour intersects the new screen. It moves right one
    // width, without relocating either the owner or the left neighbour.
    let added = display("added", Rect::new(1000.0, 0.0, 1000.0, 10000.0), (1000, 10000), None);
    l.sync_device(A, &[own, added]);
    assert_eq!(l.device_transform(B), before.device_transform(B));
    assert_eq!(l.device_transform(X).unwrap().0, Point::new(2.0, 4.5));
    assert_eq!(l.device_transform(A), before.device_transform(A));
    assert!(l.overlaps().is_empty());
}

#[test]
fn native_change_ignores_empty_desktop_notches_and_unrelated_existing_overlaps() {
    let own = display("own", Rect::new(0.0, 0.0, 1000.0, 1000.0), (1000, 1000), None);
    let mut l = Layout::auto(&[(A, vec![own.clone()]), (B, vec![own.clone()]), (X, vec![own.clone()])]);
    l.place_device(A, Point::default(), 0.001, false);
    l.place_device(B, Point::new(1.0, 1.0), 0.001, false);
    l.place_device(X, Point::new(1.5, 1.5), 0.001, false);
    let fixed = l
        .screens
        .iter()
        .filter(|s| s.id.device != A)
        .cloned()
        .collect::<Vec<_>>();
    let added = display("added", Rect::new(2000.0, 0.0, 1000.0, 1000.0), (1000, 1000), None);
    l.sync_device(A, &[own, added]);
    assert_eq!(l.device_transform(A).unwrap().0, Point::default());
    assert_eq!(
        l.screens
            .iter()
            .filter(|s| s.id.device != A)
            .cloned()
            .collect::<Vec<_>>(),
        fixed
    );
}

#[test]
fn native_shrink_keeps_the_gap_without_auto_compacting() {
    let mut own = display("own", Rect::new(0.0, 0.0, 1000.0, 1000.0), (1000, 1000), None);
    let mut l = Layout::auto(&[(A, vec![own.clone()]), (B, vec![own.clone()])]);
    l.place_device(A, Point::default(), 0.001, false);
    l.place_device(B, Point::new(1.0, 0.0), 0.001, false);
    let fixed = l.device_transform(B);
    own.bounds.w = 500.0;
    l.sync_device(A, &[own]);
    assert_eq!(l.device_transform(A).unwrap(), (Point::default(), 0.001));
    assert_eq!(l.device_transform(B), fixed);
}

#[test]
fn native_shrink_leaves_a_gap_without_moving_any_computer() {
    let mut own = display("own", Rect::new(0.0, 0.0, 3000.0, 1000.0), (3000, 1000), None);
    let peer = display("peer", Rect::new(0.0, 0.0, 1000.0, 1000.0), (1000, 1000), None);
    let mut l = Layout::auto(&[(A, vec![own.clone()]), (B, vec![peer.clone()]), (X, vec![peer])]);
    l.place_device(A, Point::default(), 0.001, false);
    l.place_device(B, Point::new(-1.0, 0.0), 0.001, false);
    l.place_device(X, Point::new(3.0, 0.0), 0.001, false);
    let before = l.clone();
    own.bounds.w = 1000.0; // A width-1 unit cannot bridge a width-3 gap.
    l.sync_device(A, &[own]);
    assert_eq!(l.device_transform(A).unwrap().0, Point::default());
    assert_eq!(l.device_transform(B), before.device_transform(B));
    assert_eq!(l.device_transform(X), before.device_transform(X));
    assert!(l.overlaps().is_empty());
}

#[test]
fn set_physical_size_repairs_overlap() {
    let mut l = three_in_a_row();
    l.set_extent(&sid(X, "x"), Size::new(600.0 / 686.0, 340.0 / 686.0));
    assert!(l.overlaps().is_empty());
    let (x, b) = (rect_of(&l, &sid(X, "x")), rect_of(&l, &sid(B, "b")));
    assert!(near(x.w, 600.0 / 686.0));
    assert!(near(x.h, 450.0 / 686.0));
    assert!(near(b.x, x.right()));
    assert_eq!(l.screen(&sid(X, "x")).unwrap().size_source, SizeSource::Manual);
    assert_eq!(
        l.screen_at(Point::new(x.x + (1.0 / 686.0), x.y + (1.0 / 686.0))),
        Some(&sid(X, "x"))
    );
}

#[test]
fn resizing_is_uniform_for_both_inputs_and_clamps_the_whole_screen() {
    let mut l = three_in_a_row();
    let id = sid(X, "x");
    let original = rect_of(&l, &id);
    let ratio = original.w / original.h;
    assert!(l.resize_screen(&id, Size::new(original.w * 1.5, 111.0 / 686.0)));
    let width_edit = rect_of(&l, &id);
    assert!(near(width_edit.w, original.w * 1.5));
    assert!(near(width_edit.w / width_edit.h, ratio));
    assert!(l.resize_screen(&id, Size::new(width_edit.w, width_edit.h * 0.8)));
    let height_edit = rect_of(&l, &id);
    assert!(near(height_edit.h, width_edit.h * 0.8));
    assert!(near(height_edit.w / height_edit.h, ratio));
    assert!(l.resize_screen(&id, Size::new(1.0 / 686.0, 1.0 / 686.0)));
    let minimum = rect_of(&l, &id);
    assert!(near(minimum.w.min(minimum.h), 50.0 / 686.0));
    assert!(near(minimum.w / minimum.h, ratio));
    assert!(l.resize_screen(&id, Size::new(1e9 / 686.0, 1e9 / 686.0)));
    let maximum = rect_of(&l, &id);
    assert!(near(maximum.w.max(maximum.h), 4000.0 / 686.0));
    assert!(near(maximum.w / maximum.h, ratio));
}

#[test]
fn view_lists_screens() {
    let mut l = research_example();
    l.screens[0].primary = true;
    l.screens[1].builtin = true;
    let v = l.view(&Default::default(), |_| true);
    assert_eq!(v.screens.len(), 3);
    assert!(v.screens[0].primary && v.screens[1].builtin && !v.screens[2].primary);
    assert_eq!(v.screens[1].name, "l");
    let bb = v.bounds.unwrap();
    assert!(near(bb.w, 600.0 / 686.0) && near(bb.h, 515.0 / 686.0));
    let json = serde_json::to_string(&v).unwrap();
    assert!(json.contains("\"online\":true"));
}

#[test]
fn serde_roundtrip() {
    let l = research_example();
    let json = serde_json::to_string(&l).unwrap();
    let back: Layout = serde_json::from_str(&json).unwrap();
    assert_eq!(back, l);
    let edges = serde_json::to_string(&l.topology(&Default::default()).edges()).unwrap();
    assert!(edges.contains("Portal"));
}

// ---------- 性质测试 ----------

/// 随机布局：屏幕放在 10/686 reference units 网格上，容易产生相邻、间隙与重叠（未规整）。
fn arb_screens() -> impl Strategy<Value = Vec<ScreenPlacement>> {
    prop::collection::vec(
        (
            0i32..8,
            0i32..6,
            20i32..70,
            15i32..45,
            prop::sample::select(vec![1.0, 2.0, 3.7]),
            0u8..3,
        ),
        1..7,
    )
    .prop_map(|v| {
        v.iter()
            .enumerate()
            .map(|(i, &(gx, gy, w, h, upm, dev))| {
                screen(
                    [A, B, X][dev as usize],
                    &format!("s{i}"),
                    Rect::new(
                        f64::from(gx) * (100.0 / 686.0),
                        f64::from(gy) * (80.0 / 686.0),
                        f64::from(w) * (10.0 / 686.0),
                        f64::from(h) * (10.0 / 686.0),
                    ),
                    upm,
                )
            })
            .collect()
    })
}

fn arb_layout() -> impl Strategy<Value = Layout> {
    (arb_screens(), any::<bool>()).prop_map(|(screens, walls)| {
        let mut l = layout(screens);
        l.settings.walls = walls;
        l
    })
}

/// 修复重叠后的随机布局。
fn arb_logical() -> impl Strategy<Value = Layout> {
    arb_layout().prop_map(|mut l| {
        l.repair_overlaps();
        l
    })
}

fn assert_no_overlap(l: &Layout) -> Result<(), TestCaseError> {
    for i in 0..l.screens.len() {
        for j in i + 1..l.screens.len() {
            if l.screens[i].id.device == l.screens[j].id.device {
                continue;
            }
            let (a, b) = (&l.screens[i].rect, &l.screens[j].rect);
            prop_assert!(!facing::overlaps(*a, *b, facing::tolerance(&[*a, *b])), "{a:?} {b:?}");
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// 本机坐标与视平面互为逆映射。
    #[test]
    fn plane_local_inverse(l in arb_layout(), fx in 0.0f64..1.0, fy in 0.0f64..1.0) {
        let t = l.topology(&Default::default());
        for s in t.screens() {
            let local = Point::new(s.local.x + fx * s.local.w * 0.999, s.local.y + fy * s.local.h * 0.999);
            let plane = t.to_plane(&ScreenPos { screen: s.id.clone(), local }).unwrap();
            let back = t.from_plane(&s.id, plane).unwrap();
            prop_assert!((back.x - local.x).abs() < (1e-6 / 686.0) && (back.y - local.y).abs() < (1e-6 / 686.0));
        }
    }

}

#[test]
fn owner_device_exclusion_keeps_shared_geometry_and_geometry_settings() {
    let mut owners: BTreeMap<DeviceId, OwnerLayoutPreferences> = BTreeMap::new();
    let saved = layout(vec![
        screen(A, "a", Rect::new(0., 0., 200. / 686.0, 160. / 686.0), 5. * 686.0),
        screen(
            B,
            "b",
            Rect::new(210. / 686.0, 0., 200. / 686.0, 160. / 686.0),
            5. * 686.0,
        ),
    ]);
    let placements = saved.screens.clone();
    owners.entry(B).or_default().screen_shared = false;
    let mut json = serde_json::to_value(&saved.settings).unwrap();
    json["future_setting"] = serde_json::json!(true);
    assert_eq!(serde_json::from_value::<LayoutSettings>(json).unwrap(), saved.settings);
    assert_eq!(saved.screens, placements);
    assert_eq!(saved.view(&owners, |_| true).screens.len(), 2);
    assert!(!Topology::new(&saved, &owners).is_active(&sid(B, "b")));
    owners.entry(B).or_default().screen_shared = true;
    assert_eq!(saved.screens, placements);
}

fn hidden_missing_and_offline_geometry_do_not_redirect_sources() {
    assert!(
        !Layout::default()
            .effective(&Default::default())
            .source_requires_target(A)
    );
    let mut owners: BTreeMap<DeviceId, OwnerLayoutPreferences> = BTreeMap::new();
    let saved = layout(vec![
        screen(A, "a", Rect::new(0., 0., 200. / 686.0, 160. / 686.0), 2. * 686.0),
        screen(
            B,
            "b",
            Rect::new(210. / 686.0, 0., 200. / 686.0, 160. / 686.0),
            2. * 686.0,
        ),
    ]);
    let offline = saved.topology_online(&Default::default(), |id| *id == A);
    assert!(!offline.contains_device(B));
    assert!(!offline.source_requires_target(B));
    assert!(!offline.source_requires_target(X));
    owners.entry(B).or_default().screen_shared = false;
    let effective = saved.effective(&owners);
    assert!(!effective.contains_device(B));
    assert!(!effective.source_requires_target(B));
    assert!(!effective.topology().source_requires_target(B));
    assert_eq!(saved.screens.len(), 2);
    owners.entry(B).or_default().screen_shared = true;
    assert!(!saved.effective(&owners).source_requires_target(B));
}

#[test]
fn hidden_screen_is_absent_like_an_offline_one_across_unbounded_gaps() {
    let mut owners: BTreeMap<DeviceId, OwnerLayoutPreferences> = BTreeMap::new();
    let mut saved = layout(vec![
        screen(A, "a", Rect::new(0., 0., 200. / 686.0, 160. / 686.0), 1. * 686.0),
        screen(
            X,
            "x",
            Rect::new(210. / 686.0, 0., 200. / 686.0, 160. / 686.0),
            1. * 686.0,
        ),
        screen(
            B,
            "b",
            Rect::new(10000. / 686.0, 0., 200. / 686.0, 160. / 686.0),
            1. * 686.0,
        ),
    ]);
    owners.entry(X).or_default().screen_shared = false;
    let reaches_b = |saved: &Layout, owners: &BTreeMap<DeviceId, OwnerLayoutPreferences>| {
        portals(&saved.topology(owners), &sid(A, "a"), Side::Right)
    };
    assert_eq!(
        reaches_b(&saved, &owners),
        portals(
            &saved.topology_online(&Default::default(), |d| *d != X),
            &sid(A, "a"),
            Side::Right
        )
    );
    assert_eq!(reaches_b(&saved, &owners), vec![(0.0, 160. / 686.0, Some("b".into()))]);
    saved.screens[2].rect.y = 170. / 686.0; // No along-edge overlap; only a corner/diagonal.
    assert!(reaches_b(&saved, &owners).iter().all(|p| p.2.is_none()));
}

#[test]
fn owner_gain_modes_and_screen_enable_never_enter_shared_geometry() {
    let raw = layout(vec![
        screen(A, "a", Rect::new(0., 0., 0.8, 0.6), 1000.),
        screen(B, "b", Rect::new(0.8, 0., 1.6, 1.2), 1000.),
    ]);
    let before = serde_json::to_value(&raw).unwrap();
    let mut owners = BTreeMap::from([
        (
            A,
            OwnerLayoutPreferences {
                device_gain: 2.,
                ..Default::default()
            },
        ),
        (
            B,
            OwnerLayoutPreferences {
                speed_mode: SpeedMode::ScreenProportional,
                ..Default::default()
            },
        ),
    ]);
    owners.get_mut(&A).unwrap().screens.insert(
        "a".into(),
        ScreenPreference {
            remote_gain: 1.0,
            gain: 3.,
            enabled: true,
        },
    );
    let topology = raw.topology(&owners);
    assert_eq!(topology.plane_gain(&sid(A, "a")), Some(6.));
    assert_eq!(topology.plane_gain(&sid(B, "b")), Some(2.));
    owners.get_mut(&A).unwrap().screen_shared = false;
    let excluded = raw.topology(&owners);
    assert!(!excluded.contains_device(A));
    assert_eq!(
        excluded.source_reference_per_native_unit(&sid(A, "a")),
        topology.reference_per_native_unit(&sid(A, "a"))
    );
    assert_eq!(serde_json::to_value(&raw).unwrap(), before);
    assert!(before["screens"][0].get("gain").is_none());
    assert!(before["screens"][0].get("enabled").is_none());
    assert_eq!(before["settings"].as_object().unwrap().len(), 6);
}

#[test]
fn native_group_keeps_one_scale_and_native_origin_on_live_rearrange() {
    let device = DeviceId([31; 32]);
    let mut a = DisplayInfo {
        key: "a".into(),
        name: "a".into(),
        bounds: Rect::new(0.0, 0.0, 1000.0, 600.0),
        pixel_width: 2000,
        pixel_height: 1200,
        reference_extent: Some(Size::new(1.0, 0.6)),
        rotation_deg: 0,
        is_primary: true,
        is_builtin: false,
        is_virtual: false,
    };
    let mut b = a.clone();
    b.key = "b".into();
    b.is_primary = false;
    b.bounds = Rect::new(-800.0, 100.0, 800.0, 500.0);
    b.reference_extent = Some(Size::new(2.0, 1.25));
    let mut layout = Layout::auto(&[(device, vec![a.clone(), b.clone()])]);
    let id = ScreenId::new(device, "a");
    let old = layout.screen(&id).unwrap().clone();
    let peer = layout.screen(&ScreenId::new(device, "b")).unwrap();
    let k = old.rect.w / old.local.w;
    assert!((peer.rect.w / peer.local.w - k).abs() < 1e-12);
    assert!((peer.rect.x - old.rect.x + 800.0 * k).abs() < 1e-12);
    b.bounds = Rect::new(1000.0, -200.0, 800.0, 500.0);
    layout.sync_device(device, &[a.clone(), b.clone()]);
    assert_eq!(layout.screen(&id).unwrap().rect, old.rect);
    let moved = layout.screen(&ScreenId::new(device, "b")).unwrap();
    assert!((moved.rect.y - old.rect.y + 200.0 * k).abs() < 1e-12);
    a.bounds.w = 1200.0;
    layout.sync_device(device, &[a, b]);
    assert!((layout.screen(&id).unwrap().rect.w - 1200.0 * k).abs() < 1e-12);
}

#[test]
fn moving_and_resizing_a_screen_transform_only_its_own_computer() {
    let device = DeviceId([32; 32]);
    let mut layout = Layout::default();
    for (name, x) in [("a", 0.0), ("b", 1000.0)] {
        layout.screens.push(ScreenPlacement {
            id: ScreenId::new(device, name),
            name: name.into(),
            local: Rect::new(x, 0.0, 1000.0, 600.0),
            rect: Rect::new(x / 1000.0, 0.0, 1.0, 0.6),
            size_source: SizeSource::Reported,
            primary: name == "a",
            builtin: false,
            device_hidden: false,
            screen_hidden: false,
            device_visibility_known: false,
            screen_visibility_known: false,
        });
    }
    // Other computers remain fixed targets; the backend must not add a global
    // compaction pass to a manual move or resize submitted by the editor.
    let untouched = screen(A, "fixed", Rect::new(-4.0, 2.0, 1.0, 0.6), 1000.0);
    layout.screens.push(untouched.clone());
    let id = ScreenId::new(device, "b");
    assert!(layout.move_screen(&id, Point::new(3.0, 2.0)));
    assert_eq!(layout.screen(&untouched.id), Some(&untouched));
    assert_eq!(layout.screens[0].rect.x, 2.0);
    assert_eq!(layout.screens[0].rect.y, 2.0);
    assert!(layout.resize_screen(&id, Size::new(2.0, 1.2)));
    assert_eq!(layout.screen(&untouched.id), Some(&untouched));
    assert_eq!(layout.screens[0].rect.w, 2.0);
    assert_eq!(layout.screens[1].rect.x - layout.screens[0].rect.x, 2.0);
}

fn reconnecting_unchanged_native_geometry_never_repairs_retained_placements() {
    let a = display("a", Rect::new(0.0, 0.0, 100.0, 100.0), (100, 100), None);
    let b = display("b", Rect::new(100.0, 0.0, 100.0, 100.0), (100, 100), None);
    let other = display("other", Rect::new(0.0, 0.0, 100.0, 100.0), (100, 100), None);
    let mut l = Layout::auto(&[(A, vec![a.clone(), b.clone()]), (B, vec![other])]);
    // Offline canvas edits ignore hidden native siblings. Such a sibling can
    // overlap a different computer; repeating identical native facts on reconnect
    // must not silently "repair" that previously accepted placement.
    l.place_device(A, Point::new(10.0, 20.0), 1.0, false);
    l.place_device(B, Point::new(150.0, 20.0), 1.0, false);
    let before = l.screens.iter().map(|s| (s.id.clone(), s.rect)).collect::<Vec<_>>();
    l.sync_device(A, &[a, b]);
    assert_eq!(
        l.screens.iter().map(|s| (s.id.clone(), s.rect)).collect::<Vec<_>>(),
        before
    );
}

#[test]
fn hotplug_keeps_owner_and_noncolliders_fixed_and_moves_colliding_rigid_computers() {
    let own = display("own", Rect::new(0.0, 0.0, 1000.0, 600.0), (1000, 600), None);
    let added = display("added", Rect::new(1000.0, 0.0, 1000.0, 600.0), (1000, 600), None);
    let sibling = display("sibling", Rect::new(1000.0, 0.0, 1000.0, 600.0), (1000, 600), None);
    let mut l = Layout::auto(&[
        (A, vec![own.clone()]),
        (B, vec![own.clone(), sibling]),
        (X, vec![own.clone()]),
    ]);
    l.place_device(A, Point::default(), 0.001, false);
    l.place_device(B, Point::new(1.0, 0.0), 0.001, false);
    l.place_device(X, Point::new(1.0, -0.6), 0.001, false);
    let before = l.clone();
    l.sync_device(A, &[own, added]);
    assert_eq!(l.screen(&sid(A, "own")), before.screen(&sid(A, "own")));
    assert_eq!(l.screen(&sid(X, "own")), before.screen(&sid(X, "own")));
    // The closer upper candidate is occupied by a noncollider, which stays fixed.
    assert_eq!(l.device_transform(B).unwrap().0, Point::new(1.0, 0.6));
    assert_eq!(
        l.screen(&sid(B, "sibling")).unwrap().rect,
        Rect::new(2.0, 0.6, 1.0, 0.6)
    );
    assert!(l.overlaps().is_empty());
}

#[test]
fn device_layout_exclusion_preserves_owner_preferences_and_applies_to_view_and_routing() {
    let mut l = layout(vec![
        screen(A, "one", Rect::new(0., 0., 1., 1.), 100.),
        screen(A, "two", Rect::new(1., 0., 1., 1.), 100.),
    ]);
    let owners = BTreeMap::from([(A, OwnerLayoutPreferences::default())]);
    let before = owners.clone();
    for s in &mut l.screens {
        s.device_hidden = true;
        s.device_visibility_known = true;
    }
    assert!(l.effective(&owners).screens().iter().all(|s| !s.enabled));
    assert!(l.view(&owners, |_| true).screens.iter().all(|s| !s.enabled));
    assert_eq!(owners, before);
    for s in &mut l.screens {
        s.device_hidden = false;
        s.device_visibility_known = true;
    }
    assert!(l.effective(&owners).screens().iter().all(|s| s.enabled));
}

#[test]
fn explicit_global_visibility_overrides_legacy_owner_preferences() {
    let mut l = layout(vec![screen(A, "one", Rect::new(0., 0., 1., 1.), 100.)]);
    let mut owners = BTreeMap::from([(A, OwnerLayoutPreferences::default())]);
    owners.get_mut(&A).unwrap().screen_shared = false;
    owners.get_mut(&A).unwrap().screens.insert(
        "one".into(),
        ScreenPreference {
            enabled: false,
            ..Default::default()
        },
    );
    l.screens[0].device_visibility_known = true;
    l.screens[0].screen_visibility_known = true;
    l.screens[0].device_hidden = false;
    l.screens[0].screen_hidden = false;
    assert!(l.effective(&owners).screens()[0].enabled);
    l.screens[0].screen_hidden = true;
    assert!(!l.effective(&owners).screens()[0].enabled);
    l.screens[0].screen_hidden = false;
    l.screens[0].device_hidden = true;
    assert!(!l.effective(&owners).screens()[0].enabled);
}

#[test]
fn primary_origin_rebase_preserves_canvas_positions() {
    let mut a = display("a", Rect::new(0., 0., 1000., 600.), (1000, 600), None);
    let mut b = display("b", Rect::new(1000., 120., 1000., 600.), (1000, 600), None);
    a.is_primary = true;
    b.is_primary = false;
    let mut l = Layout::auto(&[(A, vec![a.clone(), b.clone()])]);
    l.place_device(A, Point::new(4., 2.), 0.001, true);
    l.screen_mut(&sid(A, "a")).unwrap().screen_hidden = true;
    let before = l.clone();
    a.bounds.x -= 1000.;
    a.bounds.y -= 120.;
    a.is_primary = false;
    b.bounds.x = 0.;
    b.bounds.y = 0.;
    b.is_primary = true;
    l.sync_device(A, &[a.clone(), b.clone()]);
    for s in &before.screens {
        assert_eq!(l.screen(&s.id).unwrap().rect, s.rect);
    }
    let rebased = l.clone();
    l.sync_device(A, &[a, b]);
    assert_eq!(l, rebased, "a repeated observation must not shift again");
}

#[test]
fn hidden_geometry_does_not_collide_or_push_during_edits() {
    for whole_device in [false, true] {
        let mut hidden = screen(B, "hidden", Rect::new(0., 0., 1., 1.), 1000.);
        hidden.screen_hidden = !whole_device;
        hidden.device_hidden = whole_device;
        let original = layout(vec![screen(A, "a", Rect::new(0., 0., 1., 1.), 1000.), hidden]);
        assert!(original.overlaps().is_empty());
        let mut edited = original.clone();
        edited.repair_overlaps();
        assert_eq!(edited, original);
        edited.repair_native_change(A);
        edited.repair_new_screens(A, &[sid(A, "a")]);
        assert_eq!(edited, original);
        edited.move_device(A, Point::new(0.2, 0.));
        assert_eq!(edited.screen(&sid(A, "a")).unwrap().rect.x, 0.2);
        edited.move_device(B, Point::new(0.3, 0.));
        assert_eq!(edited.screen(&sid(B, "hidden")).unwrap().rect.x, 0.3);
    }
}
