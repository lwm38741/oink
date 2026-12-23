
import { toFailure, transport } from "./transport";
import type * as T from "./types";

export { ApiFailure } from "./transport";

export async function call<R>(method: string, params?: Record<string, unknown>): Promise<R> {
  try {
    return await transport.call<R>(params ? { method, params } : { method });
  } catch (e) {
    throw toFailure(e);
  }
}

function requireInput(settings:T.InputSettings):T.InputSettings {
  if (typeof settings.accept_contacts !== 'boolean' || !Number.isFinite(settings.device_gain) || !Array.isArray(settings.hotkeys) || typeof settings.event_frequency !== 'string') throw new Error('Unsupported input settings response');
  return settings;
}
export const api = {
  memberAddresses: (device: string) => call<string[]>('member_addresses', {device}),
  setMemberAddress: (device: string,address: string) => call<null>('set_member_address', {device,address}),
  moveDeviceOrder: (device: string, placement: import('../devices/reorder').Placement) => call<null>('move_device_order', { device, placement }),
  lockFocusTo: (device: string) => call<null>('lock_focus_to', { device }),
  setForwardingControls: (requestId: string, versionToken: string, volumePercent: number, muted: boolean, deferPersistence = false) => call<import('./cards').DeviceControlReply>('set_forwarding_controls', { requestId, versionToken, volumePercent, muted, ...(deferPersistence ? { deferPersistence } : {}) }),
  deviceCards: () => call<import('./cards').DeviceCardsView>('device_cards'),
  invokeCard: (requestId: string, token: string) => call<import('./cards').DeviceControlReply>('invoke_device_card_action', { requestId, token }),
  setExitVolume: (requestId: string, versionToken: string, volumePercent: number, muted: boolean) => call<import('./cards').DeviceControlReply>('set_exit_volume', { requestId, versionToken, volumePercent, muted }),

  setInputTransform: (device: T.DeviceKey, settings: T.InputTransform) => call<null>("set_input_transform", { device, settings }),
  overview: () => call<T.Overview>("overview"),
  setLocalPaused: (requestId:string,paused:boolean) => call<import('./cards').DeviceControlReply>('set_local_paused',{requestId,paused}),
  setDevicePaused: (requestId:string,token:string,paused:boolean) => call<import('./cards').DeviceControlReply>('set_device_paused',{requestId,token,paused}),

  group: () => call<T.GroupView>("group"),
  removeMember: (device: T.DeviceKey) => call<null>("remove_member", { device }),
  leaveGroup: () => call<null>("leave_group"),
  networkInfo: () => call<T.NetworkInfo>("network_info"),

  inputSettings: () => call<T.InputSettings>("input_settings").then(requireInput),
  setInputSettings: (settings: Partial<T.InputSettings>) => call<null>("set_input_settings", { settings }),

  setMicrophoneInput: (input: string | null) => call<null>("set_microphone_input", {input}),
  audioStatus: () => call<T.AudioStatus>("audio_status"),
  // Call only after the user confirms the restart dialog.
  restartSystem: () => call<null>("restart_system"),
  microphonePluginStatus: () => call<T.MicrophonePluginStatus>("microphone_plugin_status"),
  microphonePluginAction: (action:'install'|'uninstall') => call<T.MicrophonePluginStatus>("microphone_plugin_action",{action}),

  setAudioSettings: (settings: Partial<T.AudioSettings>) => call<null>("set_audio_settings", { settings }),

  logs: (after: number | null, limit: number) => call<T.LogLine[]>("logs", { after, limit }),

  permissions: () => call<T.PermissionItem[]>("permissions"),
  requestPermission: (kind: T.PermissionKind) => call<null>("request_permission", { kind }),
  openPermissionSettings: (kind: T.PermissionKind) => call<null>("open_permission_settings", { kind }),

  resetGroupState: () => call<null>("reset_group_state"),

  launchAtLoginStatus: () => call<T.LaunchAtLoginStatus>("launch_at_login_status"),

  setLaunchAtLogin: (enabled: boolean) => call<T.LaunchAtLoginStatus>("set_launch_at_login", { enabled }),

  openLaunchAtLoginSettings: () => call<null>("open_launch_at_login_settings"),

};

export const shell = {
  open: (view: 'main' | 'panel' | 'about' | 'quit') => transport.shell<void>('shell_open', { view }),
  close: () => transport.shell<void>('shell_close'),
  ready: () => transport.shell<void>('shell_ready', { generation: (window as Window & { __OINK_WINDOW_GENERATION__?: number }).__OINK_WINDOW_GENERATION__ ?? 0 }),
  titlebarCenter: () => transport.shell<number | null>('shell_titlebar_center'),
  startTitleDrag: () => transport.shell<void>('shell_start_title_drag'),
  quit: () => transport.shell<void>('shell_quit'),
  resizePanel: (width: number, height: number) => transport.shell<void>('shell_resize_panel', { width, height }),
  showPanel: () => transport.shell<void>('shell_show_panel'),
  openUrl: (url: string) => transport.shell<void>('shell_open_url', { url }),
  setLanguage: (language: import('../i18n').LanguageChoice) => transport.shell<void>('shell_set_language', {language}),
  setLogLevel: (level: string) => transport.shell<void>('shell_set_log_level', {level}),
  logNotice: (code: string) => transport.shell<void>('frontend_notice', {code}),
  setStatusIcon: (visible: boolean) => transport.shell<void>('shell_set_status_icon', {visible}),

  liveViews: (views: T.LiveViews) => transport.shell<void>("live_views", { views }),
  bootInfo: () => transport.shell<T.BootInfo>("boot_info"),

};

export const onAgentEvent = (handler: (e: import('./store').ProductEvent) => void) => transport.onEvent(handler);
