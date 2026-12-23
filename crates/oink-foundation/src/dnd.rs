//! Native capture types shared with platform input backends.
use serde::{Deserialize, Serialize};
/// Public CGEvent submission, independently of a subsequent tap acknowledgement.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageNudgePost {
    pub at: crate::Point,
    pub button: crate::input::MouseButton,
    pub flags: u64,
}

/// Local-only native catcher ownership. This is never serialized or diagnosed
/// with a window handle. The input owner uses its existing capture/warp ledger.
#[derive(Clone, Copy, PartialEq)]
pub struct DragAnchor {
    pub generation: u64,
    pub at: crate::Point,
    /// Windows catcher HWND. Zero on platforms without native window handles.
    pub surface: usize,
}
impl std::fmt::Debug for DragAnchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeDragAnchor")
    }
}
