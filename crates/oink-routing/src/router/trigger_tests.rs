//! Production topology/router scenarios. Native desktop acceptance is separate.
use super::*;
use crate::display_layout::TopologyLayout;
use oink_display::layout::{Layout, OwnerLayoutPreferences, ScreenPlacement, SizeSource, SpeedMode};
const A: DeviceId = DeviceId([1; 32]);
const B: DeviceId = DeviceId([2; 32]);
const SOURCE: DeviceId = DeviceId([3; 32]);
fn placement(device: DeviceId, rect: Rect) -> ScreenPlacement {
    ScreenPlacement {
        id: oink_display::layout::ScreenId::new(device, "screen"),
        name: "screen".into(),
        local: Rect::new(0., 0., 1000., 1000.),
        rect: Rect::new(rect.x / 686., rect.y / 686., rect.w / 686., rect.h / 686.),
        size_source: SizeSource::Manual,
        primary: true,
        builtin: false,
        device_hidden: false,
        screen_hidden: false,
        device_visibility_known: false,
        screen_visibility_known: false,
    }
}
fn owners(mode: SpeedMode) -> std::collections::BTreeMap<DeviceId, OwnerLayoutPreferences> {
    [(A, 2.), (B, 3.)]
        .into_iter()
        .map(|(id, device_gain)| {
            (
                id,
                OwnerLayoutPreferences {
                    device_gain,
                    speed_mode: mode,
                    ..Default::default()
                },
            )
        })
        .collect()
}
fn setup(reverse: bool, gap: bool, mode: SpeedMode) -> (Router, Layout) {
    let mut l = Layout {
        screens: vec![
            placement(A, Rect::new(0., 0., 200., 200.)),
            placement(B, Rect::new(220., 50., 200., 200.)),
        ],
        ..Default::default()
    };
    // Trigger zones are off by default; these tests exercise them at the former 8/686 reference units reach.
    l.settings.endpoint_reach = 8. / 686.;
    l.settings.gap_travel = gap;
    let owners = owners(mode);
    let me = if reverse { B } else { A };
    let mut r = Router::new(
        RouterConfig::new(
            oink_foundation::session::Boot {
                device_id: me,
                nonce: [me.0[0]; 16],
            },
            "local",
            Os::Other,
        ),
        Arc::new(TopologyLayout::from_layout(&l, &owners)),
    );
    r.set_local_displays(vec![DisplayInfo {
        key: "screen".into(),
        name: "screen".into(),
        bounds: Rect::new(0., 0., 1000., 1000.),
        pixel_width: 1000,
        pixel_height: 1000,
        reference_extent: None,
        rotation_deg: 0,
        is_primary: true,
        is_builtin: false,
        is_virtual: false,
    }]);
    for peer in [A, B, SOURCE].into_iter().filter(|d| *d != me) {
        r.test_connect(peer, 0);
        r.peers.get_mut(&peer).unwrap().focus_ready = true;
    }
    r.set_cursor(if reverse {
        Point::new(0.5, 775.)
    } else {
        Point::new(999., 225.)
    });
    r.drain_outputs();
    (r, l)
}

#[test]
fn local_and_remote_motion_cannot_cross_even_with_legacy_zones_and_gaps() {
    for reverse in [false, true] {
        for gap in [false, true] {
            let (mut r, _) = setup(reverse, gap, SpeedMode::Physical);
            let initial = r.focus_claim();
            let sign = if reverse { -1. } else { 1. };
            for n in 1..32 {
                let at = r.local_pointer();
                assert_eq!(r.local_motion(sign * 500., 0., at, n), Disposition::Pass);
                r.remote_motion(SOURCE, sign * 500., 0., n);
                assert_eq!(r.focus_claim(), initial);
                assert!(r.has_pointer_focus());
            }
            assert!(r.drain_outputs().iter().all(|o| !matches!(
                o,
                Output::Send {
                    msg: Message::Control(ControlMsg::FocusEnter { .. } | ControlMsg::MovePointerEnter { .. }),
                    ..
                }
            )));
        }
    }
}
