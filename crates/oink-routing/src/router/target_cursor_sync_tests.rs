//! Pure routing reproductions; no native cursor or platform behavior is simulated as evidence.
use super::*;
const ME: DeviceId = DeviceId([1; 32]);
const SOURCE: DeviceId = DeviceId([2; 32]);

fn fixture(os: Os) -> Router {
    let mut r = Router::new(
        RouterConfig::new(
            oink_foundation::session::Boot {
                device_id: ME,
                nonce: [1; 16],
            },
            "target",
            os,
        ),
        super::connection_tests::session_layout(ME, SOURCE),
    );
    r.set_local_displays(vec![DisplayInfo {
        key: "screen".into(),
        name: "screen".into(),
        bounds: Rect::new(0., 0., 1000., 600.),
        pixel_width: 1000,
        pixel_height: 600,
        reference_extent: Some(oink_foundation::Size::new(250., 150.)),
        rotation_deg: 0,
        is_primary: true,
        is_builtin: false,
        is_virtual: false,
    }]);
    r.set_cursor(Point::new(100., 100.));
    r.out.clear();
    r
}
fn step(r: &mut Router) -> Point {
    r.remote_motion(SOURCE, 2.5, 0., 1); // 0.25 reference units per native unit => +10.
    r.out
        .iter()
        .rev()
        .find_map(|o| match o {
            Output::Inject(InjectEvent::MoveTo { pos } | InjectEvent::MoveToWithDelta { pos, .. }) => Some(*pos),
            _ => None,
        })
        .expect("absolute target output")
}
#[test]
fn normal_motion_uses_virtual_position_on_both_targets() {
    for os in [Os::MacOS, Os::Windows] {
        let mut r = fixture(os);
        // No observation is delivered for a silent external warp: router cannot see it.
        assert_eq!(step(&mut r), Point::new(110., 100.));
        // A reconciled observation *before routing* changes the absolute target.
        r.set_cursor(Point::new(400., 100.));
        assert_eq!(step(&mut r), Point::new(410., 100.));
    }
}
#[test]
fn game_delta_does_not_use_or_advance_virtual_position_on_both_targets() {
    for os in [Os::MacOS, Os::Windows] {
        let mut r = fixture(os);
        r.set_game_mode(GameMode::On);
        r.out.clear();
        let Message::Control(ControlMsg::GameMode { generation, .. }) = r.input_game_state() else {
            panic!("game state")
        };
        r.receive_relative(SOURCE, r.epoch, generation, 1, 10., 0.);
        assert!(
            r.out
                .iter()
                .any(|o| matches!(o, Output::Inject(InjectEvent::MoveRelative { dx: 10., dy: 0. })))
        );
        assert_eq!(r.pointer.as_ref().unwrap().local, Point::new(100., 100.));
    }
}
#[test]
fn delayed_own_sample_must_not_erase_already_routed_motion() {
    let mut r = fixture(Os::Windows);
    assert_eq!(step(&mut r), Point::new(110., 100.));
    // Observer sampled 100 before the +10 commit; its message arrives afterwards.
    // This is a counterexample to adding unconditional 50ms set_cursor, NOT current normal-mode behavior.
    // The sequenced reconciler rejects that old observation, so the Router
    // receives no replacement base. The classifier itself is tested in input.
    r.reconcile_target_snapshot(None, None);
    assert_eq!(step(&mut r), Point::new(120., 100.));
}

#[test]
fn target_cursor_external_base_clears_stale_edge_without_emitting_a_warp() {
    for os in [Os::MacOS, Os::Windows] {
        let mut r = fixture(os);
        r.set_cursor(Point::new(999., 100.));
        r.out.clear();
        assert!(r.reconcile_target_cursor(Point::new(400., 100.)));
        assert!(r.out.is_empty());
        assert_eq!(step(&mut r), Point::new(410., 100.));
        assert_eq!(r.focus().holder, ME);
    }
}
#[test]
fn target_cursor_invalid_desktop_points_and_game_reads_do_not_replace_prediction() {
    let mut r = fixture(Os::Windows);
    for p in [Point::new(-1., 10.), Point::new(1001., 10.), Point::new(f64::NAN, 10.)] {
        assert!(!r.reconcile_target_cursor(p));
        assert_eq!(r.local_pointer(), Some(Point::new(100., 100.)));
    }
    r.set_game_mode(GameMode::On);
    assert!(!r.reconcile_target_cursor(Point::new(400., 100.)));
    assert_eq!(r.local_pointer(), Some(Point::new(100., 100.)));
}
#[test]
fn target_cursor_fresh_clip_and_actual_replace_obsolete_prediction_together() {
    let mut r = fixture(Os::Windows);
    r.set_cursor(Point::new(900., 100.));
    r.out.clear();
    r.reconcile_target_snapshot(
        Some(Point::new(300., 100.)),
        Some(Some(Rect::new(200., 50., 200., 200.))),
    );
    assert!(r.out.is_empty(), "do not first clamp the stale 900 to 399");
    assert_eq!(step(&mut r), Point::new(310., 100.));
    r.out.clear();
    r.reconcile_target_snapshot(Some(Point::new(600., 100.)), Some(None));
    assert_eq!(step(&mut r), Point::new(610., 100.));
}

#[test]
fn target_cursor_warp_back_to_saved_restore_point_is_not_an_own_match() {
    let mut r = fixture(Os::Windows);
    assert_eq!(step(&mut r), Point::new(110., 100.));
    // local_cursor still holds 100, but current prediction is 110.
    assert!(r.reconcile_target_cursor(Point::new(100., 100.)));
    assert_eq!(step(&mut r), Point::new(110., 100.));
}
