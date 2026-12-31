//! A held keyboard-source key allows movement on the same desktop in game mode.
use super::*;

impl Router {
    /// Any driving keyboard can enable readback for this mouse source in game mode.
    pub fn game_escape_readback(&self, source: DeviceId) -> bool {
        self.has_pointer_focus()
            && self.game_mode().active
            && self.input_ready(source)
            && self.pointer_lock_escape_held()
    }

    /// One fresh native sample is consumed by one relative packet. A timeout,
    /// failed read or key release cannot reuse a previously observed position.
    pub fn reconcile_game_escape_snapshot(
        &mut self,
        source: DeviceId,
        position: Option<Point>,
        clip: Option<Option<Rect>>,
    ) {
        self.game.escape_cursor = None;
        if !self.game_escape_readback(source) {
            return;
        }
        if let Some(clip) = clip {
            self.update_system_cursor_clip(clip);
        }
        if let Some(pos) = position.filter(|p| p.x.is_finite() && p.y.is_finite())
            && let Some((key, bounds)) = self.locate(pos)
        {
            let at = ScreenPos::new(ScreenId::new(self.me(), key), bounds.clamp(pos));
            self.game.escape_cursor = Some((source, at.clone()));
            self.pointer = Some(at.clone());
            self.local_cursor = Some(at);
        }
    }
}
