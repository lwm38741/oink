//! Startup and reset assembly for the backend.
use super::*;
use crate::config_module::{ConfigDeps, ConfigModule};
use crate::threads::input::{InputCommand, InputSnapshots, InputThread};
use oink_foundation::realtime::Tier;
use oink_network::link::{LinkConfig, LinkLayer};

impl Node {
    #[cfg(test)]
    pub(crate) fn offer_profile() -> oink_network::negotiation::OfferProfile {
        application_profile()
    }

    #[cfg(test)]
    pub(crate) fn offer_profile_for(profile: super::Profile) -> oink_network::negotiation::OfferProfile {
        offer_profile(profile.components())
    }

    pub(super) async fn start_sharing(&self) -> anyhow::Result<()> {
        self.start_sharing_with_profile(offer_profile(self.inner.profile.components()))
            .await
    }

    pub(super) async fn start_sharing_with_profile(
        &self,
        profile: oink_network::negotiation::OfferProfile,
    ) -> anyhow::Result<()> {
        let components = self.inner.profile.components();
        // The caller serializes first start/reset. Check before LinkLayer::start: even
        // a bound socket would violate the IPC-only unreadable-state contract.
        crate::config_module::group_store::load(
            &self.inner.data_dir.join(crate::config_module::group_store::STATE_FILE),
            self.id(),
        )
        .context("read group state before sharing")?;
        if components.companions
            && let Some(backend) = &self.inner.display_backend
        {
            backend
                .initialize_visibility(&self.inner.data_dir)
                .context("initialize display visibility storage")?;
        }
        lock(&self.inner.controls)
            .pause
            .set_remote_desktop(self.remote_desktop());
        let initial_displays = self.current_displays().context("read initial displays")?;
        {
            let _gate = self.owner_gate();
            lock(&self.inner.config)
                .seed_screen_preferences(
                    initial_displays
                        .iter()
                        .map(|display| (display.key.as_str(), display.is_virtual)),
                )
                .context("persist initial screen preferences")?;
        }
        let (links, config_port) = LinkLayer::start(LinkConfig {
            profile,
            identity: self.inner.identity.clone(),
            boot: self.inner.boot,
            bind: (self.inner.network.bind_ip, self.inner.network.port).into(),
            // Selected from the loaded two-tier measurements on native systems.
            // The network owner still enforces every class/round time budget.
            tier: Tier::Realtime,
        })
        .await
        .context("bind backend network")?;
        if self.inner.native_surfaces {
            self.watch_system_appearance();
        }
        // Registration precedes discovery and every possible ready notification.
        // A profile without a component leaves its stream kinds unregistered:
        // the link layer then refuses those streams as Unsupported (protocol v1).
        let input_port = links.register(crate::streams::input::KINDS);
        let audio_port = components.audio.then(|| links.register(crate::streams::audio::KINDS));

        self.inner
            .links
            .set(links.clone())
            .map_err(|_| anyhow::anyhow!("network already started"))?;

        let group = ConfigModule::start_with_config(
            ConfigDeps {
                config: self.inner.config.clone(),
                owner_gate: self.inner.owner_gate.clone(),
                data_dir: self.inner.data_dir.clone(),
                links: links.clone(),
                port: config_port,
                identity: self.inner.identity.clone(),
                application: Arc::new(Application(Arc::downgrade(&self.inner))),
            },
            self.inner.network.clone(),
        )
        .context("start configuration owner")?;
        self.inner
            .group
            .set(group.clone())
            .map_err(|_| anyhow::anyhow!("configuration already started"))?;
        #[cfg(windows)]
        if self.inner.native_services && self.profile() == Profile::User {
            group
                .require_console_displays()
                .context("guard console display publication")?;
        }
        // Initial inputs are published before the input owner takes its first turn.
        // The module retains startup state and broadcasts later changes itself.
        self.publish_local_options();
        self.publish_owner_preferences()
            .map_err(|e| anyhow::anyhow!("initial pause: {e:?}"))?;
        self.publish_local_permissions();
        #[cfg(windows)]
        let initial_displays = {
            let node = self.clone();
            tokio::task::spawn_blocking(move || node.current_displays())
                .await
                .context("join Windows startup display layout")??
        };
        let initial_group = group.clone();
        let suppress_displays = self.remote_desktop();
        tokio::task::spawn_blocking(move || {
            if suppress_displays {
                Ok(())
            } else {
                initial_group.initialize_displays(initial_displays)
            }
        })
        .await
        .context("join display initialization")?
        .context("initialize group displays")?;
        let settings = self.settings();
        let inject = crate::threads::inject::start_with_backend(self.inner.input_backend.clone(), Box::new(|_| {}))
            .context("start input injector")?;
        let (main, receive) = crate::threads::main_channel();
        let _ = self.inner.main_commands.set(main.clone());

        let (input, notices) = InputThread::start(
            links.boot(),
            InputSnapshots {
                mode_switch_in_callback: self.inner.mode_switch_in_callback,
                capture_reports_key_repeat: self.inner.capture_reports_key_repeat,
                local_input_transform: settings.input_transform.clone(),
                layout: group.router_layout(),
                settings: self.inner.input_settings.clone(),
                environment: self.inner.input_environment.clone(),
            },
            inject,
            main,
        )
        .context("start input owner")?;
        let input = Arc::new(input);
        self.inner
            .input
            .set(input.clone())
            .map_err(|_| anyhow::anyhow!("input already started"))?;
        // Native input must not use the layout catalog's retained disabled targets.
        self.refresh_active_input_displays()
            .context("read active input displays")?;
        input.send(InputCommand::Hotkeys(crate::hotkeys::bindings(
            &self.effective_hotkeys(),
        )));
        input.send(InputCommand::LocalFeel(self.inner.input_backend.feel_profile()));
        input.send(InputCommand::EventFrequency(settings.event_frequency));
        let injection = self.inner.input_backend.injection_available();
        input.send(InputCommand::InjectionAvailable(injection));
        let mut tasks = vec![crate::streams::input::InputStreams::spawn_with_port(
            links,
            group.clone(),
            input,
            notices,
            !inject_blocked(&self.inner.input_backend.permissions()) && injection != Some(false),
            input_port,
        )];
        if let Some(audio_port) = audio_port {
            let (audio, audio_task) =
                crate::audio::start_link_runtime(self.clone(), audio_port).context("start audio owner")?;
            self.inner
                .audio
                .set(audio)
                .map_err(|_| anyhow::anyhow!("audio already started"))?;
            tasks.push(audio_task);
        }

        tasks.extend(self.start_prelogin_export());
        lock(&self.inner.tasks).extend(tasks);
        self.start_main_commands(receive)?;
        self.start_observers()?;

        *lock(&self.inner.group_unreadable) = None;
        self.emit_group();
        self.emit_layout();
        Ok(())
    }

    pub(crate) async fn reset_unreadable_group(&self) -> api::ApiResult<()> {
        let _startup = self.inner.startup.lock().await;
        if self.inner.group.get().is_some() || lock(&self.inner.group_unreadable).is_none() {
            return Err(api::ApiError::InvalidState {
                message: "组状态可以读取，不能重置运行中的共享".into(),
            });
        }
        crate::config_module::reset_group_state(self.data_dir(), &self.inner.identity).map_err(|error| {
            api::ApiError::Unavailable {
                message: error.to_string(),
            }
        })?;
        self.start_sharing().await.map_err(|error| api::ApiError::Unavailable {
            message: error.to_string(),
        })?;
        Ok(())
    }
}

struct Application(std::sync::Weak<Inner>);
impl crate::config_module::ConfigApplication for Application {
    fn apply_state(&self, _state: &crate::config_module::group_store::StoredGroupState) -> Result<(), String> {
        let _inner = self.0.upgrade().ok_or("backend stopped")?;
        Ok(())
    }
}

/// Offer only the capabilities of installed components. Without audio,
/// companions or pairing, peers never open those streams or pairing with this
/// backend; the v1 baseline (including the clipboard decoder) stays offered.
fn offer_profile(components: super::Components) -> oink_network::negotiation::OfferProfile {
    let mut profile = application_profile();
    if components.audio && components.companions && components.pairing {
        return profile;
    }
    let mut removed: Vec<&str> = Vec::new();
    if !components.audio {
        removed.extend(oink_audio::negotiation::CAPABILITIES);
        profile.audio = Vec::new();
    }
    if !components.companions {
        removed.extend(["oink.notify/1", "oink.notify.microphone/1"]);
    }
    if !components.pairing {
        removed.push("oink.pairing/1");
    }
    profile.capabilities.retain(|c| !removed.contains(&c.as_str()));
    profile
}

/// Capabilities describe implemented modules. Local projection permission is
/// enforced by its stream owner so toggling it never requires reconnecting.
fn application_profile() -> oink_network::negotiation::OfferProfile {
    let mut profile = oink_network::negotiation::OfferProfile::default();
    profile.capabilities.extend(
        oink_audio::negotiation::CAPABILITIES
            .iter()
            .copied()
            .chain([
                "oink.input.relative/1",
                "oink.input.gestures/1",
                "oink.input.contacts/1",
                "oink.pointer.move/1",
                "oink.pointer.move-hidden/1",
                "oink.focus.local-click/1",
                "oink.pointer.lock-escape/1",
                "oink.pointer.entry-protection/1",
                "oink.input.edge-trigger/1",
                "oink.device-resources/1",
                "oink.device-options/1",
                "oink.input.mouse-disabled/1",
                "oink.input.accessibility/1",
                "oink.input.touchpad-options/1",
                "oink.input.keymap-none/1",
                oink_routing::control::WINDOWS_LOCK_CAPABILITY,
                "oink.input.scroll-pixels/1",
                "oink.notify/1",
                "oink.notify.microphone/1",
            ])
            .map(str::to_owned),
    );
    profile.capabilities.sort();
    profile.capabilities.dedup();
    profile.audio = oink_audio::negotiation::audio();
    profile
}
