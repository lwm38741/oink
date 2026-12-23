//! The UI starts the Windows backend once, then follows one IPC subscription.
//! Ending that subscription ends the UI; this module never restarts a crashed backend.
use oink_agent::ipc::ServiceInfo;
use oink_agent::remote::{EventsEnd, RemoteApi};
use std::path::Path;
#[cfg(windows)]
use std::process::Command;
use std::process::ExitCode;
use std::time::{Duration, Instant};

pub const SERVICE_ARG: &str = "--lite-backend";
pub const STOP_SERVICE_ARG: &str = "--stop-service";
pub const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// Frontend API calls wait asynchronously while the broker retires the old
/// process. Shell menus and Quit remain independent of backend readiness.
#[derive(Debug, Clone, PartialEq)]
enum Phase {
    Starting,
    #[cfg(windows)]
    Waiting(String),
    Finished(Result<(), String>),
}
#[derive(Debug)]
pub(crate) struct Startup(
    tokio::sync::watch::Sender<Phase>,
    #[cfg(windows)] std::sync::atomic::AtomicU64,
);
impl Startup {
    pub(crate) fn new(pending: bool) -> Self {
        Self(
            tokio::sync::watch::channel(if pending {
                Phase::Starting
            } else {
                Phase::Finished(Ok(()))
            })
            .0,
            #[cfg(windows)]
            Default::default(),
        )
    }
    #[cfg(test)]
    pub(crate) fn ready(&self) -> bool {
        matches!(*self.0.borrow(), Phase::Finished(Ok(())))
    }
    #[cfg(any(windows, test))]
    pub(crate) fn finish(&self, result: Result<(), String>) {
        self.0.send_replace(Phase::Finished(result));
    }
    #[cfg(windows)]
    pub(crate) fn waiting(&self, detail: String) {
        self.0.send_if_modified(|phase| {
            let next = Phase::Waiting(detail);
            if *phase == next {
                return false;
            }
            *phase = next;
            true
        });
    }
    pub(crate) async fn status_after(&self, previous: Option<String>) -> String {
        let mut rx = self.0.subscribe();
        loop {
            let current = match &*rx.borrow_and_update() {
                Phase::Starting => "starting".into(),
                #[cfg(windows)]
                Phase::Waiting(detail) => detail.clone(),
                Phase::Finished(Ok(())) => "ready".to_owned(),
                Phase::Finished(Err(error)) => error.clone(),
            };
            if previous.as_ref() != Some(&current) {
                return current;
            }
            if rx.changed().await.is_err() {
                return "backend_startup_cancelled".into();
            }
        }
    }
    #[cfg(windows)]
    pub(crate) fn session_revision(&self) -> u64 {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
    #[cfg(windows)]
    pub(crate) fn session_activated(&self) {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Release);
        self.retry(true);
    }
    #[cfg(windows)]
    pub(crate) fn retry(&self, session_change: bool) {
        self.0.send_if_modified(|state| {
            if let Phase::Finished(Err(error)) = state {
                let allowed = if session_change {
                    error.starts_with("startup_session:")
                } else {
                    [
                        "startup_stopped:",
                        "startup_disabled:",
                        "startup_session:",
                        "backend_exited:",
                    ]
                    .iter()
                    .any(|code| error.starts_with(code))
                };
                if allowed {
                    *state = Phase::Starting;
                    return true;
                }
            }
            false
        });
    }

    #[cfg(windows)]
    pub(crate) async fn wait_for_retry(&self, error: String) {
        self.status_after(Some(error)).await;
    }
    pub(crate) async fn wait(&self) -> Result<(), String> {
        let mut state = self.0.subscribe();
        loop {
            if let Phase::Finished(result) = state.borrow().clone() {
                return result;
            }
            state
                .changed()
                .await
                .map_err(|_| "backend_startup_cancelled".to_owned())?;
        }
    }
}
#[cfg(windows)]
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// 程序入口：按命令行参数选择服务进程、停止服务或界面。返回 `None` 表示运行界面。
pub fn dispatch_args() -> Option<ExitCode> {
    let arg = std::env::args().nth(1)?;
    match arg.as_str() {
        #[cfg(windows)]
        oink_agent::backend::REOPEN_FLAG => {
            let result = wait_previous_pair(&oink_foundation::paths::data_dir()).and_then(|()| {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                // Persistent UI command lines stay argument-free, as required by the
                // installation role checks; --reopen belongs only to this waiting entry.
                // A tray started at login carries this marker for its lifetime.
                // Explicit reopen must show the new window even in that case.
                let mut command = Command::new(exe);
                command.env_remove(oink_autostart::LOGIN_LAUNCH_ENV);
                oink_agent::backend::launch::spawn_detached(&mut command)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            });
            Some(match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            })
        }
        #[cfg(windows)]
        SERVICE_ARG => {
            if require_normal_user_ui().is_err() {
                return Some(ExitCode::FAILURE);
            }
            oink_agent::logs::init_service();
            Some(ExitCode::from(oink_agent::host::run_service()))
        }
        #[cfg(windows)]
        "--prelogin" | "--service" => Some(ExitCode::FAILURE),
        #[cfg(windows)]
        "--lite-self-test" => Some(ExitCode::from(oink_agent::backend::windows_self_test())),
        #[cfg(windows)]
        STOP_SERVICE_ARG => {
            oink_agent::logs::init();
            let dir = oink_foundation::paths::data_dir();
            Some(match oink_agent::host::stop_service(&dir, STOP_TIMEOUT) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => {
                    tracing::error!("service process did not exit within {STOP_TIMEOUT:?}");
                    ExitCode::from(2)
                }
                Err(e) => {
                    tracing::error!("stop service: {e:#}");
                    ExitCode::FAILURE
                }
            })
        }
        _ => None,
    }
}

/// The portable UI starts only its own executable with the interactive user token.
#[cfg(windows)]
pub fn start_once(api: &RemoteApi, _waiting: impl FnMut(String)) -> Result<(), String> {
    let mut seen_owner = false;
    let mut launched = match oink_agent::instance::is_running(api.data_dir()) {
        Some(true) => {
            seen_owner = true;
            None
        }
        Some(false) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            Some(
                Command::new(exe)
                    .arg(SERVICE_ARG)
                    .env_remove(oink_autostart::LOGIN_LAUNCH_ENV)
                    .spawn()
                    .map_err(|e| format!("backend_exited:{e}"))?,
            )
        }
        None => return Err("backend_ownership_unavailable".into()),
    };
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Some(process) = &mut launched
            && let Some(code) = process
                .try_wait()
                .map_err(|e| format!("backend exit query failed: {e}"))?
        {
            return Err(format!("backend_exited:{code}"));
        }
        // A live backend may still be retrying its endpoint publication after
        // Windows scanner denial. Keep reading the file while that owner lives;
        // the launch deadline only bounds acquiring ownership, not publication.
        let owned = match oink_agent::instance::is_running(api.data_dir()) {
            Some(true) => {
                seen_owner = true;
                true
            }
            Some(false) if seen_owner && launched.is_none() => return Err("backend_unavailable".into()),
            Some(false) if Instant::now() >= deadline => return Err("backend_start_timeout".into()),
            Some(false) => false,
            None => return Err("backend_ownership_unavailable".into()),
        };
        if !owned {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        api.reset_connections();
        match api.hello_with_timeout(Duration::from_millis(100)) {
            Ok(info) if launched.as_ref().is_none_or(|process| process.id() == info.pid) => {
                return validate_running_backend(api);
            }
            Ok(_) => {}
            Err(error) if api.build_mismatch() => return Err(error.to_string()),
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn validate_running_backend(_api: &RemoteApi) -> Result<(), String> {
    #[cfg(windows)]
    {
        use oink_agent::api::AgentApi;
        if _api.status().map_err(|e| e.to_string())?.backend_uiaccess != Some(false) {
            return Err("无法确认后台处于普通桌面模式，请退出后重新打开 KVM Lite".into());
        }
    }
    Ok(())
}

/// An endpoint file is never evidence that a backend process owns this home.
pub fn check_backend_ownership(data_dir: &Path) -> Result<(), String> {
    match oink_agent::instance::is_running(data_dir) {
        Some(true) => Ok(()),
        Some(false) => Err("backend_unavailable".into()),
        None => Err("backend_ownership_unavailable".into()),
    }
}

/// Follows the backend for the UI's lifetime. There is no spawn path here and
/// no reconnect to a backend that went away. The one exception is a backend
/// that is still running and dropped this subscription for falling behind:
/// subscribe again and let `resubscribed` reload every view, as the IPC
/// contract describes. Exiting instead left the user with no UI at all.
pub fn follow(
    api: &RemoteApi,
    connected: impl FnOnce(&ServiceInfo),
    resubscribed: impl Fn(&ServiceInfo),
    ended: impl FnOnce(EventsEnd),
) {
    let mut end = api.follow_events(connected);
    while end == EventsEnd::Lagged {
        tracing::warn!("backend dropped a lagging event subscription; subscribing again");
        end = api.follow_events(&resubscribed);
    }
    ended(end);
}

/// Explicit reopen waits for both roles before creating their replacements.
pub fn wait_previous_pair(data_dir: &Path) -> Result<(), String> {
    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        let backend = oink_agent::instance::is_running(data_dir).ok_or("backend_ownership_unavailable")?;
        let ui = oink_agent::instance::is_ui_running(data_dir).ok_or("ui_ownership_unavailable")?;
        if !backend && !ui {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("原有 KVM Lite 进程未退出".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Only a user's interactive token may host WebView2. Administrator launches
/// (including the sole elevated token with UAC disabled) are supported. UIAccess
/// is reserved for the input backend: WebView content never needs its UIPI bypass.
#[cfg(windows)]
pub fn require_normal_user_ui() -> std::io::Result<()> {
    oink_winsvc::backend::require_interactive_ui()
}

#[cfg(test)]
mod startup_wait_tests {
    use super::*;
    #[tokio::test]
    async fn pending_handoff_waits_without_reporting_backend_failure_and_wakes_all_requests() {
        let startup = std::sync::Arc::new(Startup::new(true));
        let mut waiting = Vec::new();
        for _ in 0..3 {
            let startup = startup.clone();
            waiting.push(tokio::spawn(async move { startup.wait().await }));
        }
        tokio::task::yield_now().await;
        assert!(!startup.ready());
        assert!(waiting.iter().all(|request| !request.is_finished()));
        startup.finish(Ok(()));
        for request in waiting {
            request.await.unwrap().unwrap();
        }
        assert!(startup.ready());
        startup.wait().await.unwrap();
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn retries_only_proven_rejections_or_an_exited_process() {
        let startup = Startup::new(true);
        startup.finish(Err("startup_session: disconnected".into()));
        startup.retry(true);
        assert_eq!(startup.status_after(None).await, "starting");
        startup.retry(false);
        startup.finish(Err("backend_exited:17".into()));
        startup.retry(true);
        assert_eq!(startup.status_after(None).await, "backend_exited:17");
        startup.retry(false);
        assert_eq!(startup.status_after(None).await, "starting");
        startup.finish(Err("reading launch reply: broken pipe".into()));
        startup.retry(false);
        assert_eq!(startup.wait().await, Err("reading launch reply: broken pipe".into()));
    }
    #[tokio::test]
    async fn permanent_startup_failure_is_reported_without_losing_an_early_notification() {
        let startup = Startup::new(true);
        startup.finish(Err("launch denied".into()));
        assert_eq!(startup.wait().await, Err("launch denied".into()));
        assert!(!startup.ready());
    }
}
