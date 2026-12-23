use super::*;

impl Router {
    /// Observe hardware keys before owner pause, keyboard guard, or overlay gates.
    /// Repeated downs cannot rearm until the real Escape release is observed.
    pub fn observe_emergency_event(&mut self, event: &CapturedEvent, _now: Micros) -> bool {
        self.observe_lock_escape_event(event);
        if !event.physical {
            return false;
        }
        let InputEvent::Key { code, pressed } = event.event else {
            return false;
        };
        if !pressed {
            self.physical_keys.remove(&code);
            if code == KeyCode::ESCAPE {
                return std::mem::take(&mut self.escape_consumed);
            }
            return false;
        }
        let fresh = self.physical_keys.insert(code);
        if code != KeyCode::ESCAPE {
            return false;
        }
        if !fresh {
            return self.escape_consumed;
        }
        let held = |a, b| self.physical_keys.contains(&a) || self.physical_keys.contains(&b);
        if self.cfg.settings.emergency_combo
            && held(KeyCode::LEFT_CTRL, KeyCode::RIGHT_CTRL)
            && held(KeyCode::LEFT_ALT, KeyCode::RIGHT_ALT)
            && held(KeyCode::LEFT_SHIFT, KeyCode::RIGHT_SHIFT)
        {
            self.escape_consumed = true;
            self.trigger_emergency();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(router: &mut Router, code: KeyCode, pressed: bool, physical: bool, now: Micros) {
        router.on_local_event(
            &CapturedEvent {
                time_us: now,
                physical,
                source: SourceKind::Keyboard,
                cursor: None,
                event: InputEvent::Key { code, pressed },
            },
            now,
        );
    }
    fn stops(router: &mut Router) -> usize {
        router
            .drain_outputs()
            .iter()
            .filter(|out| matches!(out, Output::Status(StatusEvent::EmergencyStop { .. })))
            .count()
    }
    fn router() -> Router {
        Router::new(
            RouterConfig::new(
                oink_foundation::session::Boot {
                    device_id: DeviceId([1; 32]),
                    nonce: [DeviceId([1; 32]).0[0]; 16],
                },
                "local",
                Os::Other,
            ),
            Arc::new(crate::SimpleLayout::new()),
        )
    }

    #[test]
    fn disabled_keyboard_brightness_is_local_only_with_local_or_remote_focus() {
        for remote in [false, true] {
            let mut r = router();
            r.set_keyboard_disabled(true);
            if remote {
                r.holder = DeviceId([2; 32]);
                r.claim = r.holder;
            }
            r.drain_outputs();
            for usage in [0x6F, 0x70, 0x79, 0x7A, 0x7C] {
                let code = KeyCode::new(KeyCode::PAGE_CONSUMER, usage);
                assert!(!r.keyboard_key_blocked(Some(code)));
                for pressed in [true, true, false] {
                    assert_eq!(
                        r.on_local_event(
                            &CapturedEvent {
                                time_us: 1,
                                physical: true,
                                source: SourceKind::Keyboard,
                                cursor: None,
                                event: InputEvent::Key { code, pressed },
                            },
                            1
                        ),
                        Disposition::Pass
                    );
                    assert!(
                        !r.drain_outputs()
                            .iter()
                            .any(|o| matches!(o, Output::Send { .. } | Output::Inject(_)))
                    );
                }
            }
            for code in [KeyCode::keyboard(0x3A), KeyCode::new(KeyCode::PAGE_CONSUMER, 0xE9)] {
                assert!(r.keyboard_key_blocked(Some(code)));
            }
            assert!(r.keyboard_disabled());
        }
    }

    #[test]
    fn physical_chord_works_while_guarded_and_synthetic_modifiers_do_not_count() {
        for physical in [false, true] {
            let mut r = router();
            r.set_fully_paused(true);
            r.set_keyboard_disabled(true);
            for code in [KeyCode::LEFT_CTRL, KeyCode::RIGHT_ALT, KeyCode::LEFT_SHIFT] {
                key(&mut r, code, true, physical, 0);
            }
            key(&mut r, KeyCode::ESCAPE, true, true, 1);
            assert_eq!(stops(&mut r), usize::from(physical));
        }
    }
}
