//! Start-up safety net shared by Term Pro and Term Pro - Diagnostics.
//!
//! WebView2 (the engine that draws the window) can crash while starting,
//! most often because an overlay such as RivaTuner Statistics Server (MSI
//! Afterburner's on-screen display) injects itself into it. The window then
//! stays blank. If the page has not checked in a few seconds after launch,
//! relaunch (nothing is connected yet); if it keeps failing, say why instead
//! of leaving a blank window.

use std::os::windows::process::CommandExt;
use std::time::Duration;

use tauri::{AppHandle, Manager};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RESTART_ARG: &str = "--watchdog-restart";
const MAX_RESTARTS: u32 = 2;

/// How many times this launch has already been restarted by the watchdog.
fn restarts() -> u32 {
    std::env::args()
        .filter_map(|a| {
            let rest = a.strip_prefix(RESTART_ARG)?;
            Some(rest.strip_prefix('=').and_then(|n| n.parse().ok()).unwrap_or(1))
        })
        .max()
        .unwrap_or(0)
}

/// Call first thing in main(): after a restart, give the previous
/// instance's WebView2 processes time to release the data folder.
pub fn pause_if_restarted() {
    let n = restarts();
    if n > 0 {
        std::thread::sleep(Duration::from_secs(2 * n as u64));
    }
}

fn rtss_running() -> bool {
    std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq RTSS.exe", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("rtss.exe"))
        .unwrap_or(false)
}

/// Watches start-up. `ui_alive` reports whether the page has checked in recently.
pub fn watch(handle: AppHandle, app_name: &'static str, ui_alive: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(9));
        if ui_alive() {
            return;
        }
        let n = restarts();
        if n < MAX_RESTARTS {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg(format!("{RESTART_ARG}={}", n + 1)).spawn();
            }
            handle.exit(0);
            return;
        }
        if let Some(w) = handle.get_webview_window("main") {
            let _ = w.hide();
        }
        let cause = if rtss_running() {
            "RivaTuner Statistics Server (the MSI Afterburner on-screen display) is running, and it is known to crash \
             WebView2. To fix it, open RivaTuner, click Add, choose msedgewebview2.exe (in C:\\Program Files (x86)\\\
             Microsoft\\EdgeWebView\\Application\\<version>) and set Application detection level to None. Or close \
             RivaTuner and start the app again."
        } else {
            "This is usually caused by an overlay or screen recorder hooking into the app (RivaTuner / MSI Afterburner, \
             Discord, Steam or NVIDIA overlays) or by security software. Close overlays and start the app again, or \
             update the Microsoft Edge WebView2 Runtime."
        };
        rfd::MessageDialog::new()
            .set_title(app_name)
            .set_description(format!(
                "{app_name} could not start its display: Microsoft Edge WebView2 stopped while loading.\n\n{cause}"
            ))
            .set_level(rfd::MessageLevel::Error)
            .show();
        handle.exit(1);
    });
}
