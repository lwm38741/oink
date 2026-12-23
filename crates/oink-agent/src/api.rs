//! Typed local queries, commands, and events shared by the service, UI, and CLI.
//! [`AgentApi`] is implemented by the local Node and by the IPC client.
//! [`Request`] uses `{method, params}` and [`ApiEvent`] uses `{type, data}`.
//! Device-card fields use camelCase; other payloads follow their serde declarations.
//! Device and group identifiers are canonical strings. Owner revisions use decimal
//! strings to preserve their full range in JavaScript. Layout coordinates use
//! normalized reference units, while timestamps use Unix milliseconds.
//! Device-card TypeScript contracts live beside their Rust types in `device_cards`.

mod notifications;
pub mod pairing;
mod preference_patch;
mod preferences;
pub use notifications::*;
pub use preference_patch::PreferencePatch;
pub(crate) mod request_context;
pub use preferences::UiPreferences;

pub use oink_autostart::{LaunchAtLoginState, LaunchAtLoginStatus};

use std::fmt;
use std::sync::Arc;

use oink_display::layout as dl;
use oink_foundation::display::DisplayInfo;
use oink_foundation::input::{FeelProfile, PermissionState};
use oink_foundation::{DeviceId, GroupId, Point, Rect, Size};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// ───────────────────────────── 标识 ─────────────────────────────

/// 界面 API 中的设备 ID：序列化为 64 位十六进制字符串（`DeviceId` 本身序列化为字节数组，用于协议）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceKey(pub DeviceId);

/// 界面 API 中的设备组 ID：序列化为 32 位十六进制字符串。
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupKey(pub GroupId);

impl DeviceKey {
    /// 短指纹，如 `K7Q2-9XMF`。
    pub fn short(&self) -> String {
        self.0.short()
    }
}

impl From<DeviceId> for DeviceKey {
    fn from(id: DeviceId) -> Self {
        Self(id)
    }
}

impl From<GroupId> for GroupKey {
    fn from(id: GroupId) -> Self {
        Self(id)
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceKey({})", self.0.short())
    }
}

impl fmt::Debug for GroupKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GroupKey({})", &self.0.to_hex()[..8])
    }
}

impl Serialize for DeviceKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.to_hex())
    }
}

impl<'de> Deserialize<'de> for DeviceKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        parse_hex::<32>(&s)
            .map(|b| Self(DeviceId(b)))
            .ok_or_else(|| serde::de::Error::custom("设备 ID 应为 64 位十六进制"))
    }
}

impl Serialize for GroupKey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.to_hex())
    }
}

impl<'de> Deserialize<'de> for GroupKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        parse_hex::<16>(&s)
            .map(|b| Self(GroupId(b)))
            .ok_or_else(|| serde::de::Error::custom("设备组 ID 应为 32 位十六进制"))
    }
}

fn parse_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, pair) in s.as_bytes().chunks(2).enumerate() {
        let hi = char::from(pair[0]).to_digit(16)?;
        let lo = char::from(pair[1]).to_digit(16)?;
        out[i] = (hi * 16 + lo) as u8;
    }
    Some(out)
}

/// 一块屏幕：哪台设备的哪块显示器（`display` 即 [`DisplayInfo::key`]）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ScreenKey {
    pub device: DeviceKey,
    pub display: String,
}

impl From<&dl::ScreenId> for ScreenKey {
    fn from(id: &dl::ScreenId) -> Self {
        Self {
            device: DeviceKey(id.device),
            display: id.display.clone(),
        }
    }
}

impl From<&ScreenKey> for dl::ScreenId {
    fn from(k: &ScreenKey) -> Self {
        dl::ScreenId::new(k.device.0, k.display.clone())
    }
}

// ───────────────────────────── 错误 ─────────────────────────────

/// Typed local failures. Clients translate codes; Unavailable and
/// InvalidArgument preserve actionable reasons for users to display and copy.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ApiError {
    /// 服务未运行或尚未就绪。
    Unavailable {
        #[serde(default)]
        message: String,
    },
    /// 引用的设备、屏幕、请求等不存在（可能已被移除或过期）。
    NotFound {
        #[serde(skip)]
        message: String,
    },
    /// 参数不合法（例如 IP 地址格式错误、名称为空）。
    InvalidArgument {
        #[serde(default)]
        message: String,
    },
    /// 当前状态不允许这个操作（例如已有进行中的加入流程）。
    InvalidState {
        #[serde(skip)]
        message: String,
    },
    /// 网络错误（例如手动输入的 IP 连不上）。
    Network {
        #[serde(skip)]
        message: String,
    },
    /// 本系统或本版本不支持。
    Unsupported {
        #[serde(skip)]
        message: String,
    },
    InvalidAddress,
    NotMember,
    PersistenceFailed,
    NetworkStopped,
    Internal {
        #[serde(skip)]
        message: String,
    },
}

impl ApiError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable { .. } => "unavailable",
            Self::NotFound { .. } => "not_found",
            Self::InvalidArgument { .. } => "invalid_argument",
            Self::InvalidState { .. } => "invalid_state",
            Self::Network { .. } => "network",
            Self::Unsupported { .. } => "unsupported",
            Self::InvalidAddress => "invalid_address",
            Self::NotMember => "not_member",
            Self::PersistenceFailed => "persistence_failed",
            Self::NetworkStopped => "network_stopped",
            Self::Internal { .. } => "internal",
        }
    }
    pub fn problem(&self) -> crate::device_cards::UserFacingProblem {
        use crate::device_cards::{UserFacingCode as Code, UserFacingProblem};
        let code = match self {
            Self::Unavailable { .. } => Code::LocalServiceUnavailable,
            Self::NotFound { .. } => Code::DeviceUnavailable,
            Self::InvalidArgument { .. } => Code::InvalidValue,
            Self::InvalidAddress => Code::InvalidAddress,
            Self::NotMember => Code::NotMember,
            Self::PersistenceFailed => Code::PersistenceFailed,
            Self::NetworkStopped => Code::NetworkStopped,
            Self::InvalidState { .. } => Code::StateConflict,
            Self::Network { .. } => Code::LinkLost,
            Self::Unsupported { .. } => Code::Unsupported,
            Self::Internal { .. } => Code::BackendFailed,
        };
        UserFacingProblem {
            code,
            unknown_code: None,
            native_code: None,
            retry_after_ms: None,
        }
    }
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidAddress => "invalid_address",
            Self::NotMember => "not_member",
            Self::PersistenceFailed => "persistence_failed",
            Self::NetworkStopped => "network_stopped",
            Self::Unavailable { message }
            | Self::NotFound { message }
            | Self::InvalidArgument { message }
            | Self::InvalidState { message }
            | Self::Network { message }
            | Self::Unsupported { message }
            | Self::Internal { message } => message,
        }
    }
}

impl Serialize for ApiError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let fields = if matches!(self, Self::Unavailable { .. } | Self::InvalidArgument { .. }) {
            3
        } else {
            2
        };
        let mut value = serializer.serialize_struct("ApiError", fields)?;
        value.serialize_field("code", self.code())?;
        value.serialize_field("problem", &self.problem())?;
        if let Self::Unavailable { message } | Self::InvalidArgument { message } = self {
            value.serialize_field("message", message)?;
        }

        value.end()
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;

// ───────────────────────── 界面框架（core） ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Os {
    Macos,
    Windows,
    Linux,
    Other,
}

/// 一台设备的基本信息。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: DeviceKey,
    /// 短指纹（`DeviceId::short`），配对时供用户核对。
    pub fingerprint: String,
    pub name: String,
    pub os: Os,
    /// 如「macOS 26.0」「Windows 11 24H2」。
    pub os_version: String,
    /// 机型，如「MacBook Pro (16-inch, 2024)」；未知为 `None`。
    pub model: Option<String>,
    /// Oink 版本。
    pub app_version: String,
}

/// 服务进程的状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Starting,
    Running,
    /// 用户暂停了共享：键鼠与剪贴板都只在本机。
    Paused,
    /// 在运行，但有功能不可用（例如缺少权限），详情见 `alerts`。
    Degraded,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupSummary {
    pub id: GroupKey,
    pub member_count: u32,
    pub online_count: u32,
}

/// 焦点：全局唯一的指针当前在哪台设备的哪块屏幕上。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Focus {
    pub device: DeviceKey,
    pub device_name: String,
    /// [`DisplayInfo::key`]。
    pub display: Option<String>,
    pub display_name: Option<String>,
    pub is_local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AlertKind {
    /// 必需的系统权限未授予。
    PermissionMissing {
        permissions: Vec<PermissionItem>,
    },
    /// macOS 安全输入被某个程序开启，截获不到键盘。
    SecureInput {
        app: Option<String>,
    },
    PeerOffline {
        device: DeviceKey,
    },
    /// 出现了没有物理位置的新屏幕，建议在布局里摆放。
    NewScreen {
        screen: ScreenKey,
    },
    /// The source user triggered emergency pause. Each receiving owner records
    /// its own pause and requires an explicit user resume.
    EmergencyStop {
        device: DeviceKey,
    },
    DisplayInfoUnavailable {
        screen: ScreenKey,
    },
    Other,
    /// 链路重做：组状态文件读不出来（损坏、格式不认识、不是本机的）。后台没有启动共享，只提供 IPC；
    /// 界面据此提示，并给出「重置回初始状态」（[`AgentApi::reset_group_state`]）。
    GroupStateUnreadable,
    /// Local display enumeration failed continuously beyond the settling window.
    /// Shared screen resource faults (including injection) are not enumeration results.
    DisplayEnumerationFailed {
        device: DeviceKey,
    },
}

/// 需要用户注意的异常（托盘图标、状态页显示）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    /// 同一个问题的 ID 保持不变，界面据此去重。
    pub id: String,
    pub level: AlertLevel,
    pub kind: AlertKind,
    pub problem: Option<crate::device_cards::UserFacingProblem>,
    pub at_ms: i64,
}

/// 界面框架需要的总体状态（托盘菜单、侧栏、顶栏）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PauseStatus {
    pub paused: bool,
    pub scope: PauseScope,
    pub revision: u64,
    pub author: Option<DeviceKey>,
    /// Current member display name; null if the author is no longer in the group.
    pub author_name: Option<String>,
    /// The local pause was triggered by an emergency event.
    pub emergency: bool,
    pub reason: crate::device_cards::PauseReason,
    /// True only after the backend has joined and removed its tap/hook thread.
    pub capture_detached: bool,
    /// Local teardown/restart or owner safety cleanup is still pending.
    pub settling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseScope {
    Local,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub this_device: DeviceSummary,
    /// Present even for a group of one. Absent only in the recovery state where the
    /// group file is unreadable and sharing has not started.
    pub group: Option<GroupSummary>,
    pub service: ServiceState,
    /// 「共享键鼠与剪贴板」总开关（托盘菜单）。
    pub sharing_enabled: bool,
    pub pause: PauseStatus,
    /// 「锁定当前焦点」：指针不会离开当前焦点设备。
    pub focus_lock: Option<DeviceSummary>,
    pub focus: Option<Focus>,
    /// 首次启动引导是否已完成；未完成时界面显示引导。
    pub alerts: Vec<Alert>,
}

// ─────────────────────── 设备与配对（net） ───────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PeerState {
    Online,
    Connecting,
    Offline {
        last_seen_ms: Option<i64>,
    },
    /// 按记住的地址连不上，组内其他成员也没有它的新地址：提示用户重新输入 IP。
    AddressStale {
        last_address: String,
    },
}

/// 连接方式。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LinkKind {
    /// 同网段自动发现后直连。
    Direct,
    /// 用户手动输入 IP 后建立的直连。
    ManualIp,
    /// 经组内另一台设备中继。
    Relay { via: DeviceKey, via_name: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkInfo {
    pub kind: LinkKind,
    /// 实际直连地址，如 `192.0.2.10:47470`；中转链路没有端到端地址。
    pub remote_address: Option<String>,
    /// 往返延迟（毫秒）。
    pub rtt_ms: Option<f64>,
    /// 丢包率（百分比）。
    pub loss_pct: f64,
    /// 剪贴板文件等大块数据走哪条连接：`separate <地址>`（独立连接）、`on_demand`（需要时建立）、
    /// `relayed via <设备>` 或 `unavailable`（原因见 bulk_unavailable）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk_unavailable: Option<BulkUnavailableInfo>,
}

/// Backend failure details; UI can display message and resolve hop device names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulkUnavailableInfo {
    pub from: DeviceKey,
    pub to: DeviceKey,
    pub reason: String,
    pub port: Option<u16>,
    pub message: String,
}

/// 本组的一个成员（包括本机）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub device: DeviceSummary,
    pub is_self: bool,
    pub state: PeerState,
    pub reachable: bool,
    /// Facts have no expiry interval; retained for the UI projection and always true.
    pub facts_fresh: bool,
    /// Compatibility projection of keyboard_mode; offline/unknown is None.
    pub keyboard_disabled: Option<bool>,
    pub mouse_mode: Option<oink_foundation::input::InputMode>,
    pub keyboard_mode: Option<oink_foundation::input::InputMode>,
    pub input_transform: Option<InputTransform>,
    pub screen_disabled: Option<bool>,
    pub screen_local_input: Option<bool>,
    pub sharing: SharingState,
    /// 与本机的连接；本机自己为 `None`。
    pub link: Option<LinkInfo>,
    /// 由谁加入本组（介绍人名称）；建组的设备为 `None`。
    pub added_by: Option<String>,
    pub added_at_ms: i64,
    pub display_count: u32,
    /// 该设备的手感档案（输入设置里显示「跟随源设备」的当前值）。
    pub feel: Option<FeelProfile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupView {
    pub id: Option<GroupKey>,
    /// 本机排在第一位。
    pub members: Vec<Member>,
}

/// 与一台设备的共享状态，由链路就绪、本机暂停、输入流接上三者合成。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharingState {
    /// 链路没有就绪，或本机已暂停。
    NotSharing,
    /// 链路就绪、本机未暂停，输入流还没有接上。
    Establishing,
    /// 链路就绪、本机未暂停，输入流接上。
    Active,
}

impl SharingState {
    pub fn derive(link_ready: bool, paused: bool, input_attached: bool) -> Self {
        match (link_ready && !paused, input_attached) {
            (false, _) => Self::NotSharing,
            (true, false) => Self::Establishing,
            (true, true) => Self::Active,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Ethernet,
    Wifi,
    Vpn,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalAddress {
    pub ip: String,
    /// 网卡名，如「Wi-Fi」「以太网」。
    pub interface: String,
    pub kind: InterfaceKind,
}

/// 「本机信息」：本机的所有 IP 与监听端口。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub addresses: Vec<LocalAddress>,
    /// QUIC 端口，默认 47470。
    pub port: u16,
    /// Actual Low TCP port, announced independently by the frozen Low::Info.
    pub low_port: Option<u16>,
}

// Shared layout geometry.
//
// The canvas edits the logical layout, preserving gaps without displaying portals,
// walls or dead zones. Offline screens keep their positions but appear off and do
// not participate in portal calculations. This API exposes screens and positions;
// portal geometry stays inside the backend in `oink_display::layout`.

/// 屏幕物理尺寸的来源（与 `oink_display::layout::SizeSource` 对应）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeSource {
    /// 系统报告（EDID 等）且通过合理性检查。
    Reported = 0,
    /// 读不到或不合理，按分辨率估算：界面提示用户填写尺寸。
    Estimated = 1,
    /// 用户填写。
    Manual = 3,
}

/// 布局中的一块屏幕。坐标：毫米，x 向右、y 向下。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    pub key: ScreenKey,
    pub device_name: String,
    pub os: Os,
    /// Missing snapshots retain a layout-only placeholder. Its pixel dimensions
    /// are zero (unknown), never inferred from OS coordinates, which may be points.
    pub display: DisplayInfo,
    /// 物理尺寸（毫米）；手感换算按它。
    pub size: Size,
    pub size_source: SizeSource,
    /// 左上角在**逻辑布局**（保留屏幕间隙的布局）中的位置（毫米）。画布按它绘制，编辑也改它。
    pub origin: Point,
    /// 该屏的指针速度增益（默认 1.0，范围 0.1–10）。
    pub gain: f64,
    /// Extra pointer speed multiplier used only for foreign pointer sources.
    pub remote_gain: f64,
    /// 不参与布局与传送门（仅由用户隐藏）。
    pub hidden: bool,
    /// Visible/editable placement whose device cannot be a focus target.
    pub device_disabled: bool,
    /// 所属设备当前是否已连接：`true` 画成亮屏，`false` 画成熄屏（传送门计算时视为不存在）。
    pub online: bool,
}

impl Screen {
    pub fn rect(&self) -> Rect {
        Rect::new(self.origin.x, self.origin.y, self.size.w, self.size.h)
    }
}

/// One rigid computer's native-origin canvas placement. Scale is uniform
/// canvas units per native OS point/pixel; screens never carry editable extents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub device: DeviceKey,
    pub origin: Point,
    pub scale: f64,
}

/// 一组屏幕及其外接矩形（布局及预览共用）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutGeometry {
    /// 全部屏幕，包括隐藏的与未连接设备的。
    pub screens: Vec<Screen>,
    /// 未隐藏屏幕的外接矩形。
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutSource {
    /// 自动排列的初始布局。
    Default,
    /// 用户手动摆放。
    Manual,
}

/// 已保存的布局（组内同步）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// 每次保存加一；组内同步时用来判断新旧。
    pub revision: u64,
    pub source: LayoutSource,
    pub geometry: LayoutGeometry,
}

/// [`layout_geometry`] 需要的每块屏幕的附加信息（布局本身不含设备名与完整的显示器信息）。
#[derive(Clone, Debug)]
pub struct ScreenMeta {
    pub device_name: String,
    pub os: Os,
    /// 该屏最近一次上报的显示器信息；`None`（例如离线设备的信息没保存）时由布局中的放置信息补出。
    pub display: Option<DisplayInfo>,
}

impl From<dl::SizeSource> for SizeSource {
    fn from(s: dl::SizeSource) -> Self {
        match s {
            dl::SizeSource::Reported => Self::Reported,
            dl::SizeSource::Estimated => Self::Estimated,
            dl::SizeSource::Manual => Self::Manual,
        }
    }
}

/// 把逻辑布局（`oink_display::layout::Layout`）转成界面的 [`LayoutGeometry`]。
///
/// Drawing data comes from `layout.view(online)`, including screen geometry and availability.
/// 尺寸来源与增益取自对应的 `ScreenPlacement`；`meta` 给出设备名、系统与显示器信息，返回 `None` 的屏幕跳过。
/// 服务进程与假数据都用它，保证界面看到的是同一套规整后的布局。
pub fn layout_geometry(
    layout: &dl::Layout,
    owners: &std::collections::BTreeMap<DeviceId, dl::OwnerLayoutPreferences>,
    online: impl Fn(&DeviceId) -> bool,
    meta: impl Fn(&dl::ScreenId) -> Option<ScreenMeta>,
) -> LayoutGeometry {
    let view = layout.view(owners, online);
    let screens: Vec<Screen> = view
        .screens
        .iter()
        .filter_map(|v| {
            let m = meta(&v.id)?;
            let placement = layout.screen(&v.id)?;
            let mut display = m.display.unwrap_or_else(|| {
                tracing::debug!(device = %v.id.device, display = %v.id.display,
                    "display snapshot unavailable; using layout-only placeholder with unknown pixels");
                DisplayInfo {
                    key: v.id.display.clone(),
                    name: v.name.clone(),
                    bounds: placement.local,
                    pixel_width: 0,
                    pixel_height: 0,
                    reference_extent: None,
                    rotation_deg: 0,
                    is_primary: v.primary,
                    is_builtin: v.builtin,
                    is_virtual: false,
                }
            });
            display.bounds = placement.local;
            display.name = v.name.clone();
            display.is_primary = v.primary;
            display.is_builtin = v.builtin;
            Some(Screen {
                key: ScreenKey::from(&v.id),
                device_name: m.device_name,
                os: m.os,
                display,
                size: Size::new(v.rect.w, v.rect.h),
                size_source: placement.size_source.into(),
                origin: Point::new(v.rect.x, v.rect.y),
                gain: owners
                    .get(&v.id.device)
                    .cloned()
                    .unwrap_or_default()
                    .screen(placement)
                    .gain,
                remote_gain: owners
                    .get(&v.id.device)
                    .cloned()
                    .unwrap_or_default()
                    .screen(placement)
                    .remote_gain,
                hidden: !v.enabled,
                device_disabled: if placement.device_visibility_known {
                    placement.device_hidden
                } else {
                    owners.get(&v.id.device).is_some_and(|owner| !owner.screen_shared)
                },
                online: v.online,
            })
        })
        .collect();
    let visible: Vec<Rect> = screens.iter().filter(|s| !s.hidden).map(Screen::rect).collect();
    let bounds = bounds_of_rects(&visible).or(view.bounds).unwrap_or_default();
    LayoutGeometry { screens, bounds }
}

fn bounds_of_rects(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.right(), first.bottom());
    for r in &rects[1..] {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.right());
        y1 = y1.max(r.bottom());
    }
    Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

// ───────────────────────── 输入设置（core） ─────────────────────────
//
// The service converts these local fields to and from routing settings.

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputTransform {
    pub macos: oink_foundation::input_transform::TargetTransform,
    pub windows: oink_foundation::input_transform::TargetTransform,
    pub overrides: Vec<InputTargetOverride>,
    /// Read-only per-entry self limitations; ignored when sending an edit.
    #[serde(default, skip_deserializing)]
    pub local_exclusions: Vec<InputLocalExclusion>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputLocalExclusion {
    pub scope: String,
    pub target: Option<DeviceKey>,
    pub mapping: oink_foundation::input_transform::KeyMapping,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputTargetOverride {
    pub target: DeviceKey,
    pub reverse_wheel: Option<bool>,
    pub keyboard: Option<oink_foundation::input_transform::KeyboardMapping>,
}
impl InputTransform {
    pub fn initial(os: &str) -> Self {
        oink_foundation::input_transform::InputTransform::initial(os).into()
    }
    pub fn with_local_exclusions(mut self, source: DeviceId, os: &str) -> Self {
        self.local_exclusions.clear();
        if os == "macos" {
            let mut add = |scope: &str,
                           target: Option<DeviceKey>,
                           keyboard: &oink_foundation::input_transform::KeyboardMapping| {
                for mapping in &keyboard.table {
                    if let Some(reason) = oink_foundation::input_transform::mac_local_mapping_hint(*mapping) {
                        self.local_exclusions.push(InputLocalExclusion {
                            scope: scope.into(),
                            target,
                            mapping: *mapping,
                            reason: reason.into(),
                        });
                    }
                }
            };
            add("macos", None, &self.macos.keyboard);
            for item in &self.overrides {
                if item.target.0 == source
                    && let Some(keyboard) = &item.keyboard
                {
                    add("device", Some(item.target), keyboard);
                }
            }
        }
        self
    }
}
impl From<oink_foundation::input_transform::InputTransform> for InputTransform {
    fn from(value: oink_foundation::input_transform::InputTransform) -> Self {
        Self {
            local_exclusions: Vec::new(),
            macos: value.macos,
            windows: value.windows,
            overrides: value
                .overrides
                .into_iter()
                .map(|o| InputTargetOverride {
                    target: o.target.into(),
                    reverse_wheel: o.reverse_wheel,
                    keyboard: o.keyboard,
                })
                .collect(),
        }
    }
}
impl From<InputTransform> for oink_foundation::input_transform::InputTransform {
    fn from(value: InputTransform) -> Self {
        Self {
            macos: value.macos,
            windows: value.windows,
            overrides: value
                .overrides
                .into_iter()
                .map(|o| oink_foundation::input_transform::TargetOverride {
                    target: o.target.0,
                    reverse_wheel: o.reverse_wheel,
                    keyboard: o.keyboard,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScrollSettings {
    pub speed: f64,
}

/// 本机作为源时换算位移用的参考屏（对应 `fixed_reference_display`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PointerReference {
    /// 指针离开本机时所在的那块屏幕（默认）。
    LastScreen,
    /// 固定为**本机**的某块屏幕（[`DisplayInfo::key`]）。
    Fixed { display: String },
}

/// 对应 `oink_display::layout::SpeedMode`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerScaling {
    /// 按物理距离换算：同样的手部动作在任何屏幕上移动同样的物理距离（默认）。
    Physical,
    /// 按屏幕比例换算：同样的动作走过屏幕对角线的同样比例。
    Proportional,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointerSettings {
    pub reference: PointerReference,
    pub scaling: PointerScaling,
    /// 按住鼠标按键时是否允许指针移到其他设备（对应 `button_handoff`；默认 `false`：拖动窗口、选择文字时不会意外跳走）。
    pub drag_across_devices: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    /// 锁定当前焦点：指针不再离开当前焦点设备。
    LockFocus,
    /// 把指针召回本机主屏。
    ReturnPointerHome,
    /// 暂停 / 恢复共享。
    ToggleSharing,
    /// Pause every currently admitted reachable owner through one emergency event.
    PauseAll,
    /// 打开 Oink 窗口。
    OpenWindow,
    /// 锁定当前焦点机并发送原始相对位移，再按一次恢复普通指针。
    ToggleGameMode,
    /// Toggle forwarding mute on the current group microphone source.
    ToggleMicrophoneMute,
    /// Jump to the device identified by Hotkey.device.
    MovePointerTo,
    /// Load the group layout identified by Hotkey.profile. Local binding only.
    SwitchLayout,
    /// Hold one key to bypass a pointer lock at normal screen edges.
    LockEscape,
    /// Windows source: lock only the remote Windows pointer focus.
    LockRemoteWindows,
    /// Move the pointer to the online device after the focus device, in group order.
    MovePointerNext,
}

impl HotkeyAction {
    /// 全部动作（界面列表的顺序）。
    pub const ALL: &[HotkeyAction] = &[
        HotkeyAction::LockFocus,
        HotkeyAction::ReturnPointerHome,
        HotkeyAction::ToggleSharing,
        HotkeyAction::PauseAll,
        HotkeyAction::OpenWindow,
        HotkeyAction::ToggleGameMode,
        HotkeyAction::ToggleMicrophoneMute,
        HotkeyAction::MovePointerTo,
        HotkeyAction::SwitchLayout,
        HotkeyAction::LockEscape,
        HotkeyAction::LockRemoteWindows,
        HotkeyAction::MovePointerNext,
    ];

    /// 序列化时的名字（`"lock_focus"` 等），也是路由 `StatusEvent::Hotkey::action` 的写法。
    pub fn as_str(self) -> &'static str {
        match self {
            HotkeyAction::LockFocus => "lock_focus",
            HotkeyAction::ReturnPointerHome => "return_pointer_home",
            HotkeyAction::ToggleSharing => "toggle_sharing",
            HotkeyAction::PauseAll => "pause_all",
            HotkeyAction::OpenWindow => "open_window",
            HotkeyAction::ToggleGameMode => "toggle_game_mode",
            HotkeyAction::ToggleMicrophoneMute => "toggle_microphone_mute",
            HotkeyAction::MovePointerTo => "move_pointer_to",
            HotkeyAction::SwitchLayout => "switch_layout",
            HotkeyAction::LockEscape => "lock_escape",
            HotkeyAction::LockRemoteWindows => "lock_remote_windows",
            HotkeyAction::MovePointerNext => "move_pointer_next",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.as_str() == s)
    }
}

/// Where a dragged online device lands: directly above another device, or
/// after the previous last online device (`{"above": id}` / `{"after": id}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceOrderPlacement {
    Above(DeviceKey),
    After(DeviceKey),
}

/// 全局快捷键。`keys` 为按键名（修饰键 `Ctrl` `Alt` `Shift` `Meta`，其余为 `KeyboardEvent.code` 去掉前缀，
/// 如 `L`、`F12`、`Backquote`）；`Meta` 在 Mac 上是 Cmd，在 Windows 上是 Win 键。
///
/// Recognized on the physical keyboard owner regardless of focus; consumed locally.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hotkey {
    pub action: HotkeyAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub keys: Vec<String>,
    pub enabled: bool,
}

pub use oink_display::layout::EventFrequency;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeySupport {
    pub macos: Vec<oink_foundation::input::KeyCode>,
    pub windows: Vec<oink_foundation::input::KeyCode>,
}
impl Default for KeySupport {
    fn default() -> Self {
        Self {
            macos: oink_input::supported_key_codes("macos"),
            windows: oink_input::supported_key_codes("windows"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputSettings {
    /// Read-only recovery chord from the router. Never persisted or applied on edits.
    #[serde(default = "keyboard_release_keys")]
    pub keyboard_release_keys: Vec<String>,
    /// Observed native Caps Lock input-source preference; never writable by clients.
    // Replies and subscription events are deserialized by the desktop bridge too.
    // The settings owner ignores this field on edits; skipping it here loses native observations.
    #[serde(default)]
    pub mac_caps_switches_input_source: Option<bool>,
    /// Read-only native support, projected from the actual platform tables.
    #[serde(default, skip_deserializing)]
    pub key_support: KeySupport,
    /// Local source motion rate.
    #[serde(default)]
    pub event_frequency: EventFrequency,
    pub accept_contacts: bool,
    /// Read-only stored parent preference; unlike accept_contacts this is not
    /// masked by a transient desktop/injector outage. Edit via accept_contacts.
    #[serde(default)]
    pub touchpad_injection_enabled: bool,
    /// Owner's native non-scroll gesture preference; retained while the parent is off.
    #[serde(default = "default_true")]
    pub native_multifinger: bool,
    /// Owner's Windows scroll feel; retained while native touchpad input is off.
    #[serde(default = "default_true")]
    pub mac_scroll_feel: bool,
    /// Windows source-local preference. Never replicated to peers.
    #[serde(default)]
    pub forward_injected_input: bool,
    /// Windows source-local preference, default off for settings without this key.
    #[serde(default)]
    pub take_foreground_on_leave: bool,
    /// Windows device-local Quicker compatibility mode, default off. Never replicated.
    #[serde(default)]
    pub quicker_compat: bool,
    /// Physical source preference, persisted only by this device.
    #[serde(default = "default_true")]
    pub forward_wheel_by_lines: bool,
    /// Read-only live native injector availability; absent means unavailable.
    #[serde(default)]
    pub contacts_injection_available: bool,
    pub device_gain: f64,
    pub scroll: ScrollSettings,
    pub pointer: PointerSettings,
    pub hotkeys: Vec<Hotkey>,
    /// 触摸板手势转发给正在操作的那台（`RoutingSettings::forward_gestures`）：目标是 Mac 时重放，
    /// 是 Windows 时优先原生触点（由组设置控制），否则映射为快捷键。关闭时控制其他设备期间的手势被忽略。
    pub gestures_enabled: bool,
    #[serde(default = "default_return_pointer_on_display_sleep")]
    pub return_pointer_on_display_sleep: bool,
    /// Respond to group user activity by waking displays.
    #[serde(default = "default_return_pointer_on_display_sleep")]
    pub wake_displays_on_input: bool,
    /// Group setting stored and shared with the layout.
    pub gap_travel: bool,
}

pub(crate) fn keyboard_release_keys() -> Vec<String> {
    oink_routing::KEYBOARD_RELEASE_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect()
}

fn default_return_pointer_on_display_sleep() -> bool {
    true
}

fn default_true() -> bool {
    true
}

// ─────────────────────── 状态与诊断（core） ───────────────────────

/// Per-client live measurements. State changes still reach every subscriber.
/// The UI enables each field only while a visible view displays it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveViews {
    pub stats: bool,
    #[serde(default)]
    pub card_signals: bool,
    pub group_quality: bool,
    pub audio_quality: bool,
    pub diagnostics: bool,
}

impl LiveViews {
    pub const ALL: Self = Self {
        stats: true,
        card_signals: true,
        group_quality: true,
        audio_quality: true,
        diagnostics: true,
    };
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatencyWindowStats {
    pub p50_ms: Option<f64>,
    pub p90_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioWindowStats {
    pub buffer_avg_ms: Option<f64>,
    pub bitrate_kbps: f64,
    pub interruptions: u64,
    pub output_interruptions: u64,
    pub discontinuities: u64,
    pub concealed_ms: f64,
    pub late_packets: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputWindowStats {
    pub interruptions: u64,
    pub discontinuities: u64,
    pub missing_ms: f64,
    #[serde(default)]
    pub callbacks: u64,
    #[serde(default)]
    pub callback_over_budget: u64,
    #[serde(default)]
    pub native_timing_callbacks: u64,
    #[serde(default)]
    pub native_gap_frames: u64,
    #[serde(default)]
    pub callback_max_work_us: u64,
    #[serde(default)]
    pub callback_min_margin_us: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeerStatus {
    pub device: DeviceKey,
    pub name: String,
    pub os: Os,
    pub state: PeerState,
    pub reachable: bool,
    /// Facts have no expiry interval; retained for the UI projection and always true.
    pub facts_fresh: bool,
    /// The target's advertisement on its current input stream, not an OS guess.
    pub touchpad_contacts: Option<u8>,
    pub contacts_supported: bool,
    pub contacts_path: PeerContactsPath,
    pub sharing: SharingState,
    pub link: Option<LinkInfo>,
    /// 最近 60 次往返延迟采样（毫秒，每秒一次），画走势图用。
    pub rtt_history_ms: Vec<f64>,
}

/// Selected target path assuming gestures are forwarded; source capture, focus,
/// pause and the local gesture-forwarding switch still gate actual delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerContactsPath {
    Contacts,
    ShortcutsDisabledBySetting,
    ShortcutsTargetUnsupported,
}

impl PeerContactsPath {
    pub fn derive(enabled: bool, capacity: Option<u8>) -> Self {
        if !enabled {
            Self::ShortcutsDisabledBySetting
        } else if capacity == Some(5) {
            Self::Contacts
        } else {
            Self::ShortcutsTargetUnsupported
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatusView {
    #[serde(default)]
    pub network: oink_network::UdpSendStatus,
    /// Issues from this local startup read; contains no setting values.
    #[serde(default)]
    pub settings_issues: Vec<crate::config::SettingsIssue>,
    /// Actual backend job dependency; older peers may omit this field.
    #[serde(default)]
    pub backend_lifetime: String,
    pub backend_uiaccess: Option<bool>,
    pub contact_injection: oink_input::ContactInjectionStatus,
    pub accept_contacts: bool,
    pub service: ServiceState,
    pub version: String,
    pub uptime_s: u64,
    pub focus: Option<Focus>,
    /// 组内其他设备。
    pub peers: Vec<PeerStatus>,
    pub alerts: Vec<Alert>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

/// 一行日志。日志不含按键与剪贴板内容。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    /// 单调递增，`logs(after)` 用它增量拉取。
    pub seq: u64,
    pub at_ms: i64,
    pub level: LogLevel,
    /// `tracing` 的 target，如 `oink_network::discovery`。
    pub target: String,
    pub message: String,
}

/// Audio-owner samples; no settings, lifecycle, permission or error fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioStatistics {
    pub capture_levels: Option<oink_audio::CaptureLevels>,
    pub capture_diagnostics: Option<serde_json::Value>,
    pub playback_latency_ms: Option<f64>,
    pub sent: u64,
    pub send_dropped: u64,
    pub sources: Vec<(oink_foundation::DeviceId, oink_audio::dsp::Stats)>,
    pub network_rtt_ms: Option<f64>,
    pub estimated_latency_ms: Option<f64>,
    pub device_states: Vec<DeviceAudioStatistics>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceAudioStatistics {
    pub device: oink_foundation::DeviceId,
    pub age_ms: u64,
    pub sent: u64,
    pub send_dropped: u64,
    pub outputs: Vec<oink_audio::OutputLatency>,
    pub receivers: Vec<oink_audio::ReceiverReport>,
}

// ─────────────────────── 权限与引导（core） ───────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    /// macOS「辅助功能」：注入、屏蔽键鼠。
    Accessibility,
    /// macOS「输入监控」：截获键盘。
    InputMonitoring,
    /// macOS 15+ Local Network privacy: discovery and connections.
    LocalNetwork,
    /// Optional macOS system-audio capture permission.
    AudioCapture,
    /// Optional microphone capture, requested only by an explicit Grant action.
    Microphone,
    /// Windows 防火墙入站规则（按应用放行 QUIC/发现 UDP 与 Low TCP，包含系统分配的端口）。
    Firewall,
    /// Windows 系统服务：锁屏、管理员授权弹窗也能被远端键鼠操作（可选）。
    SystemService,
}

impl PermissionKind {
    /// macOS「系统设置」中对应面板的 URL（`open` 命令打开）。
    pub fn macos_settings_url(self) -> Option<&'static str> {
        match self {
            Self::Accessibility => {
                Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            }
            Self::InputMonitoring => {
                Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
            }
            // Local Network has no working reveal anchor on macOS 26. Apple's
            // guide opens this parent pane and instructs the user to select Local
            // Network; the Permissions row shows that navigation explicitly.
            Self::LocalNetwork => Some("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension"),
            Self::Microphone => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"),
            Self::AudioCapture => Some("x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture"),
            Self::Firewall | Self::SystemService => None,
        }
    }

    /// Windows 设置中对应页面的 URI（`start` 打开）。
    pub fn windows_settings_uri(self) -> Option<&'static str> {
        match self {
            Self::Microphone => Some("ms-settings:privacy-microphone"),
            Self::Firewall => Some("windowsdefender://network"),
            Self::SystemService => Some("ms-settings:appsfeatures"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionItem {
    pub kind: PermissionKind,
    pub state: PermissionState,
    /// 必需（缺少时共享不可用）还是可选。
    pub required: bool,
}

// ───────────────────────────── 事件 ─────────────────────────────

/// Game mode of the currently focused device. Commands to a remote holder are asynchronous.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameModeStatus {
    pub holder: DeviceKey,
    pub epoch: u64,
    pub mode: oink_routing::GameMode,
    pub detected: bool,
    pub active: bool,
    /// Current focus device: true = cause readable, false = visibility-only fallback,
    /// None = not yet sampled. Informational: false does not disable automatic capture.
    pub cursor_hiding_cause_available: Option<bool>,
}
impl From<oink_routing::GameModeStatus> for GameModeStatus {
    fn from(s: oink_routing::GameModeStatus) -> Self {
        Self {
            holder: s.holder.into(),
            epoch: s.epoch,
            mode: s.mode,
            detected: s.detected,
            active: s.active,
            cursor_hiding_cause_available: s.cursor_hiding_cause_available,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // 只用于传递与序列化，装箱没有收益
pub enum ApiEvent {
    MouseShortcutRecorded {
        token: String,
        keys: Vec<String>,
    },

    NearbyChanged {
        revision: crate::device_cards::DecimalU64,
        upserts: Vec<pairing::NearbyRow>,
        removed: Vec<DeviceKey>,
    },
    NearbySnapshot(pairing::NearbySnapshot),
    NearbyRefreshFinished {
        operation_id: String,
        result: pairing::TypedResult,
    },
    AddressQueryFinished {
        operation_id: String,
        generation: crate::device_cards::DecimalU64,
        result: pairing::AddressQueryResult,
    },
    PairingChanged {
        revision: crate::device_cards::DecimalU64,
        view: pairing::PairView,
    },
    PairingRequestsChanged {
        revision: crate::device_cards::DecimalU64,
        requests: Vec<pairing::PendingRequest>,
    },
    PairingFailed {
        event_id: crate::device_cards::DecimalU64,
        pair_id: pairing::PairId,
        peer: pairing::PairEndpoint,
        problem: pairing::PairProblem,
    },
    PairingCompleted {
        event_id: crate::device_cards::DecimalU64,
        pair_id: pairing::PairId,
        peer: pairing::PeerView,
        merge_id: String,
        target_group: pairing::GroupRef,
        imported_devices: Vec<DeviceKey>,
        undo: pairing::UndoHandle,
        reconciled: bool,
    },
    MembershipEdited {
        operation_id: String,
        result: pairing::TypedResult,
    },

    DeviceCards(crate::device_cards::DeviceCardsView),
    DeviceCardSignals(crate::device_cards::DeviceCardSignals),
    DeviceControlCompleted(crate::device_cards::DeviceControlCompleted),

    UiPreferences(UiPreferences),

    /// Source-owned measurements, published at most once per second / three seconds.
    AudioStats(AudioStatistics),

    LaunchAtLogin(LaunchAtLoginStatus),
    Audio(oink_audio::Status),
    GameMode(GameModeStatus),
    /// Ephemeral feedback on the device where the hotkey was pressed.
    NoSharedMicrophone,
    /// core
    Overview(Overview),
    Pause(PauseStatus),
    /// core：焦点移动（比 `Overview` 频繁）。
    Focus(Option<Focus>),
    /// net：成员、状态、连接方式变化。
    Group(GroupView),
    InputTransformEdited {
        device: DeviceKey,
        error: Option<String>,
    },
    Layout(Layout),
    /// core
    InputSettings(InputSettings),
    /// core
    Permissions(Vec<PermissionItem>),
    /// core：每秒一次的连接质量。
    Stats(Vec<PeerStatus>),
    /// core
    Log(LogLine),
    /// Emergency pause has taken effect. A local trigger brings the main window
    /// forward; remote triggers show a status-item notice. Later state is in
    /// `Overview` through `AlertKind::EmergencyStop`.
    EmergencyStop(EmergencyStop),
    /// The local open-window shortcut requests that the UI bring its main window forward.
    ShowWindow,
    /// Local status-item click; coordinates never travel to peers.
    TogglePanel(crate::backend::PanelAnchor),
    /// Windows backend asks the tray/UI process to explicitly reopen both processes.
    ReopenOink,

    /// Local input measurements, from the same ordinary statistics clock.
    InputStats(oink_input::timing::Sample),
}

/// 紧急暂停事件。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmergencyStop {
    /// 触发的设备。
    pub device: DeviceKey,
    pub device_name: String,
    /// 本机触发。
    pub local: bool,
    pub at_ms: i64,
}

/// 事件回调。可能在任意线程调用；实现方不得在持有内部锁时调用它。
pub type EventSink = Arc<dyn Fn(&ApiEvent) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SubscriptionId(pub u64);

// ───────────────────────────── trait ─────────────────────────────

/// 界面调用服务进程的接口。实现必须线程安全；命令可能阻塞（例如 `connect_by_ip` 等待网络），
/// 界面在后台线程调用。
pub trait AgentApi: Send + Sync {
    fn device_cards(&self) -> ApiResult<crate::device_cards::DeviceCardsView>;
    fn invoke_device_card_action(
        &self,
        request_id: String,
        token: String,
    ) -> ApiResult<crate::device_cards::DeviceControlReply>;
    fn set_forwarding_controls(
        &self,
        request_id: String,
        version_token: String,
        volume_percent: u16,
        muted: bool,
    ) -> ApiResult<crate::device_cards::DeviceControlReply>;
    /// Opt-in for live dragging. Missing/false keeps the released synchronous
    /// durability contract; implementations without this extension remain safe.
    fn set_forwarding_controls_with_persistence(
        &self,
        request_id: String,
        version_token: String,
        volume_percent: u16,
        muted: bool,
        _defer_persistence: bool,
    ) -> ApiResult<crate::device_cards::DeviceControlReply> {
        self.set_forwarding_controls(request_id, version_token, volume_percent, muted)
    }
    fn set_exit_volume(
        &self,
        request_id: String,
        version_token: String,
        volume_percent: u8,
        muted: bool,
    ) -> ApiResult<crate::device_cards::DeviceControlReply>;
    fn set_local_paused(&self, request_id: String, paused: bool) -> ApiResult<crate::device_cards::DeviceControlReply>;
    fn set_device_paused(
        &self,
        request_id: String,
        token: String,
        paused: bool,
    ) -> ApiResult<crate::device_cards::DeviceControlReply>;
    fn pause_all(&self, request_id: String) -> ApiResult<crate::device_cards::PauseAllAccepted>;
    fn member_addresses(&self, device: DeviceKey) -> ApiResult<Vec<String>>;
    fn set_member_address(&self, device: DeviceKey, address: String) -> ApiResult<()>;
    /// Move one member in the group-wide device list order.
    fn move_device_order(&self, device: DeviceKey, placement: DeviceOrderPlacement) -> ApiResult<()>;
    fn nearby(&self) -> ApiResult<pairing::NearbySnapshot>;
    fn refresh_nearby(&self, operation_id: String) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn query_pairing_address(
        &self,
        operation_id: String,
        generation: crate::device_cards::DecimalU64,
        ip: String,
        port: Option<u16>,
    ) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn release_pairing_query(&self, query_id: String, generation: crate::device_cards::DecimalU64) -> ApiResult<()>;
    fn start_pairing(
        &self,
        operation_id: String,
        target: pairing::PairTarget,
    ) -> ApiResult<pairing::PairReply<pairing::Started>>;
    fn pairings(&self) -> ApiResult<pairing::PairingSnapshot>;
    /// Ephemeral local admission policy while the welcome flow connects a peer.
    fn set_onboarding_connect(&self, active: bool) -> ApiResult<()>;
    fn accept_pairing(
        &self,
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    ) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn decline_pairing(
        &self,
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    ) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn cancel_pairing(
        &self,
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    ) -> ApiResult<pairing::PairReply<pairing::CancelResult>>;
    fn pairing_code(&self, pair_id: String) -> ApiResult<pairing::CodeView>;
    fn submit_pairing_code(
        &self,
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
        attempt: u8,
        code: String,
    ) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn undo_pairing(
        &self,
        operation_id: String,
        handle: pairing::UndoHandle,
    ) -> ApiResult<pairing::PairReply<pairing::Accepted>>;
    fn subscribe_pairing_events(
        &self,
        after_event_id: crate::device_cards::DecimalU64,
    ) -> ApiResult<Vec<pairing::PairingEvent>>;
    fn ack_pairing_event(&self, event_id: crate::device_cards::DecimalU64) -> ApiResult<()>;

    fn notify(&self, notification: Notification) -> ApiResult<Option<NotificationReceipt>>;
    fn ui_preferences(&self) -> ApiResult<UiPreferences>;
    fn set_ui_preferences(&self, settings: PreferencePatch<UiPreferences>) -> ApiResult<UiPreferences>;
    fn reset_initial_layout(&self) -> ApiResult<Layout>;

    // 界面框架（core）
    fn overview(&self) -> ApiResult<Overview>;
    fn pause_status(&self) -> ApiResult<PauseStatus> {
        self.overview().map(|o| o.pause)
    }

    fn set_focus_locked(&self, locked: bool) -> ApiResult<()>;
    /// Admit a handoff to this target followed by a group focus lock.
    fn lock_focus_to(&self, device: DeviceKey) -> ApiResult<()>;
    /// Explicitly recall the pointer, ending any group focus lock first.
    fn return_pointer_home(&self) -> ApiResult<()>;
    fn game_mode(&self) -> ApiResult<GameModeStatus>;
    fn set_screen_disabled(&self, _device: DeviceKey, _disabled: bool) -> ApiResult<()>;
    fn set_input_transform(&self, _device: DeviceKey, _settings: InputTransform) -> ApiResult<()>;
    fn set_keyboard_disabled(&self, _device: DeviceKey, _disabled: bool) -> ApiResult<()>;
    /// Queue a mode request for the current focus device. Success does not mean
    /// the input owner has applied it; observe `game_mode` or `ApiEvent::GameMode`.
    fn set_game_mode(&self, _mode: oink_routing::GameMode) -> ApiResult<()>;
    /// Queue On/Off based on the latest observed active state, with the same
    /// asynchronous completion semantics as `set_game_mode`.
    fn toggle_game_mode(&self) -> ApiResult<()> {
        let on = self.game_mode()?.active;
        self.set_game_mode(if on {
            oink_routing::GameMode::Off
        } else {
            oink_routing::GameMode::On
        })
    }

    // 设备与配对（net）
    fn group(&self) -> ApiResult<GroupView>;

    /// 从本组移除一台设备（被移除的设备无法再连回来）。
    fn remove_member(&self, device: DeviceKey) -> ApiResult<()>;
    /// Explicitly leave the group and become independent.
    fn leave_group(&self) -> ApiResult<()>;

    fn network_info(&self) -> ApiResult<NetworkInfo>;

    // Shared layout geometry.
    fn layout(&self) -> ApiResult<Layout>;
    /// 保存完整布局（精确采用位置与尺寸，可用于撤销/恢复测量结果），同步给组内所有设备。
    fn save_layout(&self, placements: Vec<Placement>) -> ApiResult<Layout>;

    fn set_screen_hidden(&self, screen: ScreenKey, hidden: bool) -> ApiResult<()>;

    // Layout editing delegates to the corresponding layout geometry operations.

    // 输入设置（core）

    /// Local, ephemeral recorder lease; never persisted or synchronized.
    fn record_mouse_shortcut(&self, token: String, active: bool) -> ApiResult<()>;
    fn input_settings(&self) -> ApiResult<InputSettings>;
    fn set_input_settings(&self, settings: PreferencePatch<InputSettings>) -> ApiResult<()>;

    // 剪贴板设置（net / core）
    /// Group audio outputs, active route, per-source loss and delay budget.
    fn audio_status(&self) -> ApiResult<oink_audio::Status>;
    /// Explicit list-open refresh; ordinary status sampling stays cache-only.
    fn refresh_audio_devices(&self) -> ApiResult<()>;
    /// Local explicit UI confirmation only; never called by installation or startup.
    fn restart_system(&self) -> ApiResult<()> {
        Err(ApiError::Unsupported {
            message: "System restart unavailable".into(),
        })
    }
    fn set_microphone_input(&self, _input: Option<String>) -> ApiResult<()> {
        Err(ApiError::Unsupported {
            message: "microphone input selection unavailable".into(),
        })
    }
    fn microphone_plugin_status(&self) -> ApiResult<crate::microphone_plugin::MicrophonePluginStatus> {
        Ok(crate::microphone_plugin::MicrophonePluginStatus::default())
    }
    fn microphone_plugin_action(
        &self,
        _action: crate::microphone_plugin::Action,
    ) -> ApiResult<crate::microphone_plugin::MicrophonePluginStatus> {
        Err(ApiError::Unsupported {
            message: "virtual microphone installation unavailable".into(),
        })
    }
    /// Enabling with an exit selected starts capture on every source in the group.
    fn set_audio_settings(&self, _settings: PreferencePatch<oink_audio::Settings>) -> ApiResult<()>;

    // 状态与诊断（core）

    fn status(&self) -> ApiResult<StatusView>;
    /// 序号大于 `after` 的日志，最多 `limit` 条（取最新的）。
    fn logs(&self, after: Option<u64>, limit: u32) -> ApiResult<Vec<LogLine>>;

    // 权限与引导（core）
    fn permissions(&self) -> ApiResult<Vec<PermissionItem>>;
    /// 触发系统的权限询问（例如 macOS 辅助功能的弹窗、本地网络的首次发现）。
    fn request_permission(&self, kind: PermissionKind) -> ApiResult<()>;
    /// 打开系统设置中对应的面板（[`PermissionKind::macos_settings_url`]）。
    fn open_permission_settings(&self, kind: PermissionKind) -> ApiResult<()>;

    // OS-owned login registration.
    /// 系统里登录项的当前状态。只读、每次都问系统（用户可能在系统设置里关掉了它），不保存在 Oink 的设置里。
    fn launch_at_login_status(&self) -> ApiResult<LaunchAtLoginStatus>;
    /// Apply a Settings edit or forward onboarding confirmation, returning OS state.
    /// Confirming also durably records that the default has been accepted or edited.
    fn set_launch_at_login(&self, _enabled: bool) -> ApiResult<LaunchAtLoginStatus>;
    /// 打开系统里管理登录项的设置页。
    fn open_launch_at_login_settings(&self) -> ApiResult<()>;
    /// 让界面把主窗口显示到前台（发出 [`ApiEvent::ShowWindow`]）。Windows 上界面已在托盘里运行时，
    /// 用户再次打开 Oink 的那个进程用它通知已有的界面，然后自己退出。
    fn show_window(&self) -> ApiResult<()>;

    // Process lifecycle and local group recovery.
    /// 「重新打开 Oink」：退出全部进程（后台、界面；Windows 上含托盘加界面进程），然后重新启动后台和界面。
    /// 界面、托盘（菜单栏）、命令行都调它。Mac：后台启动一个带「用户要求重新打开」记号的新的自己，再按正常
    /// 顺序退出。Windows：由托盘加界面进程完成；它不在时返回明确的错误（命令行另有自己的「重新打开」子命令）。
    /// 返回时旧进程还没有退出。
    fn reopen_oink(&self) -> ApiResult<()>;
    /// 「重置回初始状态」：只在组状态读不出来（[`AlertKind::GroupStateUnreadable`]）时可用。旧文件改名保留，
    /// 写入一个新的单机组（新的组编号和组密钥、默认设置），然后启动共享。要重新配对。
    fn reset_group_state(&self) -> ApiResult<()>;
    // 事件
    fn subscribe(&self, sink: EventSink) -> SubscriptionId;
    fn unsubscribe(&self, id: SubscriptionId);
}

// ─────────────────────── 请求 / 应答（线上格式） ───────────────────────

/// 一次 API 调用，与 [`AgentApi`] 的方法一一对应。JSON：`{"method": "connect_device", "params": {"device": "..."}}`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
pub enum Request {
    DeviceCards,
    #[serde(rename_all = "camelCase")]
    InvokeDeviceCardAction {
        request_id: String,
        token: String,
    },
    #[serde(rename_all = "camelCase")]
    SetForwardingControls {
        request_id: String,
        version_token: String,
        volume_percent: u16,
        muted: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        defer_persistence: bool,
    },
    #[serde(rename_all = "camelCase")]
    SetExitVolume {
        request_id: String,
        version_token: String,
        volume_percent: u8,
        muted: bool,
    },
    #[serde(rename_all = "camelCase")]
    SetLocalPaused {
        request_id: String,
        paused: bool,
    },
    #[serde(rename_all = "camelCase")]
    SetDevicePaused {
        request_id: String,
        token: String,
        paused: bool,
    },
    #[serde(rename_all = "camelCase")]
    PauseAll {
        request_id: String,
    },
    MemberAddresses {
        device: DeviceKey,
    },
    SetMemberAddress {
        device: DeviceKey,
        address: String,
    },
    MoveDeviceOrder {
        device: DeviceKey,
        placement: DeviceOrderPlacement,
    },
    Nearby,
    RefreshNearby {
        operation_id: String,
    },
    QueryPairingAddress {
        operation_id: String,
        generation: crate::device_cards::DecimalU64,
        ip: String,
        port: Option<u16>,
    },
    ReleasePairingQuery {
        query_id: String,
        generation: crate::device_cards::DecimalU64,
    },
    StartPairing {
        operation_id: String,
        target: pairing::PairTarget,
    },
    Pairings,
    SetOnboardingConnect {
        active: bool,
    },
    AcceptPairing {
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    },
    DeclinePairing {
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    },
    CancelPairing {
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
    },
    PairingCode {
        pair_id: String,
    },
    SubmitPairingCode {
        pair_id: String,
        expected_revision: crate::device_cards::DecimalU64,
        attempt: u8,
        code: String,
    },
    UndoPairing {
        operation_id: String,
        handle: pairing::UndoHandle,
    },
    SubscribePairingEvents {
        after_event_id: crate::device_cards::DecimalU64,
    },
    AckPairingEvent {
        event_id: crate::device_cards::DecimalU64,
    },

    Notify {
        notification: Notification,
    },
    UiPreferences,
    SetUiPreferences {
        settings: PreferencePatch<UiPreferences>,
    },

    AudioStatus,
    RefreshAudioDevices,
    RestartSystem,
    MicrophonePluginStatus,
    SetMicrophoneInput {
        input: Option<String>,
    },
    MicrophonePluginAction {
        action: crate::microphone_plugin::Action,
    },
    SetAudioSettings {
        settings: PreferencePatch<oink_audio::Settings>,
    },
    Overview,
    PauseStatus,
    LockFocusTo {
        device: DeviceKey,
    },
    SetFocusLocked {
        locked: bool,
    },
    ReturnPointerHome,
    GameMode,
    SetScreenDisabled {
        device: DeviceKey,
        disabled: bool,
    },
    SetInputTransform {
        device: DeviceKey,
        settings: InputTransform,
    },
    SetKeyboardDisabled {
        device: DeviceKey,
        disabled: bool,
    },
    SetGameMode {
        mode: oink_routing::GameMode,
    },
    ToggleGameMode,
    Group,
    RemoveMember {
        device: DeviceKey,
    },
    LeaveGroup,
    NetworkInfo,
    Layout,
    ResetInitialLayout,
    SaveLayout {
        placements: Vec<Placement>,
    },

    SetScreenHidden {
        screen: ScreenKey,
        hidden: bool,
    },

    RecordMouseShortcut {
        token: String,
        active: bool,
    },
    InputSettings,
    SetInputSettings {
        settings: PreferencePatch<InputSettings>,
    },
    Status,
    Logs {
        after: Option<u64>,
        limit: u32,
    },

    Permissions,
    RequestPermission {
        kind: PermissionKind,
    },
    OpenPermissionSettings {
        kind: PermissionKind,
    },

    LaunchAtLoginStatus,
    SetLaunchAtLogin {
        enabled: bool,
    },
    OpenLaunchAtLoginSettings,
    ShowWindow,

    // 链路重做（追加在末尾）
    ReopenOink,
    ResetGroupState,
}

/// 调用结果。序列化时只输出内容本身（无标签），`Unit` 为 `null`。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)]
pub enum Reply {
    DeviceCards(crate::device_cards::DeviceCardsView),
    InvokeDeviceCardAction(crate::device_cards::DeviceControlReply),
    PauseAll(crate::device_cards::PauseAllAccepted),
    MemberAddresses(Vec<String>),
    Nearby(pairing::NearbySnapshot),
    RefreshNearby(pairing::PairReply<pairing::Accepted>),
    StartPairing(pairing::PairReply<pairing::Started>),
    Pairings(pairing::PairingSnapshot),
    CancelPairing(pairing::PairReply<pairing::CancelResult>),
    PairingCode(pairing::CodeView),
    SubscribePairingEvents(Vec<pairing::PairingEvent>),

    Notification(Option<NotificationReceipt>),
    UiPreferences(UiPreferences),

    Audio(oink_audio::Status),
    MicrophonePlugin(crate::microphone_plugin::MicrophonePluginStatus),
    GameMode(GameModeStatus),
    Unit,
    Overview(Overview),
    Pause(PauseStatus),
    Group(GroupView),
    NetworkInfo(NetworkInfo),
    Layout(Layout),
    InputSettings(InputSettings),
    Status(StatusView),
    Logs(Vec<LogLine>),

    LaunchAtLogin(LaunchAtLoginStatus),
    Permissions(Vec<PermissionItem>),

    LaunchAtLoginStatus(LaunchAtLoginStatus),
}

/// 执行一次请求。
pub fn dispatch<A: AgentApi + ?Sized>(api: &A, req: Request) -> ApiResult<Reply> {
    use Request as R;
    let unit = |r: ApiResult<()>| r.map(|()| Reply::Unit);
    match req {
        R::DeviceCards => api.device_cards().map(Reply::DeviceCards),
        R::InvokeDeviceCardAction { request_id, token } => api
            .invoke_device_card_action(request_id, token)
            .map(Reply::InvokeDeviceCardAction),
        R::SetForwardingControls {
            request_id,
            version_token,
            volume_percent,
            muted,
            defer_persistence,
        } => api
            .set_forwarding_controls_with_persistence(
                request_id,
                version_token,
                volume_percent,
                muted,
                defer_persistence,
            )
            .map(Reply::InvokeDeviceCardAction),
        R::SetExitVolume {
            request_id,
            version_token,
            volume_percent,
            muted,
        } => api
            .set_exit_volume(request_id, version_token, volume_percent, muted)
            .map(Reply::InvokeDeviceCardAction),
        R::SetLocalPaused { request_id, paused } => api
            .set_local_paused(request_id, paused)
            .map(Reply::InvokeDeviceCardAction),
        R::SetDevicePaused {
            request_id,
            token,
            paused,
        } => api
            .set_device_paused(request_id, token, paused)
            .map(Reply::InvokeDeviceCardAction),
        R::PauseAll { request_id } => api.pause_all(request_id).map(Reply::PauseAll),
        R::MemberAddresses { device } => api.member_addresses(device).map(Reply::MemberAddresses),
        R::SetMemberAddress { device, address } => unit(api.set_member_address(device, address)),
        R::MoveDeviceOrder { device, placement } => unit(api.move_device_order(device, placement)),
        R::Nearby => api.nearby().map(Reply::Nearby),
        R::RefreshNearby { operation_id } => api.refresh_nearby(operation_id).map(Reply::RefreshNearby),
        R::QueryPairingAddress {
            operation_id,
            generation,
            ip,
            port,
        } => api
            .query_pairing_address(operation_id, generation, ip, port)
            .map(Reply::RefreshNearby),
        R::ReleasePairingQuery { query_id, generation } => unit(api.release_pairing_query(query_id, generation)),
        R::StartPairing { operation_id, target } => api.start_pairing(operation_id, target).map(Reply::StartPairing),
        R::Pairings => api.pairings().map(Reply::Pairings),
        R::SetOnboardingConnect { active } => unit(api.set_onboarding_connect(active)),
        R::AcceptPairing {
            pair_id,
            expected_revision,
        } => api.accept_pairing(pair_id, expected_revision).map(Reply::RefreshNearby),
        R::DeclinePairing {
            pair_id,
            expected_revision,
        } => api
            .decline_pairing(pair_id, expected_revision)
            .map(Reply::RefreshNearby),
        R::CancelPairing {
            pair_id,
            expected_revision,
        } => api.cancel_pairing(pair_id, expected_revision).map(Reply::CancelPairing),
        R::PairingCode { pair_id } => api.pairing_code(pair_id).map(Reply::PairingCode),
        R::SubmitPairingCode {
            pair_id,
            expected_revision,
            attempt,
            code,
        } => api
            .submit_pairing_code(pair_id, expected_revision, attempt, code)
            .map(Reply::RefreshNearby),
        R::UndoPairing { operation_id, handle } => api.undo_pairing(operation_id, handle).map(Reply::RefreshNearby),
        R::SubscribePairingEvents { after_event_id } => api
            .subscribe_pairing_events(after_event_id)
            .map(Reply::SubscribePairingEvents),
        R::AckPairingEvent { event_id } => unit(api.ack_pairing_event(event_id)),

        R::Notify { notification } => api.notify(notification).map(Reply::Notification),
        R::UiPreferences => api.ui_preferences().map(Reply::UiPreferences),
        R::SetUiPreferences { settings } => api.set_ui_preferences(settings).map(Reply::UiPreferences),
        R::AudioStatus => api.audio_status().map(Reply::Audio),
        R::RefreshAudioDevices => unit(api.refresh_audio_devices()),
        R::RestartSystem => unit(api.restart_system()),
        R::SetMicrophoneInput { input } => unit(api.set_microphone_input(input)),
        R::MicrophonePluginStatus => api.microphone_plugin_status().map(Reply::MicrophonePlugin),
        R::MicrophonePluginAction { action } => api.microphone_plugin_action(action).map(Reply::MicrophonePlugin),
        R::SetAudioSettings { settings } => unit(api.set_audio_settings(settings)),
        R::Overview => api.overview().map(Reply::Overview),
        R::PauseStatus => api.pause_status().map(Reply::Pause),
        R::SetFocusLocked { locked } => unit(api.set_focus_locked(locked)),
        R::LockFocusTo { device } => unit(api.lock_focus_to(device)),
        R::ReturnPointerHome => unit(api.return_pointer_home()),
        R::GameMode => api.game_mode().map(Reply::GameMode),
        R::SetScreenDisabled { device, disabled } => unit(api.set_screen_disabled(device, disabled)),
        R::SetInputTransform { device, settings } => unit(api.set_input_transform(device, settings)),
        R::SetKeyboardDisabled { device, disabled } => unit(api.set_keyboard_disabled(device, disabled)),
        R::SetGameMode { mode } => unit(api.set_game_mode(mode)),
        R::ToggleGameMode => unit(api.toggle_game_mode()),
        R::Group => api.group().map(Reply::Group),
        R::RemoveMember { device } => unit(api.remove_member(device)),
        R::LeaveGroup => unit(api.leave_group()),
        R::NetworkInfo => api.network_info().map(Reply::NetworkInfo),
        R::ResetInitialLayout => api.reset_initial_layout().map(Reply::Layout),
        R::Layout => api.layout().map(Reply::Layout),
        R::SaveLayout { placements } => api.save_layout(placements).map(Reply::Layout),

        R::SetScreenHidden { screen, hidden } => unit(api.set_screen_hidden(screen, hidden)),

        R::RecordMouseShortcut { token, active } => unit(api.record_mouse_shortcut(token, active)),
        R::InputSettings => api.input_settings().map(Reply::InputSettings),
        R::SetInputSettings { settings } => unit(api.set_input_settings(settings)),

        R::Status => api.status().map(Reply::Status),
        R::Logs { after, limit } => api.logs(after, limit).map(Reply::Logs),

        R::Permissions => api.permissions().map(Reply::Permissions),
        R::RequestPermission { kind } => unit(api.request_permission(kind)),
        R::OpenPermissionSettings { kind } => unit(api.open_permission_settings(kind)),

        R::LaunchAtLoginStatus => api.launch_at_login_status().map(Reply::LaunchAtLoginStatus),
        R::SetLaunchAtLogin { enabled } => api.set_launch_at_login(enabled).map(Reply::LaunchAtLoginStatus),
        R::OpenLaunchAtLoginSettings => unit(api.open_launch_at_login_settings()),
        R::ShowWindow => unit(api.show_window()),
        R::ReopenOink => unit(api.reopen_oink()),
        R::ResetGroupState => unit(api.reset_group_state()),
    }
}

/// 解析手动输入的地址：`IP` 或 `IP:端口`（IPv6 带端口时写成 `[addr]:port`）。端口缺省为 `default_port`。
pub fn parse_address(input: &str, default_port: u16) -> ApiResult<std::net::SocketAddr> {
    use std::net::{IpAddr, SocketAddr};
    let s = input.trim();
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return Ok(sa);
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, default_port));
    }
    Err(ApiError::InvalidAddress)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backend_startup_detail_survives_both_ipc_hops() {
        let error = ApiError::Unavailable {
            message: "backend_exited:3221225477".into(),
        };
        let first = serde_json::to_value(&error).unwrap();
        let forwarded: ApiError = serde_json::from_value(first).unwrap();
        assert_eq!(forwarded, error);
        assert_eq!(
            serde_json::to_value(forwarded).unwrap()["message"],
            "backend_exited:3221225477"
        );
    }
    #[test]
    fn invalid_setting_reason_survives_shell_forwarding() {
        let error = ApiError::InvalidArgument {
            message: "两个快捷键不能相同".into(),
        };
        let wire = serde_json::to_value(&error).unwrap();
        assert_eq!(wire["message"], "两个快捷键不能相同");
        let forwarded: ApiError = serde_json::from_value(wire).unwrap();
        assert_eq!(forwarded, error);
        assert_eq!(
            serde_json::to_value(forwarded).unwrap()["problem"]["code"],
            "invalid_value"
        );
    }

    #[test]
    fn errors_expose_codes_without_backend_diagnostic_text() {
        let error = ApiError::Internal {
            message: "private native detail".into(),
        };
        let value = serde_json::to_value(&error).unwrap();
        assert_eq!(value["code"], "internal");
        assert_eq!(value["problem"]["code"], "backend_failed");
        assert!(value.get("message").is_none());
        let decoded: ApiError = serde_json::from_value(value).unwrap();
        assert_eq!(decoded.code(), "internal");
        assert!(decoded.message().is_empty());
        assert_eq!(parse_address("bad address", 1), Err(ApiError::InvalidAddress));
    }

    #[test]
    fn address_errors_survive_ipc_without_becoming_backend_unavailable() {
        for (error, code) in [
            (ApiError::InvalidAddress, "invalid_address"),
            (ApiError::NotMember, "not_member"),
            (ApiError::PersistenceFailed, "persistence_failed"),
            (ApiError::NetworkStopped, "network_stopped"),
        ] {
            let json = serde_json::to_value(&error).unwrap();
            assert_eq!(json["problem"]["code"], code);
            assert_eq!(serde_json::from_value::<ApiError>(json).unwrap(), error);
        }
        let device = DeviceKey(DeviceId([9; 32]));
        for request in [
            Request::MemberAddresses { device },
            Request::SetMemberAddress {
                device,
                address: "192.0.2.4:47470".into(),
            },
            Request::MoveDeviceOrder {
                device,
                placement: DeviceOrderPlacement::Above(DeviceKey(DeviceId([3; 32]))),
            },
        ] {
            assert_eq!(
                serde_json::from_value::<Request>(serde_json::to_value(&request).unwrap()).unwrap(),
                request
            );
        }
    }

    #[test]
    fn peer_contacts_status_maps_setting_and_exact_advertised_capacity() {
        use super::PeerContactsPath;
        for capacity in [None, Some(0), Some(2), Some(4), Some(5), Some(6)] {
            assert_eq!(
                PeerContactsPath::derive(false, capacity),
                PeerContactsPath::ShortcutsDisabledBySetting
            );
            assert_eq!(
                PeerContactsPath::derive(true, capacity),
                if capacity == Some(5) {
                    PeerContactsPath::Contacts
                } else {
                    PeerContactsPath::ShortcutsTargetUnsupported
                }
            );
        }
        let local = serde_json::to_value(oink_input::ContactInjectionStatus::from_capacity(None)).unwrap();
        assert_eq!(local["init_error_kind"], "platform_unsupported");
        assert_eq!(local["max_contacts"], serde_json::Value::Null);
        assert_eq!(serde_json::to_value(PeerContactsPath::Contacts).unwrap(), "contacts");
        assert_eq!(
            serde_json::to_value(PeerContactsPath::ShortcutsDisabledBySetting).unwrap(),
            "shortcuts_disabled_by_setting"
        );
        assert_eq!(
            serde_json::to_value(PeerContactsPath::ShortcutsTargetUnsupported).unwrap(),
            "shortcuts_target_unsupported"
        );
    }
    #[test]
    fn game_mode_json_reports_hiding_cause_without_disabling_auto() {
        let status = super::GameModeStatus::from(oink_routing::GameModeStatus {
            holder: oink_foundation::DeviceId([1; 32]),
            epoch: 7,
            mode: oink_routing::GameMode::Auto,
            detected: true,
            active: true,
            cursor_hiding_cause_available: Some(false),
        });
        let json = serde_json::to_value(status).unwrap();
        assert_eq!(json["cursor_hiding_cause_available"], false);
        assert_eq!(json["active"], true);
        assert!(json.get("automatic_detection_available").is_none());
    }
    #[test]
    fn hex_ids_and_addresses() {
        assert_eq!(parse_hex::<2>("0aFf"), Some([0x0a, 0xff]));
        assert_eq!(parse_hex::<2>("0aF"), None);
        assert_eq!(parse_hex::<1>("zz"), None);
        assert_eq!(
            parse_address("192.0.2.23", 47470).unwrap().to_string(),
            "192.0.2.23:47470"
        );
        assert_eq!(parse_address(" 192.0.2.2:47480 ", 47470).unwrap().port(), 47480);
        assert!(parse_address("[fe80::1]:47470", 1).is_ok());
        assert!(matches!(
            parse_address("192.168.1", 47470),
            Err(ApiError::InvalidAddress)
        ));
    }
}

#[cfg(test)]
mod sharing_state_tests {
    use super::SharingState;
    #[test]
    fn sharing_requires_ready_link_unpaused_and_attached_input() {
        for link_ready in [false, true] {
            for paused in [false, true] {
                for attached in [false, true] {
                    let state = SharingState::derive(link_ready, paused, attached);
                    assert_eq!(state == SharingState::Active, link_ready && !paused && attached);
                    assert_eq!(state == SharingState::Establishing, link_ready && !paused && !attached);
                    assert_eq!(state == SharingState::NotSharing, !link_ready || paused);
                }
            }
        }
    }
}

#[cfg(test)]
mod input_transform_contract_tests {
    use super::*;
    use oink_foundation::{
        input::KeyCode,
        input_transform::{KeyMapping, KeyPreset, KeyboardMapping, TargetOverride},
    };

    #[test]
    fn keyboard_release_keys_survive_replies_and_events() {
        let settings = test_input_settings();
        assert_eq!(settings.keyboard_release_keys, oink_routing::KEYBOARD_RELEASE_KEYS);
        let reply = Reply::InputSettings(settings.clone());
        let decoded: InputSettings = serde_json::from_value(serde_json::to_value(reply).unwrap()).unwrap();
        assert_eq!(decoded.keyboard_release_keys, settings.keyboard_release_keys);
        let event = ApiEvent::InputSettings(settings.clone());
        let decoded: ApiEvent = serde_json::from_value(serde_json::to_value(event).unwrap()).unwrap();
        let ApiEvent::InputSettings(decoded) = decoded else {
            panic!("expected input settings event")
        };
        assert_eq!(decoded.keyboard_release_keys, settings.keyboard_release_keys);
    }

    #[test]
    fn native_caps_observation_survives_replies_and_events() {
        for observed in [Some(true), Some(false), None] {
            let mut settings = test_input_settings();
            settings.mac_caps_switches_input_source = observed;
            let reply = Reply::InputSettings(settings.clone());
            let decoded: InputSettings = serde_json::from_value(serde_json::to_value(reply).unwrap()).unwrap();
            assert_eq!(decoded.mac_caps_switches_input_source, observed);
            let event = ApiEvent::InputSettings(settings);
            let decoded: ApiEvent = serde_json::from_value(serde_json::to_value(event).unwrap()).unwrap();
            let ApiEvent::InputSettings(decoded) = decoded else {
                panic!("expected input settings event")
            };
            assert_eq!(decoded.mac_caps_switches_input_source, observed);
        }
    }

    #[test]
    fn input_transform_key_support_is_optional_read_only_api_data() {
        let settings = test_input_settings();
        let mut value = serde_json::to_value(&settings).unwrap();
        value.as_object_mut().unwrap().remove("key_support");
        let without: InputSettings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(without, settings);
        value["key_support"] = serde_json::Value::Bool(false);
        let ignored: InputSettings = serde_json::from_value(value).unwrap();
        assert_eq!(ignored, settings);
    }

    #[test]
    fn cli_self_exclusions_follow_scope_and_are_ignored_in_edits() {
        let source = DeviceId([1; 32]);
        let peer = DeviceId([2; 32]);
        let caps = KeyMapping {
            from: KeyCode::CAPS_LOCK,
            to: KeyCode::keyboard(4),
        };
        let function = KeyMapping {
            from: KeyCode::new(0xff, 3),
            to: KeyCode::RIGHT_SHIFT,
        };
        let media = KeyMapping {
            from: KeyCode::keyboard(5),
            to: KeyCode::new(KeyCode::PAGE_CONSUMER, 0xcd),
        };
        let mut native = oink_foundation::input_transform::InputTransform::initial("macos");
        native.macos.keyboard = KeyboardMapping {
            saved_custom: None,
            preset: KeyPreset::Custom,
            caps_tap_hold: None,
            table: vec![caps],
        };
        native.overrides = vec![
            TargetOverride {
                target: source,
                reverse_wheel: None,
                keyboard: Some(KeyboardMapping {
                    saved_custom: None,
                    preset: KeyPreset::Custom,
                    caps_tap_hold: None,
                    table: vec![function],
                }),
            },
            TargetOverride {
                target: peer,
                reverse_wheel: None,
                keyboard: Some(KeyboardMapping {
                    saved_custom: None,
                    preset: KeyPreset::Custom,
                    caps_tap_hold: None,
                    table: vec![media],
                }),
            },
        ];
        let projected = InputTransform::from(native.clone()).with_local_exclusions(source, "macos");
        assert_eq!(projected.local_exclusions.len(), 2);
        assert_eq!(projected.local_exclusions[0].scope, "macos");
        assert!(
            projected.local_exclusions[0]
                .reason
                .contains("系统设置 > 键盘 > 修饰键")
        );
        assert_eq!(projected.local_exclusions[1].target, Some(source.into()));
        assert!(projected.local_exclusions.iter().all(|i| i.mapping != media));
        let json = serde_json::to_value(projected).unwrap();
        assert_eq!(json["overrides"][0]["target"], source.to_hex());
        let edited: InputTransform = serde_json::from_value(json).unwrap();
        assert!(edited.local_exclusions.is_empty());
        assert_eq!(oink_foundation::input_transform::InputTransform::from(edited), native);
    }
}

#[cfg(test)]
mod product_boundary {
    use super::Request;

    #[test]
    fn request_schema_excludes_development_methods() {
        for value in [
            serde_json::json!({"method": "set_debug_delay", "params": {"peer": null, "config": null}}),
            serde_json::json!({"method": "input_trace_status"}),
            serde_json::json!({"method": "set_input_trace", "params": {"enabled": true}}),
        ] {
            assert!(serde_json::from_value::<Request>(value.clone()).is_err(), "{value}");
        }
        for method in ["overview", "restart_system"] {
            assert!(
                serde_json::from_value::<Request>(serde_json::json!({"method": method})).is_ok(),
                "{method}"
            );
        }
    }
}

#[cfg(test)]
fn test_input_settings() -> InputSettings {
    InputSettings {
        keyboard_release_keys: keyboard_release_keys(),
        mac_caps_switches_input_source: None,
        key_support: Default::default(),
        event_frequency: Default::default(),
        accept_contacts: true,
        touchpad_injection_enabled: true,
        contacts_injection_available: true,
        native_multifinger: true,
        mac_scroll_feel: true,
        forward_injected_input: true,
        take_foreground_on_leave: false,
        quicker_compat: false,
        forward_wheel_by_lines: true,
        device_gain: 1.,
        scroll: ScrollSettings { speed: 1. },
        pointer: PointerSettings {
            reference: PointerReference::LastScreen,
            scaling: PointerScaling::Physical,
            drag_across_devices: false,
        },
        hotkeys: Vec::new(),
        gestures_enabled: true,
        return_pointer_on_display_sleep: true,
        wake_displays_on_input: true,
        gap_travel: false,
    }
}
#[cfg(test)]
mod input_validation_tests {
    use super::*;
    #[test]
    fn old_input_settings_default_foreground_capture_off() {
        let mut value = serde_json::to_value(test_input_settings()).unwrap();
        value.as_object_mut().unwrap().remove("take_foreground_on_leave");
        assert!(
            !serde_json::from_value::<InputSettings>(value.clone())
                .unwrap()
                .take_foreground_on_leave
        );
        for enabled in [true, false] {
            value["take_foreground_on_leave"] = serde_json::json!(enabled);
            let settings: InputSettings = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(settings.take_foreground_on_leave, enabled);
            assert_eq!(
                serde_json::to_value(settings).unwrap()["take_foreground_on_leave"],
                enabled
            );
        }
    }
}
