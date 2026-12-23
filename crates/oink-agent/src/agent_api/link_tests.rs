//! Real Node/QUIC/Low tasks; fake OS devices, no desktop validation claim.
use super::*;
use crate::snapshot_tests::{Displays, pair, start_test_node, until};
use oink_network::link::{DialMode, DialOrigin};
use oink_protocol::v1::dto::FactPath;

async fn inspect_link(node: &Node, peer: &Node, relay: Option<&Node>) {
    let expected_path = if relay.is_some() {
        FactPath::Relayed
    } else {
        FactPath::Direct
    };
    let hop = relay.unwrap_or(peer).id();
    until("live link facts and remote OS version", || {
        node.link_config()
            .unwrap()
            .local_facts()
            .links()
            .unwrap()
            .0
            .iter()
            .any(|f| {
                f.peer().unwrap() == oink_network::wire_identity::device(peer.id())
                    && f.path().unwrap() == expected_path
                    && f.next_hop().unwrap() == relay.map(|_| oink_network::wire_identity::device(hop))
                    && f.rtt_us().unwrap().is_some()
                    && f.low_available().unwrap()
            })
            && node
                .device_facts(peer.id())
                .is_some_and(|f| !f.os_version().unwrap().0.is_empty())
    })
    .await;
    let view = AgentApi::group(node).unwrap();
    let link = view
        .members
        .iter()
        .find(|m| m.device.id.0 == peer.id())
        .unwrap()
        .link
        .as_ref()
        .unwrap();
    match (&link.kind, relay) {
        (LinkKind::Direct, None) => {}
        (LinkKind::Relay { via, .. }, Some(r)) => assert_eq!(via.0, r.id()),
        _ => panic!("wrong actual path kind: {:?}", link.kind),
    }
    assert_eq!(link.bulk.as_deref(), Some("available"));
    assert!(link.rtt_ms.is_none_or(|rtt| rtt >= 0.0));
    assert_eq!(AgentApi::status(node).unwrap().network, oink_network::udp_send_status());
}

#[test]
fn simultaneous_dial_keeps_pairing_metadata_link_view_and_diagnostics() {
    crate::test_watchdog::run(
        module_path!(),
        "simultaneous_dial_keeps_pairing_metadata_link_view_and_diagnostics",
        Some(4),
        simultaneous_dial_keeps_pairing_metadata_link_view_and_diagnostics_scenario(),
    );
}

async fn simultaneous_dial_keeps_pairing_metadata_link_view_and_diagnostics_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let configs = ["a", "b"].map(|name| oink_test_support::network_config(dir.path().join(name), name, 0));
    let a = start_test_node(&configs[0], &Displays::new("a")).await;
    let b = start_test_node(&configs[1], &Displays::new("b")).await;
    a.links()
        .unwrap()
        .dial(
            b.id(),
            vec![b.links().unwrap().local_addr()],
            DialMode::DirectOnly,
            DialOrigin::Initial,
        )
        .unwrap();
    b.links()
        .unwrap()
        .dial(
            a.id(),
            vec![a.links().unwrap().local_addr()],
            DialMode::DirectOnly,
            DialOrigin::Initial,
        )
        .unwrap();
    pair(&a, &b).await;
    inspect_link(&a, &b, None).await;
    inspect_link(&b, &a, None).await;
    a.shutdown().await;
    b.shutdown().await;
}

#[test]
fn relayed_node_publishes_link_view_and_diagnostic_samples() {
    crate::test_watchdog::run(
        module_path!(),
        "relayed_node_publishes_link_view_and_diagnostic_samples",
        Some(4),
        relayed_node_publishes_link_view_and_diagnostic_samples_scenario(),
    );
}

async fn relayed_node_publishes_link_view_and_diagnostic_samples_scenario() {
    let dir = tempfile::tempdir().unwrap();
    let configs = ["a", "b", "relay"].map(|name| oink_test_support::network_config(dir.path().join(name), name, 0));
    let a = start_test_node(&configs[0], &Displays::new("a")).await;
    let b = start_test_node(&configs[1], &Displays::new("b")).await;
    let r = start_test_node(&configs[2], &Displays::new("relay")).await;
    oink_network::link::testing::set_direct_blocked(&a.links().unwrap(), b.id(), true);
    oink_network::link::testing::set_direct_blocked(&b.links().unwrap(), a.id(), true);
    pair(&r, &a).await;
    pair(&r, &b).await;
    crate::snapshot_tests::active(&a, &b).await;
    inspect_link(&a, &b, Some(&r)).await;
    inspect_link(&b, &a, Some(&r)).await;
    a.shutdown().await;
    b.shutdown().await;
    r.shutdown().await;
}
