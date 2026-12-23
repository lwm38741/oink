# KVM Lite desktop interface

This modified Oink frontend uses [oink-ui](https://github.com/oinkvm/oink-ui) controls.
See the [fork README](../../README.md) for the supported target, build and tests.

The Tauri helper uses local IPC to reach the macOS backend. Keyboard preferences
are edited in `src/settings/WindowsKeys.tsx` and sent as a custom table through
`src/settings/prefs.ts`. Device discovery, pairing, audio and input routing
remain in the backend.
