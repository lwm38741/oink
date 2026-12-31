//! Real QUIC/TLS and durable group stores with fake OS input/display.
//! These tests exercise the product dispatcher; they are not desktop acceptance.
use crate::api::AgentApi;
use crate::node::{Node, NodeOptions, lock};
use oink_display::{ChangeHandler, DisplayBackend, DisplayError};
use oink_foundation::{DeviceId, Rect, Size, display::DisplayInfo};
use oink_network::{
    NetworkConfig,
    link::{LinkId, StreamId},
};
use oink_test_support::input::FakeInput;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) struct Displays {
    info: Mutex<DisplayInfo>,
    fail: std::sync::atomic::AtomicBool,
    changes: Mutex<Vec<ChangeHandler>>,
}
impl Displays {
    pub(crate) fn new(name: &str) -> Arc<Self> {
        Arc::new(Self {
            info: Mutex::new(DisplayInfo {
                key: name.into(),
                name: name.into(),
                bounds: Rect::new(0.0, 0.0, 1728.0, 1117.0),
                pixel_width: 3456,
                pixel_height: 2234,
                reference_extent: Some(Size::new(345.0 / 686.0, 223.0 / 686.0)),
                rotation_deg: 0,
                is_primary: true,
                is_builtin: true,
                is_virtual: false,
            }),
            fail: std::sync::atomic::AtomicBool::new(false),
            changes: Mutex::new(Vec::new()),
        })
    }
    pub(crate) fn info(&self) -> DisplayInfo {
        lock(&self.info).clone()
    }

    pub(crate) fn change_pixels(&self) {
        lock(&self.info).pixel_width += 2;
        for callback in lock(&self.changes).clone() {
            callback();
        }
    }
    fn fail_enumeration(&self, fail: bool) {
        self.fail.store(fail, std::sync::atomic::Ordering::Release);
        for callback in lock(&self.changes).clone() {
            callback();
        }
    }
}
impl DisplayBackend for Displays {
    fn displays(&self) -> Result<Vec<DisplayInfo>, DisplayError> {
        if self.fail.load(std::sync::atomic::Ordering::Acquire) {
            return Err(DisplayError::Platform("fake completed enumeration failure".into()));
        }
        Ok(vec![self.info()])
    }
    fn watch(&self, callback: ChangeHandler) -> Result<(), DisplayError> {
        lock(&self.changes).push(callback);
        Ok(())
    }
}

pub(crate) async fn start_test_node(config: &NetworkConfig, display: &Arc<Displays>) -> Node {
    Node::start(NodeOptions {
        net: config.clone(),
        input: Arc::new(FakeInput::new()),
        displays: vec![],
        display_backend: Some(display.clone()),
        mode_switch_in_callback: true,
        capture_reports_key_repeat: false,
        native_surfaces: false,
    })
    .await
    .unwrap()
}

#[test]
fn display_alerts_follow_native_failure_and_recovery_without_connect_flashes() {
    crate::test_watchdog::run(module_path!(), "display_alert_native_outcomes", Some(8), async {
        use crate::api::{AlertKind, ApiEvent};
        let dir = tempfile::tempdir().unwrap();
        let displays = [Displays::new("display-a"), Displays::new("display-b")];
        let a = start_test_node(
            &oink_test_support::network_config(dir.path().join("a"), "a", 0),
            &displays[0],
        )
        .await;
        let b = start_test_node(
            &oink_test_support::network_config(dir.path().join("b"), "b", 0),
            &displays[1],
        )
        .await;
        let seen: Arc<Mutex<Vec<crate::api::Alert>>> = Arc::default();
        for node in [&a, &b] {
            let seen = seen.clone();
            node.subscribe(Arc::new(move |event| {
                if let ApiEvent::Overview(view) = event {
                    lock(&seen).extend(
                        view.alerts
                            .iter()
                            .filter(|alert| {
                                matches!(
                                    alert.kind,
                                    AlertKind::DisplayInfoUnavailable { .. }
                                        | AlertKind::DisplayEnumerationFailed { .. }
                                )
                            })
                            .cloned(),
                    );
                }
            }));
        }
        pair(&a, &b).await;
        active(&a, &b).await;
        assert!(
            lock(&seen).is_empty(),
            "normal initial Facts must not manufacture display errors"
        );
        let alerts = |node: &Node| {
            node.overview()
                .unwrap()
                .alerts
                .into_iter()
                .filter(|alert| {
                    matches!(
                        alert.kind, AlertKind::DisplayEnumerationFailed { device } if device == a.id().into()
                    )
                })
                .count()
        };
        displays[0].fail_enumeration(true);
        until("explicit failure remains available in peer resource facts", || {
            b.device_facts(a.id())
                .and_then(|facts| facts.resources().ok().flatten())
                .and_then(|resources| resources.faults().ok().flatten())
                .and_then(|faults| faults.screen().ok().flatten())
                .and_then(|fault| fault.code().ok())
                == Some(oink_protocol::v1::dto::ResourceFaultCode::BackendFailed)
        })
        .await;
        assert_eq!(alerts(&b), 0, "peer resource faults are not local enumeration notices");
        until("persistent local enumeration failure is reported", || alerts(&a) == 1).await;
        assert!(
            has_display(&a, a.id(), &displays[0].info()),
            "retain last good local geometry"
        );
        assert!(
            has_display(&b, a.id(), &displays[0].info()),
            "retain last good peer geometry"
        );
        // Recovery must be discovered even when the OS emits no second callback.
        displays[0].fail.store(false, std::sync::atomic::Ordering::Release);
        until("successful enumeration clears local and peer errors", || {
            alerts(&a) == 0 && alerts(&b) == 0
        })
        .await;
        a.shutdown().await;
        b.shutdown().await;
    });
}

use crate as test_agent;
#[path = "../tests/common/mod.rs"]
pub(crate) mod common;
pub(crate) use common::{pair, until};
pub(crate) async fn active(a: &Node, b: &Node) {
    common::active(&[a, b]).await;
}
fn has_display(n: &Node, peer: DeviceId, expected: &DisplayInfo) -> bool {
    n.device_facts(peer)
        .and_then(|facts| facts.displays().ok())
        .is_some_and(|displays| {
            displays
                .0
                .iter()
                .filter_map(crate::agent_api::display_fact)
                .any(|display| {
                    display.key == expected.key
                        && display.pixel_width == expected.pixel_width
                        && display.bounds == expected.bounds
                })
        })
}
async fn pause(node: &Node, paused: bool) {
    node.set_local_paused(crate::device_controls::runtime::fresh_request_id(), paused)
        .unwrap();
    until("local pause owner applied", || {
        let status = node.pause_status();
        status.paused == paused && !status.settling
    })
    .await;
}
async fn input_preferences(node: &Node, settings: crate::api::InputSettings) {
    let node = node.clone();
    tokio::task::spawn_blocking(move || node.set_input_settings(settings.into()))
        .await
        .unwrap()
        .unwrap();
}

#[test]
fn late_subscriber_receives_current_group_without_a_state_change() {
    crate::test_watchdog::run(module_path!(), "late group subscription", Some(2), async {
        let dir = tempfile::tempdir().unwrap();
        let node = start_test_node(
            &oink_test_support::network_config(dir.path().into(), "late", 0),
            &Displays::new("late"),
        )
        .await;
        until("platform startup", || {
            node.inner.platform_ready.load(std::sync::atomic::Ordering::Acquire)
        })
        .await;
        let first = node.subscribe_views(Arc::new(|_| {}), crate::api::LiveViews::default());
        node.unsubscribe(first);
        let (send, receive) = std::sync::mpsc::channel();
        let second = node.subscribe_views(
            Arc::new(move |event| {
                if let crate::api::ApiEvent::Group(group) = event {
                    let _ = send.send(group.clone());
                }
            }),
            crate::api::LiveViews::default(),
        );
        let initial = receive.try_recv();
        node.unsubscribe(second);
        node.shutdown().await;
        assert!(
            initial.is_ok(),
            "late subscriber needs an initial group even when the global comparator is primed"
        );
    });
}

#[test]
fn pairing_applies_group_state_before_input_and_keeps_facts_separate() {
    crate::test_watchdog::run(
        module_path!(),
        "pairing_applies_group_state_before_input_and_keeps_facts_separate",
        Some(4),
        pairing_applies_group_state_before_input_and_keeps_facts_separate_scenario(),
    );
}

async fn pairing_applies_group_state_before_input_and_keeps_facts_separate_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let displays = [Displays::new("a"), Displays::new("b")];
    let a = start_test_node(
        &oink_test_support::network_config(dir.path().join("a"), "a", 0),
        &displays[0],
    )
    .await;
    let b = start_test_node(
        &oink_test_support::network_config(dir.path().join("b"), "b", 0),
        &displays[1],
    )
    .await;
    assert!(a.group_id().is_some());
    assert!(b.group_id().is_some());
    pair(&a, &b).await;
    active(&a, &b).await;
    until("both owner facts applied after pairing", || {
        let state = a.link_config().unwrap().applied();
        state.owners.len() == 2 && state == b.link_config().unwrap().applied()
    })
    .await;
    assert_eq!(a.link_config().unwrap().applied(), b.link_config().unwrap().applied());
    assert!(input_id(&a, b.id()).is_some());
    until("initial display facts", || {
        has_display(&a, b.id(), &displays[1].info()) && has_display(&b, a.id(), &displays[0].info())
    })
    .await;
    a.shutdown().await;
    b.shutdown().await;
}

#[test]
fn pause_keeps_link_and_facts_but_replaces_input_streams_on_resume() {
    crate::test_watchdog::run(
        module_path!(),
        "pause_keeps_link_and_facts_but_replaces_input_streams_on_resume",
        Some(4),
        pause_keeps_link_and_facts_but_replaces_input_streams_on_resume_scenario(),
    );
}

async fn pause_keeps_link_and_facts_but_replaces_input_streams_on_resume_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let displays = [Displays::new("a"), Displays::new("b")];
    let a = start_test_node(
        &oink_test_support::network_config(dir.path().join("a"), "a", 0),
        &displays[0],
    )
    .await;
    let b = start_test_node(
        &oink_test_support::network_config(dir.path().join("b"), "b", 0),
        &displays[1],
    )
    .await;
    pair(&a, &b).await;
    active(&a, &b).await;
    let old = input_id(&a, b.id()).unwrap();
    pause(&a, true).await;
    until("pause applied everywhere", || {
        a.fully_paused() && !b.fully_paused() && !a.pause_status().settling
    })
    .await;
    assert!(link_id(&a, b.id()).is_some());
    assert!(input_id(&a, b.id()).is_none());
    displays[0].change_pixels();
    until("paused display facts still arrive", || {
        has_display(&b, a.id(), &displays[0].info())
    })
    .await;
    pause(&a, false).await;
    active(&a, &b).await;
    assert_ne!(input_id(&a, b.id()).unwrap(), old);
    a.shutdown().await;
    b.shutdown().await;
}

#[test]
fn restart_adopts_resident_layout_and_current_displays() {
    crate::test_watchdog::run(
        module_path!(),
        "restart_adopts_resident_layout_and_current_displays",
        Some(4),
        restart_adopts_resident_layout_and_current_displays_scenario(),
    );
}

async fn restart_adopts_resident_layout_and_current_displays_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let configs = [
        oink_test_support::network_config(dir.path().join("a"), "a", 0),
        oink_test_support::network_config(dir.path().join("b"), "b", 0),
    ];
    let displays = [Displays::new("a"), Displays::new("b")];
    let a = start_test_node(&configs[0], &displays[0]).await;
    let b = start_test_node(&configs[1], &displays[1]).await;
    pair(&a, &b).await;
    active(&a, &b).await;
    until("both display updates applied before restart baseline", || {
        a.layout().0.screens.len() == 2 && a.layout() == b.layout()
    })
    .await;
    let old_boot = b.boot();
    b.shutdown().await;
    a.link_config()
        .unwrap()
        .edit_layout(
            Box::new(|layout| {
                for screen in &mut layout.screens {
                    screen.rect.y += 0.25;
                }
            }),
            oink_protocol::v1::dto::LayoutSource::Manual,
        )
        .unwrap();
    let expected = a.layout().0;
    displays[1].change_pixels();
    let b = start_test_node(&configs[1], &displays[1]).await;
    assert_ne!(b.boot(), old_boot);
    active(&a, &b).await;
    until("resident layout adopted", || {
        a.layout().0 == expected && b.layout().0 == expected
    })
    .await;
    until("restarted facts", || has_display(&a, b.id(), &displays[1].info())).await;
    a.shutdown().await;
    b.shutdown().await;
}

#[test]
fn restart_one_of_three_preserves_resident_input_stream() {
    crate::test_watchdog::run(
        module_path!(),
        "restart_one_of_three_preserves_resident_input_stream",
        Some(4),
        restart_one_of_three_preserves_resident_input_stream_scenario(),
    );
}

async fn restart_one_of_three_preserves_resident_input_stream_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let configs = ["a", "b", "c"].map(|name| oink_test_support::network_config(dir.path().join(name), name, 0));
    let displays = [Displays::new("a"), Displays::new("b"), Displays::new("c")];
    let a = start_test_node(&configs[0], &displays[0]).await;
    let b = start_test_node(&configs[1], &displays[1]).await;
    let c = start_test_node(&configs[2], &displays[2]).await;
    pair(&a, &b).await;
    pair(&a, &c).await;
    common::active(&[&a, &b, &c]).await;
    until("three display updates applied before restart baseline", || {
        let state = a.link_config().unwrap().applied();
        state.layout.screens.len() == 3
            && state == b.link_config().unwrap().applied()
            && state == c.link_config().unwrap().applied()
    })
    .await;
    let resident = input_id(&a, b.id()).unwrap();
    let old_boot = c.boot();
    let expected = a.link_config().unwrap().applied();
    c.shutdown().await;
    let c = start_test_node(&configs[2], &displays[2]).await;
    assert_ne!(c.boot(), old_boot);
    common::active(&[&a, &b, &c]).await;
    assert_eq!(input_id(&a, b.id()).unwrap(), resident);
    until("resident owner facts restored after restart", || {
        c.link_config().unwrap().applied() == expected
    })
    .await;
    assert_eq!(input_id(&a, b.id()).unwrap(), resident);
    assert_eq!(c.link_config().unwrap().applied(), expected);
    a.shutdown().await;
    b.shutdown().await;
    c.shutdown().await;
}

#[test]
fn restart_both_selects_one_seed_and_rejoins_without_pairing() {
    crate::test_watchdog::run(
        module_path!(),
        "restart_both_selects_one_seed_and_rejoins_without_pairing",
        Some(4),
        restart_both_selects_one_seed_and_rejoins_without_pairing_scenario(),
    );
}

async fn restart_both_selects_one_seed_and_rejoins_without_pairing_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let configs = ["a", "b"].map(|name| oink_test_support::network_config(dir.path().join(name), name, 0));
    let displays = [Displays::new("a"), Displays::new("b")];
    let a = start_test_node(&configs[0], &displays[0]).await;
    let b = start_test_node(&configs[1], &displays[1]).await;
    pair(&a, &b).await;
    until("both owner facts applied before saving restart baseline", || {
        let state = a.link_config().unwrap().applied();
        state.layout.screens.len() == 2 && state.owners.len() == 2 && state == b.link_config().unwrap().applied()
    })
    .await;
    let boots = [a.boot(), b.boot()];
    let expected = a.link_config().unwrap().applied();
    a.shutdown().await;
    b.shutdown().await;
    let (a, b) = tokio::join!(
        start_test_node(&configs[0], &displays[0]),
        start_test_node(&configs[1], &displays[1])
    );
    assert_ne!(a.boot(), boots[0]);
    assert_ne!(b.boot(), boots[1]);
    active(&a, &b).await;
    until("both owner facts restored after restart", || {
        let a_state = a.link_config().unwrap().applied();
        let b_state = b.link_config().unwrap().applied();
        a_state == expected && b_state == expected
    })
    .await;
    assert_eq!(a.link_config().unwrap().applied(), expected);
    assert_eq!(b.link_config().unwrap().applied(), expected);
    assert!(a.pairings().unwrap().sessions.is_empty());
    assert!(b.pairings().unwrap().sessions.is_empty());
    a.shutdown().await;
    b.shutdown().await;
}

#[test]
fn independent_pause_status_reads_do_not_report_a_resume() {
    crate::test_watchdog::run(
        module_path!(),
        "independent_pause_status_reads_do_not_report_a_resume",
        Some(2),
        independent_pause_status_reads_do_not_report_a_resume_scenario(),
    );
}

async fn independent_pause_status_reads_do_not_report_a_resume_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let a = start_test_node(
        &oink_test_support::network_config(dir.path().into(), "a", 0),
        &Displays::new("a"),
    )
    .await;
    pause(&a, true).await;
    until("local pause settled", || {
        a.pause_status().paused && !a.pause_status().settling
    })
    .await;
    for _ in 0..100 {
        let status = a.pause_status();
        assert!(status.paused && !status.settling);
    }
    a.shutdown().await;
}

#[test]
fn runtime_shutdown_cancels_observers_after_unwind() {
    let _scenario =
        crate::test_watchdog::Scenario::new(module_path!(), "runtime_shutdown_cancels_observers_after_unwind");
    let (prepared, started) = std::sync::mpsc::sync_channel(0);
    let (unwind, begin_unwind) = std::sync::mpsc::sync_channel(0);
    let (done, ready) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let dir = tempfile::tempdir().unwrap();
                let node = start_test_node(
                    &oink_test_support::network_config(dir.path().into(), "panic", 0),
                    &Displays::new("panic"),
                )
                .await;
                // Observe an actual observer iteration instead of assuming that
                // it ran during a 100ms sleep. Release the held clock before unwind.
                node.hold_platform_sensor_clock().await;
                node.resume_platform_sensor_clock();
                prepared.send(()).unwrap();
                begin_unwind.recv().unwrap();
                panic!("intentional fixture unwind");
            });
        });
        done.send(result.is_err()).unwrap();
    });
    // Startup (disk I/O, thread creation and observer readiness) is bounded by
    // the process watchdog, not charged to the original 5s shutdown budget.
    started.recv().expect("observer fixture must start");
    crate::test_watchdog::phase("runtime unwind and observer cancellation");
    unwind.send(()).unwrap();
    assert!(
        ready
            .recv_timeout(Duration::from_secs(5))
            .expect("runtime must not join an immortal blocking observer")
    );
    worker.join().unwrap();
}

#[cfg(windows)]
#[test]
fn firewall_view_receives_inbound_low_proof_and_last_disconnect() {
    crate::test_watchdog::run(
        module_path!(),
        "firewall_view_receives_inbound_low_proof_and_last_disconnect",
        Some(4),
        firewall_view_receives_inbound_low_proof_and_last_disconnect_scenario(),
    );
}

#[cfg(windows)]
async fn firewall_view_receives_inbound_low_proof_and_last_disconnect_scenario() {
    use crate::api::{ApiEvent, PermissionKind};
    use oink_foundation::input::PermissionState;
    let dir = tempfile::tempdir().unwrap();
    let a = start_test_node(
        &oink_test_support::network_config(dir.path().join("a"), "a", 0),
        &Displays::new("a"),
    )
    .await;
    let b = start_test_node(
        &oink_test_support::network_config(dir.path().join("b"), "b", 0),
        &Displays::new("b"),
    )
    .await;
    let events: [Arc<Mutex<Vec<PermissionState>>>; 2] = std::array::from_fn(|_| Arc::default());
    for (node, observed) in [&a, &b].into_iter().zip(&events) {
        let observed = observed.clone();
        node.subscribe(Arc::new(move |event| {
            if let ApiEvent::Permissions(items) = event {
                lock(&observed).extend(
                    items
                        .iter()
                        .filter(|item| item.kind == PermissionKind::Firewall)
                        .map(|item| item.state),
                );
            }
        }));
    }
    pair(&a, &b).await;
    until("actual authenticated incoming Low socket", || {
        [&a, &b].iter().any(|node| node.links().unwrap().tcp_inbound_verified())
    })
    .await;
    let proof_index = usize::from(!a.links().unwrap().tcp_inbound_verified());
    let nodes = [&a, &b];
    let receiver = nodes[proof_index];
    let sender = nodes[1 - proof_index];
    until("inbound proof reached subscribed view", || {
        lock(&events[proof_index]).contains(&PermissionState::Granted)
    })
    .await;
    assert_eq!(
        lock(&events[proof_index])
            .iter()
            .filter(|state| **state == PermissionState::Granted)
            .count(),
        1
    );
    sender.shutdown().await;
    until("last connection proof removed from view", || {
        !receiver.links().unwrap().tcp_inbound_verified()
            && lock(&events[proof_index]).last() == Some(&PermissionState::NotDetermined)
    })
    .await;
    receiver.shutdown().await;
}

pub(crate) fn input_id(node: &Node, peer: DeviceId) -> Option<StreamId> {
    node.input_status()
        .ok()?
        .peers
        .iter()
        .find(|p| p.peer == peer && p.attached)
        .and_then(|p| p.outbound)
}
pub(crate) fn link_id(node: &Node, peer: DeviceId) -> Option<LinkId> {
    node.links()
        .ok()?
        .links()
        .links
        .iter()
        .find(|l| l.peer == peer)
        .map(|l| l.link)
}

#[test]
fn unavailable_contacts_are_effectively_disabled_without_rewriting_preference() {
    crate::test_watchdog::run(module_path!(), "unavailable contacts settings", Some(4), async {
        let dir = tempfile::tempdir().unwrap();
        let config = oink_test_support::network_config(dir.path().join("a"), "a", 0);
        let node = start_test_node(&config, &Displays::new("a")).await;
        assert!(node.settings().accept_contacts);
        let settings = serde_json::to_value(node.input_settings().unwrap()).unwrap();
        assert_eq!(settings["accept_contacts"], false);
        assert_eq!(settings["touchpad_injection_enabled"], true);
        assert_eq!(settings["contacts_injection_available"], false);
        assert!(!node.status().unwrap().accept_contacts);
        assert!(
            node.set_input_settings(serde_json::from_value(serde_json::json!({"accept_contacts":true})).unwrap())
                .is_err()
        );
        node.set_input_settings(
            serde_json::from_value(serde_json::json!({
                "event_frequency":"hz125", "touchpad_injection_enabled":false
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(
            node.settings().accept_contacts,
            "unrelated/read-only patch must preserve stored true"
        );
        assert!(node.input_settings().unwrap().touchpad_injection_enabled);
        node.shutdown().await;
    });
}

#[test]
fn local_contacts_capability_and_effective_preference_recover() {
    crate::test_watchdog::run(module_path!(), "contacts capability facts", Some(4), async {
        let dir = tempfile::tempdir().unwrap();
        let configs = [
            oink_test_support::network_config(dir.path().join("a"), "a", 0),
            oink_test_support::network_config(dir.path().join("b"), "b", 0),
        ];
        let input = Arc::new(FakeInput::new());
        input.set_touchpad_contacts(Some(5));
        let a = Node::start(NodeOptions {
            net: configs[0].clone(),
            input: input.clone(),
            displays: vec![],
            display_backend: Some(Displays::new("a")),
            mode_switch_in_callback: true,
            capture_reports_key_repeat: false,
            native_surfaces: false,
        })
        .await
        .unwrap();
        let b = start_test_node(&configs[1], &Displays::new("b")).await;
        pair(&a, &b).await;
        let (send, receive) = std::sync::mpsc::channel();
        let subscription = a.subscribe(Arc::new(move |event| {
            if let crate::api::ApiEvent::InputSettings(settings) = event {
                let _ = send.send((settings.accept_contacts, settings.contacts_injection_available));
            }
        }));
        receive.try_iter().for_each(drop);
        for available in [false, true, false] {
            input.set_touchpad_contacts(available.then_some(5));
            a.publish_local_options();
            until("local settings view follows injector changes", || {
                receive.try_iter().any(|v| v == (available, available))
            })
            .await;
            assert_eq!(a.input_settings().unwrap().accept_contacts, available);
            assert!(a.input_settings().unwrap().touchpad_injection_enabled);
            assert!(a.settings().accept_contacts);
            if !available {
                let requester = b.clone();
                let target = a.id();
                let result = tokio::task::spawn_blocking(move || {
                    requester.edit_device_option(
                        target.into(),
                        oink_protocol::v1::dto::LocalOption::AcceptContacts,
                        oink_protocol::v1::RawValue::Bool(true),
                    )
                })
                .await
                .unwrap();
                assert!(
                    result.is_err(),
                    "remote owner command cannot enable an unavailable injector"
                );
                assert!(a.settings().accept_contacts);
            }
            // Existing owner facts retain the stored preference; runtime
            // injector availability stays local to this receiver/UI API.
            let preference = b
                .device_facts(a.id())
                .unwrap()
                .preferences()
                .unwrap()
                .unwrap()
                .0
                .into_iter()
                .find(|p| p.option() == Ok(oink_protocol::v1::dto::LocalOption::AcceptContacts))
                .unwrap();
            assert_eq!(preference.value().unwrap(), oink_protocol::v1::RawValue::Bool(true));
        }
        assert!(a.input_settings().unwrap().mac_scroll_feel);
        assert!(b.input_settings().unwrap().mac_scroll_feel);
        assert!(a.input_settings().unwrap().forward_injected_input);
        assert!(b.input_settings().unwrap().forward_injected_input);
        assert!(!a.input_settings().unwrap().take_foreground_on_leave);
        assert!(!b.input_settings().unwrap().take_foreground_on_leave);
        for enabled in [false, true] {
            let node = a.clone();
            tokio::task::spawn_blocking(move || {
                node.set_input_settings(
                    serde_json::from_value(serde_json::json!({
                        "take_foreground_on_leave":enabled, "forward_injected_input":true
                    }))
                    .unwrap(),
                )
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(a.input_settings().unwrap().take_foreground_on_leave, enabled);
            let reloaded = crate::config::AgentConfig::load_from(&configs[0].data_dir).unwrap();
            assert_eq!(reloaded.settings.routing.take_foreground_on_leave, enabled);
            assert!(reloaded.settings.routing.forward_injected_input);
            assert!(
                !b.input_settings().unwrap().take_foreground_on_leave,
                "must not propagate to peer"
            );
            assert!(b.input_settings().unwrap().forward_injected_input);
        }
        for enabled in [true, false] {
            let node = a.clone();
            tokio::task::spawn_blocking(move || {
                node.set_input_settings(
                    serde_json::from_value(serde_json::json!({"forward_injected_input": enabled})).unwrap(),
                )
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(a.input_settings().unwrap().forward_injected_input, enabled);
            assert_eq!(
                a.inner.input_settings.load().forward_injected_input,
                enabled,
                "live capture snapshot"
            );
            assert_eq!(
                crate::config::AgentConfig::load_from(&configs[0].data_dir)
                    .unwrap()
                    .settings
                    .routing
                    .forward_injected_input,
                enabled
            );
            let stored: serde_json::Value =
                serde_json::from_slice(&std::fs::read(configs[0].data_dir.join("settings.json")).unwrap()).unwrap();
            assert_eq!(stored["local"]["routing"]["forward_injected_input"], enabled);
            assert!(
                b.input_settings().unwrap().forward_injected_input,
                "capture preference must not propagate to peer"
            );
        }
        for enabled in [false, true] {
            let node = a.clone();
            tokio::task::spawn_blocking(move || {
                node.set_input_settings(serde_json::from_value(serde_json::json!({"mac_scroll_feel":enabled})).unwrap())
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(a.input_settings().unwrap().mac_scroll_feel, enabled);
            assert_eq!(
                crate::config::AgentConfig::load_from(&configs[0].data_dir)
                    .unwrap()
                    .settings
                    .routing
                    .mac_scroll_feel,
                enabled
            );
            let stored: serde_json::Value =
                serde_json::from_slice(&std::fs::read(configs[0].data_dir.join("settings.json")).unwrap()).unwrap();
            assert!(stored["local"]["routing"].get("mac_scroll_feel").is_none());
            until("touchpad scroll owner preference observed", || {
                b.device_facts(a.id())
                    .and_then(|f| f.preferences().ok().flatten())
                    .is_some_and(|p| {
                        p.0.iter().any(|p| {
                            p.option() == Ok(oink_protocol::v1::dto::LocalOption::MacScrollFeel)
                                && p.value() == Ok(oink_protocol::v1::RawValue::Bool(enabled))
                        })
                    })
            })
            .await;
            let remote = b.device_facts(a.id()).unwrap().preferences().unwrap().unwrap().0;
            assert_eq!(
                remote
                    .iter()
                    .find(|p| p.option() == Ok(oink_protocol::v1::dto::LocalOption::MacScrollFeel))
                    .unwrap()
                    .value()
                    .unwrap(),
                oink_protocol::v1::RawValue::Bool(enabled)
            );
            assert!(
                b.input_settings().unwrap().mac_scroll_feel,
                "owner observation does not overwrite the observing peer preference"
            );
        }
        // Exercise all three owner commands over the authenticated link; the
        // fake backend is the only injector and never calls the native desktop.
        input.set_touchpad_contacts(Some(5));
        a.publish_local_options();
        for (option, field) in [
            (
                oink_protocol::v1::dto::LocalOption::TouchpadInjection,
                "accept_contacts",
            ),
            (
                oink_protocol::v1::dto::LocalOption::NativeMultifinger,
                "native_multifinger",
            ),
            (oink_protocol::v1::dto::LocalOption::MacScrollFeel, "mac_scroll_feel"),
        ] {
            for enabled in [false, true] {
                let requester = b.clone();
                let target = a.id();
                tokio::task::spawn_blocking(move || {
                    requester.edit_device_option(target.into(), option, oink_protocol::v1::RawValue::Bool(enabled))
                })
                .await
                .unwrap()
                .unwrap();
                assert_eq!(
                    serde_json::to_value(a.input_settings().unwrap()).unwrap()[field],
                    enabled
                );
                let reloaded = crate::config::AgentConfig::load_from(&configs[0].data_dir).unwrap();
                assert_eq!(
                    reloaded.owner().value(option),
                    Some(oink_protocol::v1::RawValue::Bool(enabled))
                );
                assert_eq!(
                    serde_json::to_value(b.input_settings().unwrap()).unwrap()[field],
                    field != "accept_contacts"
                );
            }
        }
        a.unsubscribe(subscription);
        a.shutdown().await;
        b.shutdown().await;
    });
}

#[test]
fn contact_acceptance_is_owned_by_the_receiver_and_survives_restart() {
    crate::test_watchdog::run(
        module_path!(),
        "contact_acceptance_is_owned_by_the_receiver_and_survives_restart",
        Some(4),
        async {
            let dir = tempfile::tempdir().unwrap();
            let configs = [
                oink_test_support::network_config(dir.path().join("a"), "a", 0),
                oink_test_support::network_config(dir.path().join("b"), "b", 0),
            ];
            let a = start_test_node(&configs[0], &Displays::new("a")).await;
            let b = start_test_node(&configs[1], &Displays::new("b")).await;
            pair(&a, &b).await;
            let version = a.layout().1;
            let mut settings = a.input_settings().unwrap();
            settings.accept_contacts = false;
            input_preferences(&a, settings).await;
            assert!(!b.input_settings().unwrap().accept_contacts);
            assert!(b.settings().accept_contacts);
            assert_eq!(a.layout().1, version);
            until("receiver preference reaches peer facts", || {
                b.device_facts(a.id())
                    .and_then(|facts| facts.preferences().ok().flatten())
                    .is_some_and(|items| {
                        items.0.iter().any(|item| {
                            item.option() == Ok(oink_protocol::v1::dto::LocalOption::AcceptContacts)
                                && item.value() == Ok(oink_protocol::v1::RawValue::Bool(false))
                        })
                    })
            })
            .await;
            assert!(
                !crate::config::AgentConfig::load_from(&configs[0].data_dir)
                    .unwrap()
                    .settings
                    .accept_contacts
            );
            a.shutdown().await;
            b.shutdown().await;
            let restarted = start_test_node(&configs[0], &Displays::new("a")).await;
            assert!(!restarted.input_settings().unwrap().accept_contacts);
            restarted.shutdown().await;
        },
    );
}

#[cfg(windows)]
#[test]
fn healthy_keyboard_card_does_not_depend_on_optional_service_permission() {
    crate::test_watchdog::run(
        module_path!(),
        "healthy_keyboard_card_does_not_depend_on_optional_service_permission",
        Some(2),
        async {
            use crate::api::PermissionKind;
            use crate::device_cards::{CardAction, CardCondition, ResourceFaultCode, SharingIcon};
            let dir = tempfile::tempdir().unwrap();
            let node = start_test_node(
                &oink_test_support::network_config(dir.path().into(), "keyboard", 0),
                &Displays::new("keyboard"),
            )
            .await;
            // The recording native backend reports real capture attachment to
            // the driver, while installer/service observation is unavailable.
            until("fake backend capture attached", || node.capture_active() == Some(true)).await;
            assert!(
                crate::agent_api::permission_items(&node)
                    .iter()
                    .any(|item| item.kind == PermissionKind::SystemService
                        && item.state == oink_foundation::input::PermissionState::NotDetermined)
            );
            until("healthy capture outcome reaches keyboard card", || {
                node.device_cards().unwrap().cards.iter().any(|card| {
                    card.is_self
                        && card.status.as_ref().is_some_and(|status| {
                            let keyboard = &status.keyboard.resource;
                            keyboard.condition == CardCondition::Ready
                                && keyboard.icon == SharingIcon::Shared
                                && keyboard
                                    .fault
                                    .as_ref()
                                    .is_some_and(|fault| fault.code == ResourceFaultCode::None)
                                && matches!(keyboard.action, CardAction::Invoke { .. })
                        })
                })
            })
            .await;
            node.shutdown().await;
        },
    );
}

#[test]
fn unrelated_input_patch_survives_stored_duplicate_hotkeys() {
    crate::test_watchdog::run(
        module_path!(),
        "unrelated_input_patch_survives_stored_duplicate_hotkeys",
        Some(4),
        async {
            let dir = tempfile::tempdir().unwrap();
            let config = oink_test_support::network_config(dir.path().join("a"), "a", 0);
            let node = start_test_node(&config, &Displays::new("a")).await;
            let list: Vec<_> = [1, 2]
                .into_iter()
                .map(|i| crate::api::Hotkey {
                    action: crate::api::HotkeyAction::MovePointerTo,
                    device: Some(oink_foundation::DeviceId([i; 32]).into()),
                    profile: None,
                    enabled: true,
                    keys: vec!["Ctrl".into(), "Alt".into(), "1".into()],
                })
                .collect();
            let warning_log = dir.path().join("hotkey-warnings.log");
            let file = std::fs::File::create(&warning_log).unwrap();
            let subscriber = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_max_level(tracing::Level::WARN)
                .with_writer(file)
                .finish();
            tracing::subscriber::with_default(subscriber, || {
                node.apply_hotkeys(&list);
                node.apply_hotkeys(&list);
            });
            let warnings = std::fs::read_to_string(warning_log).unwrap();
            assert_eq!(warnings.matches("hotkey duplicates another one").count(), 1);
            crate::node::lock(&node.inner.config).settings.hotkeys = Some(list);
            let cloned = node.clone();
            tokio::task::spawn_blocking(move || {
                cloned
                    .set_input_settings(
                        serde_json::from_value(serde_json::json!({"forward_wheel_by_lines":true})).unwrap(),
                    )
                    .unwrap();
                let mut changed = cloned.input_settings().unwrap().hotkeys;
                // The local lock escape is a single key, malformed edits are rejected.
                changed
                    .iter_mut()
                    .find(|h| h.action == crate::api::HotkeyAction::LockEscape)
                    .unwrap()
                    .keys = vec!["Alt".into(), "X".into()];
                assert!(
                    cloned
                        .set_input_settings(serde_json::from_value(serde_json::json!({"hotkeys":changed})).unwrap())
                        .is_err()
                );
            })
            .await
            .unwrap();
            node.shutdown().await;
        },
    );
}
