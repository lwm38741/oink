//! Real business owners over two isolated loopback LinkLayers and ConfigModules.
//! No native input/audio/clipboard backends or installed application are started.
use super::{StreamModule, machine::State};
use crate::config_module::{ConfigDeps, ConfigModule, group_store, local_records::AddressStore};
use oink_foundation::{DeviceId, realtime::Tier, session::Boot};
use oink_network::{group_state::State as GroupState, identity::Identity, link::*, negotiation::OfferProfile};
use oink_protocol::{
    frame::{StreamCode, StreamKind, StreamTag},
    v1::{
        self, Message, RawValue as V, dto,
        schema::{WireDto, WireValue},
    },
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Application {
    fail: AtomicBool,
    failures: AtomicUsize,
}
impl crate::config_module::ConfigApplication for Application {
    fn apply_state(&self, _: &group_store::StoredGroupState) -> Result<(), String> {
        if self.fail.load(Ordering::Acquire) {
            self.failures.fetch_add(1, Ordering::Relaxed);
            Err("synthetic application failure".into())
        } else {
            Ok(())
        }
    }
}
struct Node {
    _directory: tempfile::TempDir,
    links: LinkLayer,
    group: ConfigModule,
    config: Arc<std::sync::Mutex<crate::config::AgentConfig>>,
    owner_gate: Arc<std::sync::Mutex<()>>,
    application: Arc<Application>,
    port: ModulePort,
}
pub(crate) trait Owner: StreamModule {
    const KIND: StreamKind;
    fn create(links: LinkLayer, config: ConfigModule) -> Self;
    fn current(&self, peer: DeviceId) -> Option<StreamId>;
    fn incoming(&self, peer: DeviceId) -> Option<StreamId>;
    fn state(&self, peer: DeviceId) -> Option<State>;
    fn replace(&mut self, peer: DeviceId, message: Message);
    fn tick(&mut self, now: Instant) -> Vec<(DeviceId, Message)>;
    fn post(&mut self, peer: DeviceId, message: &Message, now: Instant) -> Result<(), PostError>;
    fn retry(&self) -> Option<Instant>;
}
pub(crate) struct Fixture<O> {
    nodes: Vec<Node>,
    owner: O,
    peer: DeviceId,
    link: LinkId,
    remote_link: LinkId,
}
const KINDS: &[StreamKind] = &[
    StreamKind::Audio,
    StreamKind::Diagnostics,
    StreamKind::Input,
    StreamKind::Wallpaper,
];
impl<O: Owner> Fixture<O> {
    pub(crate) async fn start() -> Self {
        Self::start_members(2).await
    }
    pub(crate) async fn start_members(count: u8) -> Self {
        Self::start_profile(count, None).await
    }
    pub(crate) async fn start_profile(count: u8, omitted_capability: Option<&str>) -> Self {
        Self::start_topology(count, omitted_capability, false).await
    }

    async fn start_topology(count: u8, omitted_capability: Option<&str>, relayed: bool) -> Self {
        let identities = (41..41 + count)
            .map(|n| Arc::new(Identity::from_seed([n; 32])))
            .collect::<Vec<_>>();
        let mut state = GroupState::create(&identities[0], "synthetic", "test-os", 100).unwrap();
        for identity in identities.iter().skip(1) {
            let roster = state
                .roster()
                .add(&identities[0], identity.id(), "synthetic", "test-os", 100)
                .unwrap();
            state = state.with_roster(&roster).unwrap();
        }
        let mut pending = Vec::new();
        for (i, identity) in identities.into_iter().enumerate() {
            let directory = tempfile::tempdir().unwrap();
            let stored = group_store::StoredGroupState::new(identity.id(), state.wire().clone()).unwrap();
            group_store::save(&directory.path().join(group_store::STATE_FILE), &stored).unwrap();
            // QUIC and Low TCP share a port. Reserve both actual sockets;
            // probing and closing them leaves a gap before network startup.
            let network = oink_test_support::network_config(directory.path().into(), "synthetic", 0);
            let profile = OfferProfile {
                capabilities: v1::registry::CAPABILITIES
                    .iter()
                    .filter(|cap| i == 0 || Some(**cap) != omitted_capability)
                    .map(|s| (*s).to_owned())
                    .collect(),
                audio: oink_audio::negotiation::audio(),
                ..Default::default()
            };
            let (links, config_port) = LinkLayer::start(LinkConfig {
                profile,
                identity: identity.clone(),
                boot: Boot {
                    device_id: identity.id(),
                    nonce: [41 + i as u8; 16],
                },
                bind: (network.bind_ip, network.port).into(),
                tier: Tier::Elevated,
            })
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "isolated lifecycle LinkLayer bind {}:{}: {error:?}",
                    network.bind_ip, network.port
                )
            });
            let port = links.register(KINDS);
            pending.push((directory, identity, network, links, config_port, port));
        }
        if relayed {
            oink_network::link::testing::set_direct_blocked(&pending[0].3, pending[1].1.id(), true);
            oink_network::link::testing::set_direct_blocked(&pending[1].3, pending[0].1.id(), true);
        }
        let addresses = pending
            .iter()
            .map(|(_, id, _, links, _, _)| (id.id(), vec![links.local_addr()]))
            .collect::<Vec<_>>();
        let mut nodes = Vec::new();
        for (directory, identity, network, links, config_port, port) in pending {
            let mut hints = AddressStore::load(directory.path()).unwrap();
            for (peer, addresses) in &addresses {
                for address in addresses {
                    hints.remember(*peer, *address).unwrap();
                }
            }
            let application = Arc::new(Application::default());
            let config = Arc::new(std::sync::Mutex::new(
                crate::config::AgentConfig::load_from_with_device_name(directory.path(), "synthetic".into()).unwrap(),
            ));
            let owner_gate = Arc::new(std::sync::Mutex::new(()));
            let group = ConfigModule::start_with_config(
                ConfigDeps {
                    config: config.clone(),
                    owner_gate: owner_gate.clone(),
                    data_dir: directory.path().into(),
                    links: links.clone(),
                    port: config_port,
                    identity,
                    application: application.clone(),
                },
                network,
            )
            .unwrap();
            nodes.push(Node {
                _directory: directory,
                links,
                group,
                config,
                owner_gate,
                application,
                port,
            });
        }
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                if nodes.iter().all(|n| {
                    n.group
                        .members()
                        .members
                        .iter()
                        .filter(|m| !m.is_self)
                        .all(|m| m.online && m.facts.is_some() && n.group.peer_agreement(m.device).is_some())
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("both real ConfigModules should admit the signed roster and exchange Facts");
        let peer = nodes[1].links.boot().device_id;
        let link = nodes[0].links.links().by_peer(peer).unwrap().link;
        let remote_link = nodes[1]
            .links
            .links()
            .by_peer(nodes[0].links.boot().device_id)
            .unwrap()
            .link;
        let owner = O::create(nodes[0].links.clone(), nodes[0].group.clone());
        let mut this = Self {
            nodes,
            owner,
            peer,
            link,
            remote_link,
        };
        this.pump().await;
        assert_eq!(
            this.owner.current(peer),
            None,
            "first use, not readiness, opens business streams"
        );
        this
    }
    async fn pump(&mut self) {
        while let Ok(Some(event)) = tokio::time::timeout(Duration::from_millis(1), self.nodes[0].port.next()).await {
            match event {
                ModuleEvent::LinkReady { link, peer } => self.owner.link_ready(link, peer),
                ModuleEvent::LinkLost { link, peer, reason } => self.owner.link_lost(link, peer, reason),
                ModuleEvent::Inbound(stream) => self.owner.inbound(stream),
                ModuleEvent::InboundLow(low) => self.owner.inbound_low(*low),
                ModuleEvent::StreamClosed { stream, reason } => self.owner.stream_closed(stream, reason),
                ModuleEvent::PathChanged { .. } => {}
                ModuleEvent::ProtocolViolation { violation, .. } => panic!("fixture protocol violation: {violation:?}"),
            }
        }
    }
    async fn remote_inbound(&mut self, kind: StreamKind) -> InboundStream {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Some(ModuleEvent::Inbound(stream)) = self.nodes[1].port.next().await {
                    assert_eq!(stream.tag.kind, kind);
                    return stream;
                }
            }
        })
        .await
        .expect("outbound owner stream reaches the peer")
    }
    async fn opened(&mut self, message: Message) -> RecvStream {
        self.owner.replace(self.peer, message.clone());
        self.owner.tick(Instant::now());
        let stream = self.remote_inbound(O::KIND).await;
        let (mut rx, _) = stream.accept(QueueSpec::reliable(O::KIND).1, QueueSpec::datagram(O::KIND));
        assert_eq!(read(&mut rx).await, message, "opening carries current state");
        rx
    }
    async fn inbound(&mut self, ordinal: u32, message: &Message) -> SendStream {
        let (tx, _) = self.nodes[1]
            .links
            .open_stream(
                self.remote_link,
                O::KIND.priority(),
                StreamTag { kind: O::KIND, ordinal },
                QueueSpec::reliable(O::KIND).0,
                None,
            )
            .unwrap();
        tx.post(encode(message).unwrap()).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                self.pump().await;
                if self
                    .owner
                    .incoming(self.peer)
                    .is_some_and(|id| id.tag.ordinal == ordinal)
                {
                    break;
                }
            }
        })
        .await
        .expect("owner accepts incoming stream");
        tx
    }
    async fn deliveries(&mut self) -> Vec<(DeviceId, Message)> {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                self.pump().await;
                let messages = self.owner.tick(Instant::now());
                if !messages.is_empty() {
                    return messages;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("owner delivers business message")
    }
    async fn closed(&mut self, old: StreamId) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while self.owner.current(self.peer) == Some(old) {
                self.pump().await;
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("owner observes peer close");
    }
    pub(crate) fn owner_store(
        &self,
        index: usize,
    ) -> (
        Arc<std::sync::Mutex<crate::config::AgentConfig>>,
        Arc<std::sync::Mutex<()>>,
    ) {
        (self.nodes[index].config.clone(), self.nodes[index].owner_gate.clone())
    }
    pub(crate) fn context(&self, index: usize) -> (LinkLayer, ConfigModule) {
        (self.nodes[index].links.clone(), self.nodes[index].group.clone())
    }
    pub(crate) fn port(&mut self, index: usize) -> &mut ModulePort {
        &mut self.nodes[index].port
    }
    pub(crate) async fn stop(self) {
        drop(self.owner);
        for node in &self.nodes {
            node.group.stop().await;
            node.links.stop().await;
        }
    }
}
fn encode(message: &Message) -> v1::Result<Vec<u8>> {
    v1::frame::encode(message, v1::limits::RELIABLE_FRAME)
}
async fn read(rx: &mut RecvStream) -> Message {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(bytes) = rx.take().expect("stream remains open") {
                return v1::frame::OpaqueFrame::parse_exact(&bytes, v1::limits::RELIABLE_FRAME)
                    .unwrap()
                    .decode()
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("opening arrives")
}

pub(super) fn message(kind: StreamKind, sequence: u64) -> Message {
    match kind {
        StreamKind::Audio => Message::AudioState(
            dto::AudioState::from_raw(
                [
                    (3, 0u32.write()),
                    (4, false.write()),
                    (5, false.write()),
                    (7, false.write()),
                    (8, 100u16.write()),
                    (9, false.write()),
                    (10, sequence.write()),
                    (11, 0u64.write()),
                    (12, V::Array(vec![])),
                    (13, V::Array(vec![])),
                    (14, dto::AudioPhase::Idle.write()),
                ]
                .into(),
            )
            .unwrap(),
        ),
        StreamKind::Diagnostics => Message::DiagnosticsHello(
            dto::DiagnosticsHello::from_raw(
                [
                    (1, V::Text(format!("synthetic-{sequence}"))),
                    (2, true.write()),
                    (3, false.write()),
                    (4, false.write()),
                ]
                .into(),
            )
            .unwrap(),
        ),
        _ => unreachable!(),
    }
}

fn input_message(sequence: u32) -> Message {
    Message::InputKey(
        dto::InputKey::from_raw([(1, 4u32.write()), (2, false.write()), (102, sequence.write())].into()).unwrap(),
    )
}

pub(super) async fn failures<O: Owner>() {
    let mut f = Fixture::<O>::start().await;
    let mut rx = f.opened(message(O::KIND, 1)).await;
    // The peer's independently written direction must stay attached throughout.
    let reverse = f.inbound(1, &message(O::KIND, 50)).await;
    let incoming = f.owner.incoming(f.peer).unwrap();
    f.deliveries().await;
    // Keep a different kind (I0) alive as well; no native backend is involved.
    let (sentinel, _) = f.nodes[0]
        .links
        .open_stream(
            f.link,
            StreamKind::Input.priority(),
            StreamTag {
                kind: StreamKind::Input,
                ordinal: 1,
            },
            QueueSpec::reliable(StreamKind::Input).0,
            None,
        )
        .unwrap();
    sentinel.post(encode(&input_message(7)).unwrap()).unwrap();
    let (mut sentinel_rx, _) = f.remote_inbound(StreamKind::Input).await.accept(
        QueueSpec::reliable(StreamKind::Input).1,
        QueueSpec::datagram(StreamKind::Input),
    );
    assert_eq!(read(&mut sentinel_rx).await, input_message(7));
    for (index, reason) in [
        StreamClosed::Peer(StreamCode::Resend),
        StreamClosed::Peer(StreamCode::Invalid),
    ]
    .into_iter()
    .enumerate()
    {
        let old = f.owner.current(f.peer).unwrap();
        let StreamClosed::Peer(code) = reason else {
            unreachable!()
        };
        f.nodes[1].links.close_stream(rx.id(), code);
        f.closed(old).await;
        assert_eq!(f.owner.state(f.peer), Some(State::Backoff));
        assert_eq!(f.owner.incoming(f.peer), Some(incoming));
        let due = f.owner.retry().unwrap();
        if index > 0 {
            f.owner.tick(due - Duration::from_nanos(1));
            assert_eq!(f.owner.current(f.peer), None, "does not reopen before backoff deadline");
        }
        let current = message(O::KIND, 10 + index as u64);
        f.owner.replace(f.peer, current.clone());
        f.owner.tick(due);
        let new = f.owner.current(f.peer).unwrap();
        assert_eq!(new.tag.ordinal, old.tag.ordinal + 1);
        let (mut next, _) = f
            .remote_inbound(O::KIND)
            .await
            .accept(QueueSpec::reliable(O::KIND).1, QueueSpec::datagram(O::KIND));
        assert_eq!(read(&mut next).await, current);
        f.owner.stream_closed(old, StreamClosed::Peer(StreamCode::Unsupported));
        assert_eq!(
            f.owner.current(f.peer),
            Some(new),
            "late old close cannot affect replacement"
        );
        reverse
            .post(encode(&message(O::KIND, 70 + index as u64)).unwrap())
            .unwrap();
        assert!(!f.deliveries().await.is_empty());
        sentinel.post(encode(&input_message(8)).unwrap()).unwrap();
        assert_eq!(
            read(&mut sentinel_rx).await,
            input_message(8),
            "other kind survives every owner fault"
        );
        rx = next;
    }
    let old = f.owner.current(f.peer).unwrap();
    f.nodes[1].links.close_stream(rx.id(), StreamCode::Unsupported);
    f.closed(old).await;
    assert_eq!(f.owner.state(f.peer), Some(State::Closed));
    f.owner.tick(Instant::now() + Duration::from_secs(60));
    assert_eq!(f.owner.current(f.peer), None);
    f.owner.facts_changed(f.peer, false);
    assert_eq!(
        f.owner.current(f.peer),
        None,
        "unchanged periodic facts do not clear unsupported"
    );
    f.owner.facts_changed(f.peer, true);
    assert!(
        f.owner.current(f.peer).is_some(),
        "changed capabilities permit another first opening"
    );
    f.stop().await;
}

pub(super) async fn replacement_and_pause<O: Owner>() {
    let mut f = Fixture::<O>::start().await;
    let _rx = f.opened(message(O::KIND, 1)).await;
    let outgoing = f.owner.current(f.peer).unwrap();
    let old_tx = f.inbound(1, &message(O::KIND, 2)).await;
    let old = f.owner.incoming(f.peer).unwrap();
    f.deliveries().await;
    let new_tx = f.inbound(2, &message(O::KIND, 3)).await;
    let new = f.owner.incoming(f.peer).unwrap();
    assert_eq!(f.deliveries().await.last().unwrap().1, message(O::KIND, 3));
    f.owner.stream_closed(old, StreamClosed::Local);
    assert_eq!(f.owner.incoming(f.peer), Some(new));
    assert_eq!(
        f.owner.current(f.peer),
        Some(outgoing),
        "inbound replacement never replaces outbound"
    );
    let _ = old_tx.post(encode(&message(O::KIND, 99)).unwrap());
    f.owner.pause_changed(true);
    let obeys = !matches!(O::KIND, StreamKind::Audio | StreamKind::Diagnostics);
    assert_eq!(f.owner.current(f.peer).is_none(), obeys);
    assert_eq!(f.owner.incoming(f.peer), Some(new));
    new_tx.post(encode(&message(O::KIND, 4)).unwrap()).unwrap();
    assert_eq!(f.deliveries().await.last().unwrap().1, message(O::KIND, 4));
    f.owner.pause_changed(false);
    assert_eq!(f.owner.incoming(f.peer), Some(new));
    f.owner.link_lost(f.link, f.peer, LinkLost::Stopped);
    assert_eq!(f.owner.current(f.peer), None);
    assert_eq!(f.owner.incoming(f.peer), None);
    f.stop().await;
}

pub(super) async fn full<O: Owner>() {
    let mut f = Fixture::<O>::start().await;
    let _rx = f.opened(message(O::KIND, 1)).await;
    let old = f.owner.current(f.peer).unwrap();
    let msg = message(O::KIND, 2);
    // No await: saturate this owner's actual bounded SendStream queue.
    let mut full = false;
    for _ in 0..100_000 {
        if f.owner.post(f.peer, &msg, Instant::now()) == Err(PostError::Full) {
            full = true;
            break;
        }
    }
    assert!(full, "real bounded queue must reject at capacity");
    assert_eq!(f.owner.state(f.peer), Some(State::Backoff));
    let current = message(O::KIND, 3);
    f.owner.replace(f.peer, current.clone());
    f.owner.tick(f.owner.retry().unwrap_or_else(Instant::now));
    let new = f.owner.current(f.peer).unwrap();
    assert_eq!(new.tag.ordinal, old.tag.ordinal + 1);
    let (mut rx, _) = f
        .remote_inbound(O::KIND)
        .await
        .accept(QueueSpec::reliable(O::KIND).1, QueueSpec::datagram(O::KIND));
    assert_eq!(read(&mut rx).await, current);
    f.stop().await;
}

pub(super) async fn failed_application<O: Owner>() {
    let mut f = Fixture::<O>::start().await;
    let _rx = f.opened(message(O::KIND, 1)).await;
    let _reverse = f.inbound(1, &message(O::KIND, 2)).await;
    let old = f.owner.current(f.peer);
    let incoming = f.owner.incoming(f.peer);
    f.nodes[0].application.fail.store(true, Ordering::Release);
    let old_version = f.nodes[0].group.applied().version.clone();
    f.nodes[1]
        .group
        .edit_settings(Box::new(|settings| settings.walls = !settings.walls))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while f.nodes[0].application.failures.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("real config owner attempts and fails incoming group application");
    f.pump().await;
    assert_eq!(f.nodes[0].group.applied().version, old_version);
    assert_eq!(f.owner.current(f.peer), old);
    assert_eq!(f.owner.incoming(f.peer), incoming);
    assert!(f.nodes[0].links.links().ready(f.peer));
    f.owner.post(f.peer, &message(O::KIND, 3), Instant::now()).unwrap();
    f.nodes[0].application.fail.store(false, Ordering::Release);
    tokio::time::timeout(Duration::from_secs(3), async {
        while f.nodes[0].group.applied().version == old_version {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("config retry succeeds without replacing any links");
    f.owner.pause_changed(f.nodes[0].group.applied().paused);
    assert_eq!(f.owner.incoming(f.peer), incoming);
    f.stop().await;
}

macro_rules! owner_lifecycle_tests {
    ($owner:ident, $kind:ident, $replace:expr) => {
        crate::streams::lifecycle_tests::owner_lifecycle_tests!($owner, $kind, $replace, |message| message);
    };
    ($owner:ident, $kind:ident, $replace:expr, $project:expr) => {
        #[cfg(all(test, debug_assertions))]
        mod lifecycle {
            use super::*;
            use crate::streams::lifecycle_tests::{self as cases, Owner};
            impl Owner for $owner {
                const KIND: StreamKind = StreamKind::$kind;
                fn create(links: LinkLayer, config: ConfigModule) -> Self {
                    Self::new(links, config)
                }
                fn current(&self, peer: DeviceId) -> Option<StreamId> {
                    self.peers
                        .get(&peer)
                        .and_then(|p| p.tx.as_ref())
                        .map(SendStream::id)
                }
                fn incoming(&self, peer: DeviceId) -> Option<StreamId> {
                    self.peers
                        .get(&peer)
                        .and_then(|p| p.rx.as_ref())
                        .map(RecvStream::id)
                }
                fn state(&self, peer: DeviceId) -> Option<crate::streams::machine::State> {
                    self.peers.get(&peer).map(|p| p.machine.state())
                }
                fn replace(&mut self, peer: DeviceId, message: Message) {
                    ($replace)(self, peer, message);
                }
                fn tick(&mut self, now: Instant) -> Vec<(DeviceId, Message)> {
                    self.poll(now)
                        .into_iter()
                        .map(|(peer, message)| (peer, ($project)(message)))
                        .collect()
                }
                fn post(&mut self, peer: DeviceId, message: &Message, now: Instant) -> Result<(), PostError> {
                    self.send(peer, message, now)
                }
                fn retry(&self) -> Option<Instant> {
                    self.deadline()
                }
            }
            #[test]
            fn owner_failures_reopen_current_state_without_disturbing_other_streams() {
                crate::test_watchdog::run(
                    module_path!(),
                    "owner_failures_reopen_current_state_without_disturbing_other_streams",
                    None,
                    owner_failures_reopen_current_state_without_disturbing_other_streams_scenario(),
                );
            }

            async fn owner_failures_reopen_current_state_without_disturbing_other_streams_scenario() {
                cases::failures::<$owner>().await;
            }
            #[test]
            fn owner_inbound_replacement_pause_resume_and_link_loss() {
                crate::test_watchdog::run(
                    module_path!(),
                    "owner_inbound_replacement_pause_resume_and_link_loss",
                    None,
                    owner_inbound_replacement_pause_resume_and_link_loss_scenario(),
                );
            }

            async fn owner_inbound_replacement_pause_resume_and_link_loss_scenario() {
                cases::replacement_and_pause::<$owner>().await;
            }
            #[test]
            fn owner_real_queue_full_reopens_with_current_state() {
                crate::test_watchdog::run(
                    module_path!(),
                    "owner_real_queue_full_reopens_with_current_state",
                    None,
                    owner_real_queue_full_reopens_with_current_state_scenario(),
                );
            }

            async fn owner_real_queue_full_reopens_with_current_state_scenario() {
                cases::full::<$owner>().await;
            }
            #[test]
            fn owner_config_application_failure_preserves_both_directions() {
                crate::test_watchdog::run(
                    module_path!(),
                    "owner_config_application_failure_preserves_both_directions",
                    None,
                    owner_config_application_failure_preserves_both_directions_scenario(),
                );
            }

            async fn owner_config_application_failure_preserves_both_directions_scenario() {
                cases::failed_application::<$owner>().await;
            }
        }
    };
}
pub(super) use owner_lifecycle_tests;

async fn capability_changes<O: Owner>() {
    let capability = match O::KIND {
        StreamKind::Audio => "oink.audio/1",
        _ => unreachable!(),
    };
    // Optional capabilities belong to a connection's negotiated agreement.
    // Fresh links are required to change them; periodic Facts cannot grant one.
    for enabled in [false, true] {
        let mut f = Fixture::<O>::start_profile(2, (!enabled).then_some(capability)).await;
        f.owner.replace(f.peer, message(O::KIND, 1));
        f.owner.tick(Instant::now());
        assert_eq!(f.owner.current(f.peer).is_some(), enabled);
        let current = f.owner.current(f.peer);
        f.owner.facts_changed(f.peer, false);
        f.owner.facts_changed(f.peer, true);
        assert_eq!(
            f.owner.current(f.peer),
            current,
            "Facts never changes negotiated support"
        );
        f.stop().await;
    }
}
#[test]
fn audio_obeys_negotiated_capabilities_across_new_links() {
    crate::test_watchdog::run(
        module_path!(),
        "audio_obeys_negotiated_capabilities_across_new_links",
        None,
        audio_obeys_negotiated_capabilities_across_new_links_scenario(),
    );
}

async fn audio_obeys_negotiated_capabilities_across_new_links_scenario() {
    capability_changes::<super::audio::AudioStreams>().await;
}
