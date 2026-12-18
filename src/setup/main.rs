// Term Pro Setup: a small installer window that carries TermPro.exe and
// TermPro-Diagnostics.exe inside it. Install > choose a folder > Launch.
// Built after the two apps (build.bat), because it embeds dist\*.exe.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)] // Setup only uses the developer link
#[path = "../appearance.rs"]
mod appearance;
#[path = "../install.rs"]
mod install;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, State, WebviewUrl, WebviewWindowBuilder};

const MAIN_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/dist/TermPro.exe"));
const DIAG_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/dist/TermPro-Diagnostics.exe"));

/// The folder the last install went to (for the desktop shortcut and Launch).
struct Done(Mutex<Option<PathBuf>>);

#[derive(Serialize)]
struct SetupInfo {
    version: &'static str,
    installed_version: Option<String>,
    dir: String,
    size_mb: f64,
}

#[tauri::command]
async fn get_info() -> Result<SetupInfo, String> {
    let inst = install::installed();
    Ok(SetupInfo {
        version: env!("CARGO_PKG_VERSION"),
        installed_version: inst.as_ref().map(|i| i.version.clone()),
        dir: inst.map(|i| i.dir).unwrap_or_else(install::default_dir).display().to_string(),
        size_mb: (MAIN_BYTES.len() + DIAG_BYTES.len()) as f64 / 1_048_576.0,
    })
}

/// Folder picker. The app gets its own "Term Pro" folder inside the one picked.
#[tauri::command]
async fn pick_folder(current: String) -> Result<Option<String>, String> {
    let mut start = PathBuf::from(current);
    while !start.as_os_str().is_empty() && !start.is_dir() {
        start = start.parent().map(Path::to_path_buf).unwrap_or_default();
    }
    let mut d = rfd::FileDialog::new().set_title("Choose where to install Term Pro");
    if start.is_dir() {
        d = d.set_directory(&start);
    }
    Ok(d.pick_folder().map(|p| {
        let named = p.file_name().map_or(false, |n| n.to_string_lossy().eq_ignore_ascii_case("Term Pro"));
        if named { p } else { p.join("Term Pro") }.display().to_string()
    }))
}

fn write_exe(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| match (e.kind(), e.raw_os_error()) {
        (_, Some(32)) | (_, Some(33)) => format!(
            "{} is open. Close it and click Install again.",
            if path.ends_with(install::DIAG_EXE) { "Term Pro - Diagnostics" } else { "Term Pro" }
        ),
        (ErrorKind::PermissionDenied, _) => "Windows won't let Setup write to this folder. Pick a folder in your user profile, or run Setup as administrator.".into(),
        _ => format!("Could not write {}: {e}", path.display()),
    })
}

#[tauri::command]
async fn install(done: State<'_, Done>, dir: String, with_diag: bool) -> Result<(), String> {
    let dir = PathBuf::from(dir.trim());
    if !dir.is_absolute() {
        return Err("Enter a full folder path, such as C:\\Tools\\Term Pro.".into());
    }
    let result = tauri::async_runtime::spawn_blocking({
        let dir = dir.clone();
        move || -> Result<(), String> {
            fs::create_dir_all(&dir).map_err(|e| match e.kind() {
                ErrorKind::PermissionDenied => "Windows won't let Setup create this folder. Pick a folder in your user profile, or run Setup as administrator.".to_string(),
                _ => format!("Could not create the folder: {e}"),
            })?;
            write_exe(&dir.join(install::MAIN_EXE), MAIN_BYTES)?;
            let mut size = MAIN_BYTES.len();
            if with_diag {
                write_exe(&dir.join(install::DIAG_EXE), DIAG_BYTES)?;
                size += DIAG_BYTES.len();
            }
            install::register(&dir, env!("CARGO_PKG_VERSION"), with_diag, (size / 1024) as u64)
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    result?;
    *done.0.lock().unwrap() = Some(dir);
    Ok(())
}

/// Last page: optional desktop shortcut, optional launch, then Setup closes.
#[tauri::command]
async fn finish(app: AppHandle, done: State<'_, Done>, desktop: bool, launch: bool) -> Result<(), String> {
    let Some(dir) = done.0.lock().unwrap().clone() else {
        app.exit(0);
        return Ok(());
    };
    if desktop {
        tauri::async_runtime::spawn_blocking({
            let dir = dir.clone();
            move || install::desktop_shortcut(&dir)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not make the desktop shortcut: {e}"))?;
    }
    if launch {
        std::process::Command::new(dir.join(install::MAIN_EXE))
            .current_dir(&dir)
            .spawn()
            .map_err(|e| format!("Could not start Term Pro: {e}"))?;
    }
    app.exit(0);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(Done(Mutex::new(None)))
        .setup(|app| {
            // WebView2 needs a cache folder; keep it in temp so Setup leaves nothing beside itself
            let data = std::env::temp_dir().join("TermPro.Setup.data");
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("setup/index.html".into()))
                .title("Term Pro Setup")
                .inner_size(560.0, 400.0)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .shadow(true)
                .background_color(tauri::window::Color(27, 28, 34, 255))
                .visible(false)
                .center()
                .data_directory(data)
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_info, pick_folder, install, finish])
        .run(tauri::generate_context!())
        .expect("error while starting Term Pro Setup");
}
