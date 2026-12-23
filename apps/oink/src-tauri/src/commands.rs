//! Native operations used by every product view.
use tauri::{AppHandle, Manager};

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellError {
    InvalidUrl,
    OpenUrlFailed,
    OpenFolderFailed,
    QuitFailed,
    LogLevelUnavailable,
    #[cfg(target_os = "macos")]
    StatusIconOwnedByBackend,
    #[cfg(windows)]
    StatusIconUnavailable,
}

fn open_external(target: &std::ffi::OsStr) -> Result<(), ()> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("--")
            .arg(target)
            .status()
            .map_err(|_| ())?;
        if !status.success() {
            return Err(());
        }
    }
    #[cfg(windows)]
    {
        use windows::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            core::{HSTRING, PCWSTR, w},
        };
        // SAFETY: ShellExecute handles a URL/path directly, without a command interpreter.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(target),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as usize <= 32 {
            return Err(());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn shell_open_url(url: String) -> Result<(), ShellError> {
    let parsed = tauri::Url::parse(&url).map_err(|_| ShellError::InvalidUrl)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(ShellError::InvalidUrl);
    }
    tauri::async_runtime::spawn_blocking(move || open_external(std::ffi::OsStr::new(parsed.as_str())))
        .await
        .map_err(|_| ShellError::OpenUrlFailed)?
        .map_err(|_| ShellError::OpenUrlFailed)
}

pub async fn open_folder(path: std::path::PathBuf) -> Result<(), ShellError> {
    tauri::async_runtime::spawn_blocking(move || open_external(path.as_os_str()))
        .await
        .map_err(|_| ShellError::OpenFolderFailed)?
        .map_err(|_| ShellError::OpenFolderFailed)
}

#[tauri::command]
pub fn shell_set_log_level(level: String) -> Result<(), ShellError> {
    oink_agent::logs::set_level(&level).map_err(|_| ShellError::LogLevelUnavailable)
}

/// Windows owns its tray in this UI process. Mac visibility is applied by the
/// backend immediately after its authoritative native preference is committed.
#[tauri::command]
pub fn shell_set_status_icon(app: AppHandle, visible: bool) -> Result<(), ShellError> {
    #[cfg(windows)]
    {
        let tray = app.tray_by_id("main").ok_or(ShellError::StatusIconUnavailable)?;
        tray.set_visible(visible).map_err(|_| ShellError::StatusIconUnavailable)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (app, visible);
        Err(ShellError::StatusIconOwnedByBackend)
    }
}

#[tauri::command]
pub async fn shell_quit(app: AppHandle) -> Result<(), ShellError> {
    if oink_agent::instance::is_running(&oink_foundation::paths::data_dir()) == Some(false) {
        app.exit(0);
        return Ok(());
    }
    let remote = app.state::<crate::app::Backend>().remote.clone();
    if let Some(remote) = remote {
        tauri::async_runtime::spawn_blocking(move || remote.request_stop())
            .await
            .map_err(|_| ShellError::QuitFailed)?
            .map_err(|_| ShellError::QuitFailed)?;
    }
    app.exit(0);
    Ok(())
}

/// Alignment feedback belongs to the UI process; Windows has no general
/// precision-touchpad haptic API, so the same command is a no-op there.
#[tauri::command]
pub fn shell_alignment_haptic(app: AppHandle) {
    #[cfg(target_os = "macos")]
    {
        // AppKit feedback must run on its owning main thread, including when
        // the invocation originates from a Tauri worker thread.
        if let Err(error) = app.run_on_main_thread(|| {
            use objc2_app_kit::{
                NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
                NSHapticFeedbackPerformer,
            };
            NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
                NSHapticFeedbackPattern::Alignment,
                NSHapticFeedbackPerformanceTime::Now,
            );
        }) {
            tracing::debug!(%error, "alignment haptic unavailable");
        }
    }
    #[cfg(windows)]
    let _ = app;
}
