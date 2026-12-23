import type { Platform } from '../window/DesktopWindow';
import { DEFAULT_SHORTCUTS } from './Shortcuts';
import type { ShortcutId, ShortcutPref } from './Shortcuts';
export type KeyPreset = 'mac' | 'win' | 'custom';
export interface KeyMap {
    keys: Record<string, string>;
    capsLong?: string;
    right?: Record<string,number>;
}
export const WINDOWS_DEFAULTS = { command:'ctrl', option:'win', control:'alt', backspace:'backspace', delete:'delete' };
export function presetMap(platform: Platform, preset: Exclude<KeyPreset, 'custom'>): KeyMap {
    if (platform === 'mac') {
        return preset === 'mac'
            ? { keys: { control: 'win', option: 'alt', command: 'ctrl', shift: 'shift', caps:'caps' } }
            : { keys: { control: 'ctrl', option: 'win', command: 'alt', shift: 'shift', caps: 'caps' } };
    }
    return preset === 'win'
        ? { keys: { ctrl: 'command', win: 'control', alt: 'option', shift: 'shift', caps: 'caps' } }
        : { keys: { ctrl: 'control', win: 'option', alt: 'command', shift: 'shift', caps: 'caps' } };
}
export type LogLevel = 'error' | 'warn' | 'info' | 'debug' | 'trace';
export type PermissionId = 'accessibility' | 'input' | 'network' | 'audio';
export interface Prefs {
    launchAtLogin: boolean;
    showInMenuBar: boolean;
    keyPreset: KeyPreset;
    keyCustom: Record<Platform, KeyMap>;
    /** Initialized Custom memory, including option-only edits before any key menu edit. */
    keyCustomTouched: Record<Platform, boolean>;
    capsSplit: boolean;
    allowFnMapping: boolean;
    pollLimit: '125' | '250' | '500' | 'none';
    scrollInvert: boolean;
    forwardWheelByLines: boolean;
    pointerGain: number;
    touchpadInject: boolean;
    nativeMultifinger: boolean;
    macScrollFeel: boolean;
    forwardInjectedInput: boolean;
    takeForegroundOnLeave: boolean;
    quickerCompat: boolean;
    audioEncodingQuality: 'smooth' | 'quality' | 'lossless';
    audioDevice: string;
    keepLocalPlayback: boolean;
    shortcuts: Record<ShortcutId, ShortcutPref>;
    logLevel: LogLevel;
    logMaxMb: string;
}
export const DEFAULT_PREFS: Prefs = {
    launchAtLogin: false,
    showInMenuBar: true,
    keyPreset: 'custom',
    keyCustom: { mac: { keys: { ...WINDOWS_DEFAULTS, caps:'caps', shift:'shift' } }, win: presetMap('win', 'win') },
    keyCustomTouched: { mac: false, win: false },
    capsSplit: false,
    allowFnMapping: false,
    pollLimit: '125',
    scrollInvert: false,
    forwardWheelByLines: true,
    pointerGain: 1,
    touchpadInject: true,
    nativeMultifinger: true,
    macScrollFeel: true,
    forwardInjectedInput: true,
    takeForegroundOnLeave: false,
    quickerCompat: false,
    audioEncodingQuality: 'quality',
    audioDevice: 'default',
    keepLocalPlayback: false,
    shortcuts: DEFAULT_SHORTCUTS,
    logLevel: 'info',
    logMaxMb: '1024',
};
export type PrefsApi = {
    pending: boolean;
    launchStatus: import('../api/types').LaunchAtLoginStatus | null;
    canEdit: (key:string) => boolean;
    confirmLaunchAtLogin: (enabled: boolean) => Promise<void>;
    hasOverrides: boolean;
    local: import('./model').LocalPreferences | null;
    setPrefs: (update: (current: Prefs) => Prefs) => void;
    prefs: Prefs;
    set: <K extends keyof Prefs>(key: K, value: Prefs[K]) => void;
};
