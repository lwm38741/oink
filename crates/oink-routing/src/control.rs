//! Focus and capture preferences.
//! Membership and owner facts are supplied independently by configuration.

use oink_foundation::DeviceId;
use oink_foundation::Point;
use oink_foundation::input::FeelProfile;
use serde::{Deserialize, Serialize};

pub const WINDOWS_LOCK_CAPABILITY: &str = "oink.input.lock-remote-windows/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsLockRequest {
    pub source: oink_foundation::session::Boot,
    pub target: oink_foundation::session::Boot,
    pub epoch: u64,
    pub id: u64,
}

/// Routing process incarnations participating when a focus handoff was created.
/// Gossip preserves this snapshot; reconnecting must never add a new incarnation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusScope {
    pub members: Vec<(DeviceId, [u8; 16])>,
}

/// Group lock and its unlock tombstone. Ordered by (revision, author).
/// Binding the target to a process incarnation prevents reconnect/restart resurrection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusLock {
    pub revision: u64,
    pub author: DeviceId,
    /// Stable creation epoch/request token; focus gossip may fence newer claims.
    pub epoch: u64,
    pub holder: DeviceId,
    pub session: [u8; 16],
    pub scope: FocusScope,
    pub locked: bool,
}

/// Owner policy used to damp entry before focus reaches this device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryProtection {
    pub locked: bool,
    pub game: bool,
    pub passive_displays: Vec<String>,
}

/// Input effects carried by the current Input stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ControlMsg {
    LocalClick {
        epoch: u64,
        holder: DeviceId,
        scope: FocusScope,
        phase: u8,
    },
    EntryProtection {
        state: EntryProtection,
    },
    /// Keyboard-source physical escape state, sent reliably to its current focus.
    /// Focus changes release the old target and synchronize the new one.
    LockEscape {
        held: bool,
    },
    MovePointer {
        epoch: u64,
        target: DeviceId,
    },
    Feel {
        profile: FeelProfile,
    },
    FocusEnter {
        epoch: u64,
        display: String,
        pos: Point,
        scope: Option<FocusScope>,
        pointer_source: Option<DeviceId>,
    },
    FocusState {
        epoch: u64,
        holder: DeviceId,
        scope: Option<FocusScope>,
        session: Option<[u8; 16]>,
        lock_state: Option<FocusLock>,
    },
    /// A request from any physical input member; None means toggle.
    SetFocusLock {
        epoch: u64,
        locked: Option<bool>,
        target: Option<DeviceId>,
    },
    FocusLock {
        state: FocusLock,
    },
    GameMode {
        epoch: u64,
        generation: u64,
        mode: GameMode,
        detected: bool,
        active: bool,
        cursor_hiding_cause_available: Option<bool>,
    },
    SetGameMode {
        epoch: u64,
        mode: GameMode,
    },
    FocusResume {
        epoch: u64,
        holder: DeviceId,
        scope: FocusScope,
    },
    UserActivity,
    /// First message of every input stream (I0). Whether this device can be
    /// controlled (accessibility permission and the like). Forwarding input to a device
    /// and handing focus to it follow this message, not the device facts. It is declared
    /// only here: when it changes, the writer reopens its input stream.
    InputCapability {
        controllable: bool,
        /// Gesture-only physical contacts supported by the live injector.
        touchpad_contacts: Option<u8>,
    },
    /// Explicit action; never forwarded to a new focus or converted to keys.
    LockRemoteWindows(WindowsLockRequest),
    /// Explicit shortcut handoff; hidden destinations reject ordinary FocusEnter.
    MovePointerEnter {
        epoch: u64,
        display: String,
        pos: Point,
        scope: Option<FocusScope>,
        pointer_source: Option<DeviceId>,
    },
}

/// Manual override of the current focus device's pointer capture detection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    #[default]
    Auto,
    On,
    Off,
}
