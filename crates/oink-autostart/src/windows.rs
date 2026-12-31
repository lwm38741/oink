//! One highest-privilege logon task. Never point it at a user-writable portable copy.
use crate::{LaunchAtLoginProblem as Problem, LaunchAtLoginState as State, LaunchAtLoginStatus as Status};
use std::{os::windows::io::AsRawHandle, os::windows::process::CommandExt, process::Command};

fn login_task(op: &str) -> Result<Status, Problem> {
    let exe = std::env::current_exe().map_err(|_| Problem::MainAppRequired)?;
    let root = std::env::var_os("SystemRoot").ok_or(Problem::SystemUnavailable)?;
    let mut child =
        Command::new(std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("login-task.ps1"),
            ])
            .creation_flags(0x08000000)
            .env("KVM_LOGIN_EXE", exe)
            .env("KVM_LOGIN_OP", op)
            .spawn()
            .map_err(|_| Problem::SystemUnavailable)?;
    use windows::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::WaitForSingleObject,
    };
    // SAFETY: the child owns this valid process handle until after wait returns.
    if unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 6000) } != WAIT_OBJECT_0 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Problem::SystemUnavailable);
    }
    match child.wait().ok().and_then(|exit| exit.code()) {
        Some(0) => Ok(Status::new(State::Enabled, None)),
        Some(2) => Ok(Status::new(State::Disabled, None)),
        Some(3) => Err(Problem::InstalledAppRequired),
        Some(4) => Err(Problem::DifferentInstallation),
        _ => Err(Problem::SystemUnavailable),
    }
}
pub(crate) fn status() -> Status {
    login_task("status").unwrap_or_else(Status::unavailable)
}
pub(crate) fn set_enabled(enabled: bool) -> Result<Status, String> {
    login_task(if enabled { "enable" } else { "disable" }).map_err(|p| p.code().to_owned())
}
pub(crate) fn open_system_settings() -> Result<(), String> {
    Command::new("mmc.exe")
        .arg("taskschd.msc")
        .spawn()
        .map(|_| ())
        .map_err(|_| "login_item_settings_unavailable".into())
}
