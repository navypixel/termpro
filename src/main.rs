// Term Pro v1 - portable TCP & serial terminal with a protocol-based parser.
// Rust + Tauri 2 (WebView2). One exe; settings live next to it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod ctl;
mod engine;
mod install;
mod parser;
mod protocol;
mod settings;
mod simxml;
mod startup;
mod update;
mod webview;

use std::os::windows::process::CommandExt;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

use serde::Serialize;
use tauri::{Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

use engine::{Core, PortInfo, ProtocolsView, Record, SerialCfg, Stats};
use settings::{Settings, CREATE_NO_WINDOW};

type St<'a> = State<'a, Arc<Core>>;

#[derive(Serialize)]
struct Init {
    version: &'static str,
    settings: Settings,
    mica: bool,
    ips: Vec<String>,
    ports: Vec<PortInfo>,
    records: Vec<Record>,
    protocols: ProtocolsView,
    settings_path: String,
    /// true when this copy was installed by TermPro-Setup.exe
    installed: bool,
}

#[tauri::command]
async fn get_init(st: St<'_>) -> Result<Init, String> {
    // on its own line: inside Init { .. } the lock would be held until the end,
    // and protocols_view() needs it too
    let settings = st.settings.lock().unwrap().clone();
    Ok(Init {
        version: env!("CARGO_PKG_VERSION"),
        settings,
        mica: st.mica.load(SeqCst),
        ips: engine::list_ips(),
        ports: engine::list_ports(),
        records: st.records(),
        protocols: st.protocols_view(),
        settings_path: Settings::path().display().to_string(),
        installed: install::is_this_copy(),
    })
}

#[tauri::command]
async fn save_settings(st: St<'_>, settings: Settings) -> Result<(), String> {
    st.update_settings(settings);
    Ok(())
}

/// Saves the theme. The window is opaque (the UI paints its own backdrop),
/// so there is no OS effect to apply; returns false = "no Mica".
#[tauri::command]
async fn set_theme(st: St<'_>, theme: String) -> Result<bool, String> {
    let mut s = st.settings.lock().unwrap();
    if appearance::THEMES.contains(&theme.as_str()) {
        s.theme = theme;
    }
    s.save();
    Ok(false)
}

#[tauri::command]
async fn list_ips() -> Result<Vec<String>, String> {
    Ok(engine::list_ips())
}

#[tauri::command]
async fn list_ports() -> Result<Vec<PortInfo>, String> {
    Ok(engine::list_ports())
}

#[tauri::command]
async fn stats(st: St<'_>) -> Result<Stats, String> {
    Ok(st.stats())
}

#[tauri::command]
async fn server_start(st: St<'_>, port: u16) -> Result<(), String> {
    st.inner().server_start(port)
}

#[tauri::command]
async fn server_stop(st: St<'_>) -> Result<(), String> {
    st.server_stop(false);
    Ok(())
}

#[tauri::command]
async fn server_send(st: St<'_>, text: String) -> Result<(), String> {
    st.server_send(&text);
    Ok(())
}

#[tauri::command]
async fn client_connect(st: St<'_>, host: String, port: u16) -> Result<(), String> {
    st.inner().client_connect(host, port)
}

#[tauri::command]
async fn client_disconnect(st: St<'_>) -> Result<(), String> {
    st.client_disconnect();
    Ok(())
}

#[tauri::command]
async fn client_send(st: St<'_>, text: String) -> Result<(), String> {
    st.client_send(&text);
    Ok(())
}

#[tauri::command]
async fn client_ping(st: St<'_>, host: String) -> Result<(), String> {
    st.inner().client_ping(host)
}

#[tauri::command]
async fn serial_open(st: St<'_>, cfg: SerialCfg) -> Result<(), String> {
    st.inner().serial_open(cfg)
}

#[tauri::command]
async fn serial_close(st: St<'_>) -> Result<(), String> {
    st.serial_close(false);
    Ok(())
}

#[tauri::command]
async fn serial_send(st: St<'_>, text: String) -> Result<(), String> {
    st.serial_send(&text);
    Ok(())
}

#[tauri::command]
async fn parser_set_mode(st: St<'_>, mode: String) -> Result<(), String> {
    st.parser_set_mode(&mode)
}

#[tauri::command]
async fn get_protocols(st: St<'_>) -> Result<ProtocolsView, String> {
    Ok(st.protocols_view())
}

#[derive(Serialize)]
struct ImportResult {
    done: Vec<String>,
    failed: Vec<String>,
}

/// Lets the user pick protocol files. Bad ones are refused with the reason.
#[tauri::command]
async fn protocol_import(st: St<'_>) -> Result<ImportResult, String> {
    let files = rfd::FileDialog::new()
        .set_title("Import protocols")
        .add_filter("Term Pro protocol", &[protocol::EXT])
        .pick_files()
        .unwrap_or_default();
    let mut r = ImportResult { done: Vec::new(), failed: Vec::new() };
    for f in files {
        match st.protocol_import(&f) {
            Ok(m) => r.done.push(m),
            Err(e) => r.failed.push(format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    Ok(r)
}

#[tauri::command]
async fn protocol_add(st: St<'_>, id: String) -> Result<String, String> {
    st.protocol_add(&id)
}

#[tauri::command]
async fn protocol_remove(st: St<'_>, id: String) -> Result<String, String> {
    st.protocol_remove(&id)
}

#[tauri::command]
async fn protocol_enable(st: St<'_>, id: String, on: bool) -> Result<(), String> {
    st.protocol_enable(&id, on);
    Ok(())
}

#[tauri::command]
async fn parser_clear(st: St<'_>) -> Result<(), String> {
    st.parser_clear();
    Ok(())
}

#[tauri::command]
async fn export_csv(st: St<'_>, cols: Vec<(String, String)>) -> Result<Option<String>, String> {
    let name = format!("parser_{}.csv", chrono::Local::now().format("%Y-%m-%d_%H%M%S"));
    let Some(path) = rfd::FileDialog::new()
        .set_title("Export parsed records")
        .set_file_name(&name)
        .add_filter("CSV file", &["csv"])
        .add_filter("Text file", &["txt"])
        .save_file()
    else {
        return Ok(None);
    };
    let n = st.export_csv(path.clone(), cols)?;
    Ok(Some(format!("Exported {n} records to {}", path.display())))
}

#[tauri::command]
async fn export_sim_xml(st: St<'_>) -> Result<Option<String>, String> {
    let kind = st.active_protocol().and_then(|p| p.def.sim_xml.clone());
    let Some((kind, xml)) = kind.and_then(|k| simxml::for_kind(&k).map(|x| (k, x))) else {
        return Err("This protocol has no SIM format expression.".into());
    };
    let name = format!("{}_FORMAT.xml", kind.replace('-', "_").to_uppercase());
    let Some(path) = rfd::FileDialog::new()
        .set_title("Save SIM output-format expression")
        .set_file_name(&name)
        .add_filter("SIM format XML", &["xml"])
        .save_file()
    else {
        return Ok(None);
    };
    // SIM imports expect a single-line expression with no BOM
    std::fs::write(&path, xml).map_err(|e| format!("Could not save: {e}"))?;
    Ok(Some(format!("Saved {} \u{2014} import it in SOPAS / the SIM's output-format editor.", path.display())))
}

#[tauri::command]
async fn log_start(st: St<'_>) -> Result<Option<String>, String> {
    let name = format!("termpro_{}.log", chrono::Local::now().format("%Y-%m-%d_%H%M%S"));
    let Some(path) = rfd::FileDialog::new()
        .set_title("Save session log")
        .set_file_name(&name)
        .add_filter("Log file", &["log"])
        .add_filter("Text file", &["txt"])
        .save_file()
    else {
        return Ok(None);
    };
    st.log_start(path).map(Some)
}

#[tauri::command]
async fn log_stop(st: St<'_>) -> Result<(), String> {
    st.log_stop();
    Ok(())
}

#[tauri::command]
async fn webview_open(st: St<'_>) -> Result<String, String> {
    st.webview_open()
}

#[tauri::command]
async fn open_data_folder() -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(settings::exe_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_update() -> Result<Option<update::Release>, String> {
    tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_link(which: String) -> Result<(), String> {
    appearance::open_link(&which)
}

fn core_theme(app: &tauri::App) -> String {
    app.state::<Arc<Core>>().settings.lock().unwrap().theme.clone()
}

fn main() {
    // Installed copies: Windows' Installed apps list runs "TermPro.exe --uninstall"
    if std::env::args().any(|a| a == "--uninstall") {
        install::uninstall();
        return;
    }
    startup::pause_if_restarted();
    let app = tauri::Builder::default()
        .setup(|app| {
            let core = Arc::new(Core::new(app.handle().clone()));
            app.manage(core.clone());
            startup::watch(app.handle().clone(), "Term Pro", move || {
                core.last_ui.lock().unwrap().map_or(false, |t| t.elapsed().as_secs() < 4)
            });
            let bg = appearance::window_bg(&core_theme(app));
            let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Term Pro")
                .inner_size(1280.0, 820.0)
                .min_inner_size(1000.0, 640.0)
                .decorations(false)
                .shadow(true)
                .background_color(bg)
                .visible(false)
                .center();
            if let Some(dir) = settings::portable_data_dir("TermPro.data") {
                b = b.data_directory(dir);
            }
            b.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_init,
            save_settings,
            set_theme,
            list_ips,
            list_ports,
            stats,
            server_start,
            server_stop,
            server_send,
            client_connect,
            client_disconnect,
            client_send,
            client_ping,
            serial_open,
            serial_close,
            serial_send,
            parser_set_mode,
            parser_clear,
            get_protocols,
            protocol_import,
            protocol_add,
            protocol_remove,
            protocol_enable,
            export_csv,
            export_sim_xml,
            log_start,
            log_stop,
            webview_open,
            open_data_folder,
            open_link,
            check_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Term Pro");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<Arc<Core>>().shutdown();
        }
    });
}
