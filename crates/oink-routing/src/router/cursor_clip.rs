//! Target-owned system confinement. No platform calls or game-mode inference.
use super::*;
#[derive(Default)]
pub(super) struct CursorClip {
    pub(super) rect: Option<Rect>,
    suppressed: u64,
}

impl Router {
    /// A fresh target-side observation. Only Windows exposes this constraint;
    /// the backend has already excluded its explicitly owned source clip.
    pub(super) fn update_system_cursor_clip(&mut self, clip: Option<Rect>) {
        let clip = clip.filter(|r| {
            [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
                .into_iter()
                .all(f64::is_finite)
                && r.w >= 1.
                && r.h >= 1.
        });
        if self.cursor_clip.rect != clip {
            self.cursor_clip.rect = clip;
        }
    }
    /// Install a single native readback's constraint before adopting its base.
    /// Do not emit a clamp of the obsolete predicted point ahead of the rebase.
    pub fn reconcile_target_snapshot(&mut self, position: Option<Point>, clip: Option<Option<Rect>>) {
        if let Some(clip) = clip {
            self.update_system_cursor_clip(clip);
        }
        if self.game_mode().active {
            self.reconcile_game_escape_snapshot(self.last_pointer_source.unwrap_or(self.me()), position, None);
            self.clamp_system_cursor_clip();
            return;
        }
        if let Some(position) = position {
            self.reconcile_target_cursor(position);
        }
        self.clamp_system_cursor_clip();
    }
    pub fn set_system_cursor_clip(&mut self, clip: Option<Rect>) {
        self.update_system_cursor_clip(clip);
        self.clamp_system_cursor_clip();
    }
    fn clamp_system_cursor_clip(&mut self) {
        if let Some(at) = self.pointer.as_ref().and_then(|p| self.system_clip_position(p.local))
            && self.pointer.as_ref() != Some(&at)
        {
            self.pointer = Some(at.clone());
            self.local_cursor = Some(at.clone());
            if !self.game_mode().active {
                self.out.push(Output::Inject(InjectEvent::MoveTo { pos: at.local }));
            }
        }
    }
    /// Lifetime cumulative candidates suppressed by system confinement.
    pub fn system_cursor_clip_status(&self) -> (Option<Rect>, u64) {
        (self.cursor_clip.rect, self.cursor_clip.suppressed)
    }
    pub(super) fn system_clip_active(&self) -> bool {
        self.holder == self.me()
            && !self.paused
            && self.cursor_clip.rect.is_some_and(|clip| {
                // An exact monitor rectangle has no inset. It must not disable that
                // monitor's external Oink channels merely because Windows reports it.
                self.cfg.os != Os::Windows
                    || !self
                        .pointer
                        .as_ref()
                        .and_then(|p| self.displays.iter().find(|d| d.key == p.screen.display))
                        .is_some_and(|d| d.bounds == clip)
            })
    }
    #[cfg(test)]
    pub(super) fn system_clip_blocks_exit(&self) -> bool {
        self.system_clip_active()
            && !(self.cfg.os == Os::Windows
                && self.pointer_lock_escape_held()
                && self
                    .pointer
                    .as_ref()
                    .and_then(|p| self.displays.iter().find(|d| d.key == p.screen.display))
                    .is_some_and(|d| self.cursor_clip.rect.is_some_and(|clip| passive_clip(clip, d.bounds))))
    }
    pub(super) fn system_clip_position(&self, p: Point) -> Option<ScreenPos> {
        if !self.system_clip_active() {
            return None;
        }
        let clip = self.cursor_clip.rect?;
        // Intersect with every actual display, not the group's canvas. A clip
        // may span screens and negative origins, or contain desktop gaps.
        self.displays
            .iter()
            .filter_map(|d| {
                let x = clip.x.max(d.bounds.x);
                let y = clip.y.max(d.bounds.y);
                let right = clip.right().min(d.bounds.right());
                let bottom = clip.bottom().min(d.bounds.bottom());
                if right - x < 1. || bottom - y < 1. {
                    return None;
                }
                let at = Point::new(p.x.clamp(x, right - 1.), p.y.clamp(y, bottom - 1.));
                let distance = (p.x - at.x).hypot(p.y - at.y);
                Some((ScreenPos::new(ScreenId::new(self.me(), &d.key), at), distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(at, _)| at)
    }
    pub(super) fn system_clip_remote_motion(&mut self, from: &ScreenPos, delta: (f64, f64)) -> bool {
        if !self.system_clip_active() {
            return false;
        }
        if let Some(at) = self.system_clip_position(Point::new(from.local.x + delta.0, from.local.y + delta.1)) {
            if at.local != Point::new(from.local.x + delta.0, from.local.y + delta.1) {
                self.cursor_clip.suppressed = self.cursor_clip.suppressed.saturating_add(1);
            }
            self.pointer = Some(at.clone());
            self.local_cursor = Some(at.clone());
            self.out.push(Output::Inject(InjectEvent::MoveToWithDelta {
                pos: at.local,
                dx: delta.0,
                dy: delta.1,
            }));
        }
        true
    }
    pub(super) fn system_clip_local_motion(&mut self, cursor: Option<Point>) -> bool {
        if !self.system_clip_active() {
            return false;
        }
        if let Some(at) = cursor.and_then(|p| self.system_clip_position(p)) {
            self.pointer = Some(at.clone());
            self.local_cursor = Some(at);
        }
        true
    }
    pub(super) fn constrain_system_clip_outputs(&mut self) {
        if !self.system_clip_active() {
            return;
        }
        if let Some(at) = self.pointer.as_ref().and_then(|p| self.system_clip_position(p.local)) {
            self.pointer = Some(at.clone());
            self.local_cursor = Some(at);
        }
        // FocusEnter, recall/restore and other absolute placements must use the
        // same resolved pixels as the virtual pointer, including the first frame.
        let mut outputs = std::mem::take(&mut self.out);
        for output in &mut outputs {
            let position = match output {
                Output::Inject(InjectEvent::MoveTo { pos } | InjectEvent::MoveToWithDelta { pos, .. }) => pos,
                Output::RestoreLocal { at } => at,
                _ => continue,
            };
            if let Some(at) = self.system_clip_position(*position) {
                *position = at.local;
            }
        }
        self.out = outputs;
    }
}

/// Windows games (including VALORANT / Unreal menus) can show the system
/// cursor while ClipCursor uses a one-pixel inset, e.g. (1,1)-(3839,2159)
/// on 3840x2160. Those pixels make Oink's real screen edge unreachable.
/// Accept only 0..=2 physical pixels on EVERY side, with at least one inset:
/// all-zero means no clip, while larger insets are intentional confinement.
/// Compare raw half-open PMv2 rectangles against EACH monitor's DisplayInfo
/// bounds, including negative origins, never against the group canvas or an
/// intersection. A clip spanning monitors has a negative gap on each candidate
/// and stays ordinary confinement; we must not manufacture passive internal seams.
#[cfg(test)]
pub(super) fn passive_clip(clip: Rect, bounds: Rect) -> bool {
    let gaps = [
        clip.x - bounds.x,
        clip.y - bounds.y,
        bounds.right() - clip.right(),
        bounds.bottom() - clip.bottom(),
    ];
    clip.w >= 1. && clip.h >= 1. && gaps.iter().all(|gap| (0. ..=2.).contains(gap)) && gaps.iter().any(|gap| *gap > 0.)
}
