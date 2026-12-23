import { invoke, isTauri } from '@tauri-apps/api/core';

/** The native snap bridge for pointer volume detents. */
export function alignmentHaptic() {
    if (isTauri()) {
        // Feedback is optional; shutdown must not produce an unhandled rejection.
        void invoke('shell_alignment_haptic').catch(() => {});
    }
}
