//! Tauri IPC client: main window, and the Windows tray.
use std::sync::{Arc, Mutex};

use oink_agent::api::{self, AgentApi, ApiError, ApiEvent, Reply, Request};
#[cfg(windows)]
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, State};

use oink_agent::remote::RemoteApi;

use crate::boot::BootInfo;

pub(crate) const ERROR_REPORTER: &str = r#"window.addEventListener('keydown',e=>{if(e.key==='Escape'&&new URLSearchParams(location.search).get('view')==='panel'){e.preventDefault();window.__TAURI_INTERNALS__?.invoke('shell_close')}});window.addEventListener('error',e=>window.__TAURI_INTERNALS__?.invoke('frontend_error',{message:String(e.error||e.message)}));window.addEventListener('unhandledrejection',e=>window.__TAURI_INTERNALS__?.invoke('frontend_error',{message:String(e.reason)}));"#;

#[tauri::command]
async fn startup_status(state: State<'_, Backend>) -> Result<String, ()> {
    Ok(state.startup.status_after(None).await)
}
#[tauri::command]
fn startup_retry(_state: State<'_, Backend>) {
    #[cfg(windows)]
    _state.startup.retry(false);
}
#[tauri::command]
fn startup_details() -> String {
    #[cfg(windows)]
    {
        format!(
            "{}\nUser logs: {}\nService logs: {}",
            oink_winsvc::backend::startup_details().unwrap_or_else(|e| e.to_string()),
            oink_foundation::paths::log_dir().display(),
            oink_winsvc::backend::service_log_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|e| e.to_string())
        )
    }
    #[cfg(not(windows))]
    String::new()
}
#[tauri::command]
async fn startup_open_logs() -> Result<(), crate::commands::ShellError> {
    let user = crate::commands::open_folder(oink_foundation::paths::log_dir()).await;
    #[cfg(windows)]
    {
        let path =
            oink_winsvc::backend::service_log_dir().map_err(|_| crate::commands::ShellError::OpenFolderFailed)?;
        if path.is_dir() {
            crate::commands::open_folder(path).await?;
        }
    }
    user
}
#[tauri::command]
fn startup_open_services() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut buffer = [0u16; 32768];
        // SAFETY: caller-owned writable UTF-16 buffer, length checked below.
        let length =
            unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        if length == 0 || length >= buffer.len() {
            return Err("Windows system directory unavailable".into());
        }
        let dir = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
        std::process::Command::new(dir.join("mmc.exe"))
            .arg(dir.join("services.msc"))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn frontend_error(message: String) {
    tracing::warn!(%message, "界面脚本错误");
}

/// 原先显示在窗口底部中央的提示，现在只写进日志。
#[tauri::command]
fn frontend_notice(code: String) {
    tracing::warn!(%code, "界面提示");
}

/// 推给前端的事件名；载荷为 [`ApiEvent`]（`{"type": ..., "data": ...}`）。
pub(crate) const EVENT: &str = "agent-event";

pub(crate) struct Backend {
    pub(crate) api: Option<Arc<dyn AgentApi>>,
    boot: BootInfo,
    pub(crate) startup: crate::service::Startup,
    pub(crate) remote: Option<RemoteApi>,
    pub(crate) control: Mutex<Option<oink_agent::ipc::UiControl>>,
    _ui_lock: Option<oink_agent::instance::InstanceLock>,
}

/// A duplicate never creates a second UI. Manual launches ask the existing
/// UI to show its main window; login/background launches simply exit.
fn hand_off_to_running_ui(api: &RemoteApi, launched_at_login: bool) -> bool {
    #[cfg(windows)]
    if let Some(id) = oink_agent::native_controls::launch_command(std::env::args().skip(1)) {
        match oink_agent::native_controls::dispatch(api, &id) {
            Ok(Some(oink_agent::native_controls::ShellAction::Quit)) => return api.request_stop().is_ok(),
            Ok(Some(_)) => {}
            Ok(None) => return true,
            Err(error) => {
                tracing::warn!(%error,"taskbar command refused");
                return false;
            }
        }
    } else if launched_at_login {
        return true;
    }
    #[cfg(not(windows))]
    if launched_at_login {
        return true;
    }
    #[cfg(not(windows))]
    if let Err(error) = crate::service::check_backend_ownership(api.data_dir()) {
        tracing::warn!(%error, "cannot hand off without backend process ownership");
        return false;
    }
    #[cfg(windows)]
    return match crate::foreground_windows::handoff(api.data_dir()) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "foreground handoff failed");
            false
        }
    };
    #[cfg(not(windows))]
    match api.show_window() {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("another KVM Lite UI is running but could not be asked to show its window: {e}");
            false
        }
    }
}

/// Explicit product quit stops sharing; closing the UI never does.
#[cfg(windows)]
fn quit_app(app: &AppHandle) {
    let remote = app.state::<Backend>().remote.clone();
    if let Some(remote) = remote {
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(error) = remote.request_stop() {
                tracing::error!(%error, "could not stop backend");
            }
        });
    } else {
        app.exit(0);
    }
}

#[tauri::command]
fn boot_info(state: State<'_, Backend>) -> BootInfo {
    state.boot.clone()
}

/// 执行一次 API 调用。放到阻塞线程池里：部分命令（如 `connect_by_ip`）会等待网络。
#[tauri::command]
async fn api_call(
    window: tauri::WebviewWindow,
    state: State<'_, Backend>,
    request: Request,
) -> Result<Reply, ApiError> {
    if crate::shell_policy::View::from_label(window.label()).is_none() {
        return Err(ApiError::InvalidState {
            message: "unknown product window".into(),
        });
    }
    state
        .startup
        .wait()
        .await
        .map_err(|message| ApiError::Unavailable { message })?;
    let api = state.api.clone().ok_or_else(|| ApiError::Unavailable {
        message: "服务尚未启动，请退出 KVM Lite 后重新打开。".into(),
    })?;
    tauri::async_runtime::spawn_blocking(move || api::dispatch(api.as_ref(), request))
        .await
        .map_err(|e| ApiError::Internal { message: e.to_string() })?
}

pub fn run() {
    oink_agent::logs::init_ui();
    tracing::info!(pid = std::process::id(), "UI process starting");
    let ui_lock;
    let remote_api;
    let api: Option<Arc<dyn AgentApi>> = {
        let data_dir = oink_foundation::paths::data_dir();
        let remote = RemoteApi::new(data_dir.clone());
        if std::env::args().any(|arg| arg == oink_agent::backend::REOPEN_FLAG)
            && let Err(error) = crate::service::wait_previous_pair(&data_dir)
        {
            tracing::error!(%error);
            return;
        }
        #[cfg(target_os = "macos")]
        if !oink_agent::backend::startup_macos::connect_ui(&data_dir) {
            return;
        }
        match oink_agent::instance::acquire_ui(&data_dir) {
            Ok(lock) => {
                ui_lock = Some(lock);
                #[cfg(windows)]
                if let Err(error) = crate::foreground_windows::publish() {
                    tracing::error!(%error, "could not publish foreground owner");
                    return;
                }
            }
            Err(error) => {
                if error.downcast_ref::<oink_agent::instance::AlreadyRunning>().is_some() {
                    let _ = hand_off_to_running_ui(
                        &remote,
                        oink_autostart::launched_at_login() || std::env::args().any(|arg| arg == "--background"),
                    );
                } else {
                    tracing::error!(%error, "UI single-instance lock failed");
                }
                return;
            }
        }
        remote_api = Some(remote.clone());
        Some(Arc::new(remote))
    };
    let boot = BootInfo::new(remote_api.is_some());
    let app = tauri::Builder::default()
        // The UI uses window/tray events and backend IPC, not raw device events.
        // `Always` means always filter them out: tao removes the Windows mouse/
        // keyboard Raw Input registrations, avoiding WM_INPUT work at mouse rate.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .manage(crate::shell::Shell::default())
        .manage(crate::live_views::Demand::default())
        .manage(Backend {
            api,
            boot,
            startup: crate::service::Startup::new(cfg!(windows)),
            remote: remote_api,
            control: Mutex::new(None),
            _ui_lock: ui_lock,
        })
        .invoke_handler(tauri::generate_handler![
            boot_info, startup_status, startup_retry, startup_details, startup_open_logs, startup_open_services,
            frontend_error,
            frontend_notice,
            api_call,
            crate::live_views::live_views,
            crate::shell::shell_open,
            crate::shell::shell_ready,
            crate::shell::shell_close,
            crate::shell::shell_titlebar_center,
            crate::shell::shell_start_title_drag,
            crate::shell::shell_resize_panel,
            crate::shell::shell_show_panel,
            crate::commands::shell_alignment_haptic,
            crate::commands::shell_open_url,
            crate::commands::shell_quit,
            crate::commands::shell_set_status_icon,
            crate::commands::shell_set_log_level,
            crate::native_menu::shell_set_language
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                crate::native_menu::install(app.handle(), oink_agent::config::UiLanguage::Auto)?;
                app.on_menu_event(|app, event| {
                    use oink_agent::native_controls::ShellAction;
                    let focused = || app.webview_windows().into_values().find(|w| w.is_focused().unwrap_or(false));
                    match event.id().as_ref() {
                        "shell-close-window" => {
                            if let Some(window) = focused() { let _ = window.close(); }
                            return;
                        }
                        "shell-minimize" => {
                            if let Some(window) = focused() { let _ = window.minimize(); }
                            return;
                        }
                        _ => {}
                    }
                    let action = match event.id().as_ref() {
                        "shell-main" => ShellAction::Show,
                        "shell-quit" => ShellAction::Quit,
                        _ => return,
                    };
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::native_controls::shell_action(&app, action).await;
                    });
                });
            }
            let handle = app.handle().clone();
            let quitting = handle.clone();
            let opening = handle.clone();
            let control = tauri::async_runtime::block_on(oink_agent::ipc::UiControl::start_with_open(
                &oink_foundation::paths::data_dir(),
                move || quitting.exit(0),
                move || show_main(&opening),
            ))?;
            *handle.state::<Backend>().control.lock().unwrap() = Some(control);
            app.on_menu_event(|app,event| {
                if let Some(id) = event.id().as_ref().strip_prefix("native-") {
                    crate::native_controls::invoke(app,id);
                }
            });
            // A login launch on Windows has no WebView at all. macOS only starts
            // this executable when its backend has a reason to show a window.
            let show_at_start = crate::shell_policy::shows_on_start(
                oink_autostart::launched_at_login(),
                std::env::args().any(|arg| arg == "--background" || arg == oink_agent::native_controls::ARGUMENT),
            );
            #[cfg(windows)]
            {
                // One watch follows the process lifetime. A closed WebView must
                // not leave a pending native IPC invocation for each reopening.
                let observer = handle.clone();
                tauri::async_runtime::spawn(async move {
                    use tauri::Emitter;
                    let mut previous = None;
                    loop {
                        let next = observer.state::<Backend>().startup.status_after(previous).await;
                        let _ = observer.emit_to("main", "startup-changed", &next);
                        if next == "ready" {break;}
                        previous = Some(next);
                    }
                });
                crate::foreground_windows::install(&handle);
                app.manage(crate::app_icon::AppIcon::default());
                setup_tray(&handle)?;
            }
            forward_events(&handle);
            crate::native_controls::initialize(&handle);
            #[cfg(windows)]
            if let Some(id) = oink_agent::native_controls::launch_command(std::env::args().skip(1)) {
                crate::native_controls::invoke(&handle,&id);
            }
            if let Some(remote) = handle.state::<Backend>().remote.clone() {
                let connected = handle.clone();
                std::thread::spawn(move || {
                    #[cfg(windows)]
                    let mut presented = false;
                    #[cfg(windows)]
                    loop {
                        let revision = connected.state::<Backend>().startup.session_revision();
                        let result = crate::service::start_once(&remote, |detail| {
                            connected.state::<Backend>().startup.waiting(detail);
                            if show_at_start && !presented {
                                presented = true;
                                show_main(&connected);
                            }
                        });
                        match result {
                            Ok(()) => break,
                            Err(error) => {
                                tracing::error!(%error, "backend startup failed");
                                let state = connected.state::<Backend>();
                                state.startup.finish(Err(error.clone()));
                                if remote.build_mismatch() {
                                    connected.exit(0);
                                    return;
                                }
                                if !presented { presented = true; show_main(&connected); }
                                // A WTS notification may race the broker's rejection. Consume
                                // that activation once, even if it arrived before finish().
                                if error.starts_with("startup_session:") && state.startup.session_revision() != revision
                                    && oink_winsvc::session::current_launch_allowed() {
                                    state.startup.retry(true);
                                }
                                tauri::async_runtime::block_on(state.startup.wait_for_retry(error));
                            }
                        }
                    }
                    // State the native shell keeps outside the WebViews.
                    let seed = || {
                        if let Ok(preferences) = remote.ui_preferences() {
                            crate::native_controls::language(&connected, preferences.ui_language);
                        }
                        if let Ok(view) = remote.device_cards() {
                            crate::native_controls::cards(&connected, &view);
                        }
                    };
                    crate::service::follow(
                        &remote,
                        |_| {
                            // The status panel may already be visible. Release its
                            // initial reads only after the event stream is attached.
                            #[cfg(windows)]
                            {
                                connected.state::<Backend>().startup.finish(Ok(()));
                            }
                            seed();
                            // Subscribe before the WebView starts its initial API reads,
                            // so changes during that load are already queued as events.
                            #[cfg(windows)] let show_at_start = show_at_start && !presented;
                            if show_at_start {
                                show_main(&connected);
                            }
                            if let Err(error) = oink_agent::ipc::Client::connect(remote.data_dir()).and_then(|c| c.ui_ready()) {
                                tracing::error!(%error, "UI readiness handshake failed");
                                connected.exit(1);
                            }
                        },
                        |_| {
                            // Events were lost while the subscription was down.
                            // The new one is already open, so a reload reads
                            // current state and misses nothing after it.
                            seed();
                            for window in connected.webview_windows().values() {
                                if let Err(error) = window.eval("window.location.reload()") {
                                    tracing::warn!(%error, label = window.label(), "view reload after resubscribe failed");
                                }
                            }
                        },
                        |end| {
                            tracing::info!(?end, "backend subscription ended; exiting UI");
                            handle.exit(0);
                        },
                    )
                });
            } else if show_at_start {
                crate::shell::open_normal(&handle, crate::shell_policy::View::Main);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("启动 KVM Lite 界面失败");
    #[cfg(target_os = "macos")]
    let app = {
        let mut app = app;
        // Tao defaults to Regular even for an LSUIElement bundle. Configure its
        // initial policy before run(), which applies it at didFinishLaunching.
        // Doing this in setup() is too late: Regular -> Accessory -> Regular
        // races Dock's asynchronous registration and can leave a zero-width
        // tile although the UI reports Regular (observed on macOS 26). The first
        // normal-window request now makes the only Accessory -> Regular change;
        // panel/login launches never create an initial Regular Dock tile.
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        app
    };
    #[cfg(target_os = "macos")]
    let _visibility_observers = crate::live_views::watch_application(app.handle());
    app.run(|handle, event| {
        #[cfg(windows)]
        if let tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::ThemeChanged(_),
            ..
        } = &event
        {
            crate::app::on_main(handle, crate::app_icon::refresh);
        }
        if let tauri::RunEvent::WindowEvent { label, event, .. } = &event {
            match event {
                tauri::WindowEvent::Destroyed => {
                    crate::live_views::closed(handle, label);
                }
                _ => crate::live_views::refresh(handle),
            }
        }
        if let tauri::RunEvent::WindowEvent { label, event, .. } = &event {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let label = label.clone();
                crate::app::on_main(handle, move |app| crate::shell::window_destroyed(app, &label));
            }
            #[cfg(windows)]
            if label == "panel" && matches!(event, tauri::WindowEvent::Focused(false)) {
                crate::shell::panel_lost_focus(handle);
            }
            let _ = label;
        }
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &event {
            // Last-window close destroys its WebView, leaving an empty event loop
            // available for the next status-item click. Explicit exit still exits.
            api.prevent_exit();
        }
        if matches!(event, tauri::RunEvent::Exit) {
            crate::shell::shutdown(handle);
            // Tauri's event loop exits the process directly, skipping main's guard.
            oink_agent::logs::flush();
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            show_main(handle);
        }
        let _ = (handle, event);
    });
}

/// Acquire and release UI handles inside the event loop, including their destructors.
pub(crate) fn on_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || f(&handle)) {
        tracing::warn!(%error, "could not schedule UI update");
    }
}

pub(crate) fn show_main(app: &AppHandle) {
    on_main(app, show_main_on_main);
}

fn show_background(app: &AppHandle) {
    #[cfg(windows)]
    crate::shell::open_with_activation(
        app,
        crate::shell_policy::View::Main,
        crate::shell_policy::OpenTrigger::Backend.activation(),
    );
    #[cfg(not(windows))]
    show_main(app);
}

fn show_main_on_main(app: &AppHandle) {
    crate::shell::close_panel(app);
    crate::shell::open_normal(app, crate::shell_policy::View::Main);
}

#[cfg(windows)]
fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let icon = crate::app_icon::tray_image(app).map_err(|error| tauri::Error::Io(std::io::Error::other(error)))?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("KVM Lite")
        .show_menu_on_left_click(false)
        .build(app)?;
    crate::tray_windows::install(app)?;
    crate::app_icon::tray_created(app);
    Ok(())
}

fn forward_events(app: &AppHandle) {
    let Some(api) = app.state::<Backend>().api.clone() else {
        return;
    };
    let handle = app.clone();
    #[cfg(windows)]
    let data_dir = oink_foundation::paths::data_dir();
    api.subscribe(Arc::new(move |ev: &ApiEvent| {
        if let ApiEvent::DeviceCards(view) = ev {
            crate::native_controls::cards(&handle, view);
        }
        if let ApiEvent::UiPreferences(preferences) = ev {
            crate::native_controls::language(&handle, preferences.ui_language);
        }
        if !matches!(ev, ApiEvent::Stats(_)) || crate::live_views::stats_enabled(&handle) {
            crate::live_views::forward(&handle, ev);
        }
        if let ApiEvent::TogglePanel(anchor) = ev {
            crate::shell::toggle_panel(&handle, *anchor);
        }
        #[cfg(windows)]
        if matches!(ev, ApiEvent::ReopenOink) {
            let result =
                std::env::current_exe().and_then(|exe| oink_agent::backend::launch::reopen_entry(&exe, &data_dir));
            match result {
                Ok(_) => quit_app(&handle),
                Err(error) => tracing::error!(%error, "could not reopen KVM Lite"),
            }
        }
        // Backend IPC is not evidence of a Windows foreground grant.
        if matches!(ev, ApiEvent::ShowWindow) {
            show_background(&handle);
        }
    }));
}
