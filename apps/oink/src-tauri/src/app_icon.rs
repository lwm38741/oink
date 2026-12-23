//! Windows tray status follows the current display and sharing state.
//! Normal windows and the macOS Dock use their static bundle icons.
use crate::icon_render::{Appearance, render_tray};
use oink_agent::tray::{TrayLook, TrayPresentation};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub(crate) struct AppIcon {
    presentation: Mutex<TrayPresentation>,
    applied: Mutex<Option<(Appearance, u32, TrayLook)>>,
}

fn current(app: &AppHandle) -> (Appearance, u32, TrayLook) {
    let appearance = Appearance {
        dark: oink_agent::appearance::taskbar_dark(),
        accent: [255, 107, 142],
    };
    let look = app.state::<AppIcon>().presentation.lock().unwrap().look;
    (appearance, platform::tray_size(app), look)
}

fn render((appearance, size, look): (Appearance, u32, TrayLook)) -> Result<tauri::image::Image<'static>, String> {
    let pixels = render_tray(look, appearance, size)?;
    // Tauri takes straight RGBA. Avoid PNG encode and decode for every change.
    let rgba = pixels
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let p = pixel.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect();
    Ok(tauri::image::Image::new_owned(rgba, size, size))
}

pub(crate) fn tray_image(app: &AppHandle) -> Result<tauri::image::Image<'static>, String> {
    let key = current(app);
    let icon = render(key)?;
    *app.state::<AppIcon>().applied.lock().unwrap() = Some(key);
    Ok(icon)
}

pub(crate) fn tray_created(app: &AppHandle) {
    if let Err(error) = platform::watch_tray_metrics(app) {
        tracing::warn!(%error, "tray display notifications unavailable");
    }
    refresh(app);
}

pub(crate) fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else { return };
    let state = app.state::<AppIcon>();
    let key = current(app);
    if *state.applied.lock().unwrap() == Some(key) {
        return;
    }
    match render(key).and_then(|icon| tray.set_icon(Some(icon)).map_err(|e| e.to_string())) {
        Ok(()) => *state.applied.lock().unwrap() = Some(key),
        Err(error) => tracing::warn!(%error, "could not update tray icon"),
    }
}

pub(crate) fn device_cards(app: &AppHandle, view: &oink_agent::device_cards::DeviceCardsView) {
    if app.state::<AppIcon>().presentation.lock().unwrap().update(view) {
        crate::app::on_main(app, refresh);
    }
}

mod platform {
    use super::*;
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::{
            HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi},
            WindowsAndMessaging::SM_CXSMICON,
        },
    };

    pub(super) fn watch_tray_metrics(app: &AppHandle) -> Result<(), String> {
        use windows::Win32::{Foundation::HWND, UI::Shell::SetWindowSubclass};
        let tray = app.tray_by_id("main").ok_or("tray unavailable")?;
        let app = app.clone();
        tray.with_inner_tray_icon(move |tray| {
            let data = Box::into_raw(Box::new(app));
            // Observe the tray's existing owner window: it receives display
            // broadcasts even when no WebView exists. Never create a window or
            // poll DPI, and leave Explorer recreation to tray-icon itself.
            // SAFETY: this runs on the HWND's owning UI thread. The subclass
            // owns data until WM_NCDESTROY, or frees it on registration failure.
            if unsafe { SetWindowSubclass(HWND(tray.window_handle()), Some(tray_proc), 0x4f494e4b, data as usize) }
                .as_bool()
            {
                Ok(())
            } else {
                // SAFETY: failed registration never took ownership of our box.
                unsafe { drop(Box::from_raw(data)) };
                Err("could not observe tray owner window".to_owned())
            }
        })
        .map_err(|e| e.to_string())?
    }

    unsafe extern "system" fn tray_proc(
        hwnd: windows::Win32::Foundation::HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        id: usize,
        data: usize,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass},
            WindowsAndMessaging::{WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NCDESTROY, WM_SETTINGCHANGE},
        };
        // SAFETY: SetWindowSubclass supplies our live AppHandle box. Forward
        // first so native tray recreation/metrics settle before rendering.
        unsafe {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if msg == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(hwnd, Some(tray_proc), id);
                drop(Box::from_raw(data as *mut AppHandle));
            } else if matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE) {
                let app = &*(data as *const AppHandle);
                crate::app::on_main(app, refresh);
            }
            result
        }
    }

    pub(super) fn tray_size(app: &AppHandle) -> u32 {
        use windows::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint},
            UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        };
        if let Some(rect) = app.tray_by_id("main").and_then(|tray| tray.rect().ok().flatten()) {
            let position = rect.position.to_physical::<i32>(1.0);
            // Shell tray rectangles use physical pixels. Select the actual tray
            // monitor rather than the primary monitor when their DPIs differ.
            // SAFETY: read-only lookup using the live shell tray rectangle.
            let monitor = unsafe {
                MonitorFromPoint(
                    POINT {
                        x: position.x,
                        y: position.y,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            };
            let (mut x, mut y) = (0, 0);
            // SAFETY: read-only monitor/metric queries with valid output storage.
            if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok() {
                // SAFETY: x is the DPI returned for the tray's live monitor.
                return unsafe { GetSystemMetricsForDpi(SM_CXSMICON, x) as u32 };
            }
        }
        small_size()
    }

    fn small_size() -> u32 {
        // SAFETY: system DPI and metrics are read-only, including tray-only startup.
        unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) as u32 }
    }
}
