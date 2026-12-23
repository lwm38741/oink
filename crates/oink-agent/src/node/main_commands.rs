//! Ordinary-thread input commands and native handoff.
use super::*;
use crate::threads::MainCommand;

impl Node {
    fn accept_ordinary_input(&self, work: &crate::threads::inject::OrdinaryInput) -> bool {
        if !self.input_backend().input_safety().accepts(work.safety) {
            return false;
        }
        if work.expired() {
            if let Ok(input) = self.input_thread() {
                input.report_input_backlog();
            }
            return false;
        }
        true
    }

    pub(super) fn start_main_commands(&self, receive: crate::threads::MainReceiver) -> std::io::Result<()> {
        let weak = Arc::downgrade(&self.inner);
        let worker = std::thread::Builder::new()
            .name("oink-main-commands".into())
            .spawn(move || {
                receive.bind();
                loop {
                    receive.begin_turn();
                    let Some(inner) = weak.upgrade() else { break };
                    if *inner.stop.borrow() {
                        break;
                    }
                    let node = Node { inner };

                    match receive.try_recv() {
                        Ok(command) => {
                            node.main_command(command);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            drop(node);
                            receive.wait();
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            })?;
        lock(&self.inner.ordinary_threads).push(worker);
        Ok(())
    }

    fn main_command(&self, command: MainCommand) {
        match command {
            MainCommand::Wake => {}
            MainCommand::InputStatusChanged => {
                self.sync_notifications();
                self.consume_local_emergency();
                self.publish_local_options();
                self.emit_group();
                self.emit(ApiEvent::Pause(self.pause_status()));
            }
            MainCommand::Activity { from } => {
                if let Ok(links) = self.links() {
                    links.user_activity(if from.is_some() {
                        oink_network::UserActivitySource::Group
                    } else {
                        oink_network::UserActivitySource::Local
                    });
                }
                let _ = crate::threads::declare_activity(self.input_backend().as_ref(), from, self.activity_allowed());
            }
            MainCommand::ResetUserIdle => {
                let target_allows = !cfg!(target_os = "macos")
                    || self.input_status().is_ok_and(|status| {
                        status
                            .focus_info
                            .as_ref()
                            .is_some_and(|focus| focus.holder != self.id())
                    });
                if target_allows && self.activity_allowed() {
                    let _ = self.input_backend().reset_user_idle();
                }
            }
            MainCommand::ExitVolumeKey {
                work,
                source,
                route,
                press_id,
                code,
                pressed,
                repeat,
                modifiers,
            } => {
                if !self.accept_ordinary_input(&work) {
                    return;
                }
                let Some(_action) = oink_routing::input::VolumeKey::from_code(code) else {
                    return;
                };
                let Some(native_action) = oink_audio::volume::KeyAction::from_code(code) else {
                    return;
                };
                let receipt = self.inner.audio.get().map(|audio| {
                    audio.exit_volume_key(oink_audio::volume::KeyEvent {
                        source: oink_network::wire_identity::boot(source),
                        session: (*route.session).clone(),
                        press_id,
                        action: native_action,
                        pressed,
                        repeat,
                        modifiers,
                    })
                });
                drop(receipt);
            }
            MainCommand::Media { event, work } => {
                if !self.accept_ordinary_input(&work) {
                    return;
                }
                // Media control is ordinary work; native routed input stays in InjectHandle.
                let result = self.input_backend().inject(&event);

                if let Err(error) = result {
                    tracing::warn!(%error, "media control failed");
                }
            }
            MainCommand::RoutingStatus { status, work } => {
                if work.as_ref().is_none_or(|work| self.accept_ordinary_input(work)) {
                    self.routing_status(status);
                }
            }
            MainCommand::ResumeSharing { epoch } => {
                let safety = self.input_backend().input_safety();
                if safety.paused
                    && safety.epoch == epoch
                    && let Err(error) = crate::api::AgentApi::set_local_paused(
                        self,
                        crate::device_controls::runtime::fresh_request_id(),
                        false,
                    )
                {
                    tracing::warn!(?error, "resume hotkey could not resume sharing");
                }
            }
        }
    }

    fn activity_allowed(&self) -> bool {
        self.inner.group.get().is_some_and(|group| !group.applied().paused)
            && self.settings().routing.wake_displays_on_input
    }

    fn routing_status(&self, status: StatusEvent) {
        self.notification_status(&status);
        match status {
            StatusEvent::FocusLock { .. } | StatusEvent::LocalGameMode(_) | StatusEvent::LocalPointerLock(_) => {}
            StatusEvent::TouchpadContacts {
                mode,
                frames,
                gestures,
                cancelled,
                ended,
            } => {
                tracing::info!(
                    ?mode,
                    frames,
                    gestures,
                    cancelled,
                    ended,
                    "touchpad contact mode/gesture summary"
                );
            }
            StatusEvent::GameMode(status) => self.emit(ApiEvent::GameMode(status.into())),
            StatusEvent::Focus(focus) => {
                self.emit(ApiEvent::Focus(self.focus_view(&focus)));
            }
            StatusEvent::Hotkey { action } => self.on_hotkey(&action),
            StatusEvent::MouseShortcutRecorded { token, keys } => {
                self.emit(ApiEvent::MouseShortcutRecorded { token, keys })
            }
            StatusEvent::AudioVolumeKey { code } => {
                if let Some(audio) = self.inner.audio.get() {
                    audio.volume_key(code);
                }
            }
            StatusEvent::LayoutChanged | StatusEvent::PeerDisplaysChanged(_) => {
                self.emit_layout();
                self.emit_group();
            }
            StatusEvent::PeerTimedOut(_) | StatusEvent::PeerRecovered(_) => self.emit_group(),
            StatusEvent::ScreenLocalInput(_) | StatusEvent::KeyboardDisabled(_) | StatusEvent::MouseDisabled(_) => {
                self.publish_local_options();
                self.emit_group();
            }
            StatusEvent::InputDisablesReleased => self.persist_input_safety_release(),
            StatusEvent::LocalFactsChanged => self.publish_local_options(),
            StatusEvent::EmergencyStop { .. } => {
                // InputStatusChanged consumes the local trigger sequence exactly once.
                // Received emergency epochs never create another group event.
            }
        }
    }
}

#[cfg(all(windows, test, debug_assertions))]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn permissions_projection_never_queries_native_policy_on_the_command_owner() {
        crate::test_watchdog::run(
            module_path!(),
            "permissions_projection_never_queries_native_policy_on_the_command_owner",
            Some(2),
            async {
                let root = tempfile::tempdir().unwrap();
                // Assemble a production-services node without starting native
                // owners. A UI projection must only read their last observation.
                let node = Node::prepare_with_services(
                    NodeOptions {
                        net: oink_test_support::network_config(root.path().into(), "permission-projection", 0),
                        input: Arc::new(oink_test_support::input::FakeInput::new()),
                        displays: vec![],
                        display_backend: None,
                        mode_switch_in_callback: true,
                        capture_reports_key_repeat: false,
                        native_surfaces: false,
                    },
                    true,
                )
                .unwrap();
                let before = crate::windows_permissions::test_observations();
                let items = crate::agent_api::permission_items(&node);
                assert_eq!(
                    crate::windows_permissions::test_observations(),
                    before,
                    "permission projection blocked the drag command owner on COM/SCM queries"
                );
                assert!(
                    items
                        .iter()
                        .filter(|item| item.kind != crate::api::PermissionKind::Microphone)
                        .all(|item| item.state == PermissionState::NotDetermined)
                );
                let microphone = items
                    .iter()
                    .find(|item| item.kind == crate::api::PermissionKind::Microphone)
                    .unwrap();
                assert_eq!(microphone.state, PermissionState::Granted);
                assert!(!microphone.required);
                node.inner
                    .windows_access
                    .publish(crate::windows_permissions::Observation {
                        firewall: PermissionState::Denied,
                        system_service: PermissionState::Granted,
                    });
                let updated = crate::agent_api::permission_items(&node);
                assert_eq!(updated[0].state, PermissionState::Denied);
                assert_eq!(updated[1].state, PermissionState::Granted);
                assert_eq!(crate::windows_permissions::test_observations(), before);
            },
        );
    }
}
