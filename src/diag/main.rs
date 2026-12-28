// Term Pro - Diagnostics: connects to a TCP server or a serial device and
// sends a fixed string, or randomly generated parser test messages, on a timer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../appearance.rs"]
mod appearance;
#[path = "../install.rs"]
mod install;
#[path = "../startup.rs"]
mod startup;
#[path = "../update.rs"]
mod update;
#[path = "../ctl.rs"]
#[allow(dead_code)]
mod ctl;
mod gen;
#[path = "../parser.rs"]
mod parser;
#[path = "../protocol.rs"]
mod protocol;

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

use gen::{Gen, GenCfg, FIXED};
use protocol::{Part, Protocol, Store};

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}
fn settings_path() -> PathBuf {
    exe_dir().join("TermPro.Diagnostics.settings.json")
}
/// WebView2 cache next to the exe (falls back to the default if read-only).
fn data_dir() -> Option<PathBuf> {
    let dir = exe_dir().join("TermPro.Diagnostics.data");
    fs::create_dir_all(&dir).ok()?;
    let probe = dir.join(".write-test");
    fs::write(&probe, b"ok").ok()?;
    let _ = fs::remove_file(probe);
    Some(dir)
}

fn now_ts() -> String {
    chrono::Local::now().format("%H:%M:%S%.3f").to_string()
}

#[derive(Clone, Serialize)]
struct TermMsg {
    kind: &'static str,
    dir: &'static str,
    addr: Option<String>,
    text: String,
    ts: String,
}

#[derive(Deserialize)]
struct SerialCfg {
    port: String,
    baud: u32,
    data_bits: u8,
    parity: String,
    stop_bits: u8,
    handshake: String,
}

#[derive(Serialize)]
struct PortInfo {
    name: String,
    desc: String,
}

enum Link {
    Tcp(TcpStream),
    Serial(Box<dyn serialport::SerialPort>),
}

#[derive(Serialize)]
struct Stats {
    connected: bool,
    connecting: bool,
    link: String,
    link_secs: u64,
    running: bool,
    run_secs: u64,
    next_ms: Option<u64>,
    sent_msgs: u64,
    sent_bytes: u64,
    rx_bytes: u64,
    errors: u64,
    seq: u64,
}

struct Diag {
    app: AppHandle,
    link: Mutex<Option<Link>>,
    link_gen: AtomicU64,
    link_desc: Mutex<String>,
    link_since: Mutex<Option<Instant>>,
    connecting: AtomicBool,
    running: AtomicBool,
    run_gen: AtomicU64,
    run_since: Mutex<Option<Instant>>,
    next_at: Mutex<Option<Instant>>,
    cfg: Mutex<GenCfg>,
    gen: Mutex<Gen>,
    sent_msgs: AtomicU64,
    sent_bytes: AtomicU64,
    rx_bytes: AtomicU64,
    errors: AtomicU64,
    last_ui: Mutex<Option<Instant>>,
}

impl Diag {
    fn new(app: AppHandle) -> Self {
        Diag {
            app,
            link: Mutex::new(None),
            link_gen: AtomicU64::new(0),
            link_desc: Mutex::new(String::new()),
            link_since: Mutex::new(None),
            connecting: AtomicBool::new(false),
            running: AtomicBool::new(false),
            run_gen: AtomicU64::new(0),
            run_since: Mutex::new(None),
            next_at: Mutex::new(None),
            cfg: Mutex::new(GenCfg::default()),
            gen: Mutex::new(Gen { protocols: load_protocols(), ..Gen::new() }),
            sent_msgs: AtomicU64::new(0),
            sent_bytes: AtomicU64::new(0),
            rx_bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            last_ui: Mutex::new(None),
        }
    }

    fn term(&self, kind: &'static str, dir: &'static str, text: &str) {
        let addr = if dir.is_empty() { None } else { Some(self.link_desc.lock().unwrap().clone()) };
        let _ = self.app.emit("term", TermMsg { kind, dir, addr, text: text.to_string(), ts: now_ts() });
    }
    fn info(&self, t: &str) {
        self.term("info", "", t);
    }
    fn good(&self, t: &str) {
        self.term("good", "", t);
    }
    fn bad(&self, t: &str) {
        self.term("bad", "", t);
    }
    fn changed(&self) {
        let _ = self.app.emit("state", ());
    }

    // ------------------------------------------------------------ connection
    fn tcp_connect(self: &Arc<Self>, host: String, port: u16) -> Result<(), String> {
        if self.link.lock().unwrap().is_some() || self.connecting.swap(true, SeqCst) {
            return Err("Already connected \u{2014} disconnect first.".into());
        }
        self.changed();
        let peer = format!("{}:{port}", host.trim());
        self.info(&format!("Connecting to {peer} \u{2026}"));
        let res = (|| -> io::Result<TcpStream> {
            let addrs: Vec<SocketAddr> = (host.trim(), port).to_socket_addrs()?.collect();
            let mut last = io::Error::new(io::ErrorKind::NotFound, "host not found");
            for a in addrs {
                match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
                    Ok(s) => return Ok(s),
                    Err(e) => last = e,
                }
            }
            Err(last)
        })();
        self.connecting.store(false, SeqCst);
        let s = match res {
            Ok(s) => s,
            Err(e) => {
                self.bad(&format!("Could not connect to {peer}: {e}"));
                self.changed();
                return Err(format!("Could not connect to {peer}: {e}"));
            }
        };
        let _ = s.set_nodelay(true);
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let mut rd = s.try_clone().map_err(|e| e.to_string())?;
        let gen = self.link_gen.fetch_add(1, SeqCst) + 1;
        *self.link.lock().unwrap() = Some(Link::Tcp(s));
        *self.link_desc.lock().unwrap() = peer.clone();
        *self.link_since.lock().unwrap() = Some(Instant::now());
        self.good(&format!("Connected to {peer}"));
        let me = self.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match rd.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => me.on_rx(&buf[..n]),
                }
            }
            if me.link_gen.load(SeqCst) == gen {
                me.drop_link("Connection closed by the server.");
            }
        });
        self.changed();
        Ok(())
    }

    fn serial_open(self: &Arc<Self>, cfg: SerialCfg) -> Result<(), String> {
        use serialport::{DataBits, FlowControl, Parity, StopBits};
        if self.link.lock().unwrap().is_some() {
            return Err("Already connected \u{2014} disconnect first.".into());
        }
        let name = cfg.port.trim().to_string();
        if name.is_empty() {
            return Err("Select a COM port (press refresh to rescan).".into());
        }
        if cfg.baud == 0 {
            return Err("Baud rate must be a positive number.".into());
        }
        let db = match cfg.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            _ => DataBits::Eight,
        };
        let par = match cfg.parity.as_str() {
            "Even" => Parity::Even,
            "Odd" => Parity::Odd,
            _ => Parity::None,
        };
        let sb = if cfg.stop_bits == 2 { StopBits::Two } else { StopBits::One };
        let fc = match cfg.handshake.as_str() {
            "RTS/CTS" => FlowControl::Hardware,
            "XON/XOFF" => FlowControl::Software,
            _ => FlowControl::None,
        };
        let port = serialport::new(&name, cfg.baud)
            .data_bits(db)
            .parity(par)
            .stop_bits(sb)
            .flow_control(fc)
            .timeout(Duration::from_millis(200))
            .open()
            .map_err(|e| format!("Could not open {name}: {e}"))?;
        let mut rd = port.try_clone().map_err(|e| format!("Could not open {name}: {e}"))?;
        let gen = self.link_gen.fetch_add(1, SeqCst) + 1;
        *self.link.lock().unwrap() = Some(Link::Serial(port));
        let p = cfg.parity.chars().next().unwrap_or('N');
        let desc = format!("{name} {} {}{p}{}", cfg.baud, cfg.data_bits, cfg.stop_bits);
        *self.link_desc.lock().unwrap() = desc.clone();
        *self.link_since.lock().unwrap() = Some(Instant::now());
        self.good(&format!("Opened {desc}, handshake {}", cfg.handshake));
        let me = self.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while me.link_gen.load(SeqCst) == gen {
                match rd.read(&mut buf) {
                    Ok(0) => {}
                    Ok(n) => me.on_rx(&buf[..n]),
                    Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(e) => {
                        if me.link_gen.load(SeqCst) == gen {
                            me.drop_link(&format!("Serial error: {e}"));
                        }
                        break;
                    }
                }
            }
        });
        self.changed();
        Ok(())
    }

    fn on_rx(&self, b: &[u8]) {
        self.rx_bytes.fetch_add(b.len() as u64, SeqCst);
        // bytes that are not UTF-8 are shown one-to-one (Latin-1)
        let text: String = match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => b.iter().map(|&c| c as char).collect(),
        };
        self.term("rx", "RX", &text);
    }

    /// Closes the link after an error / remote close and stops the timer.
    fn drop_link(&self, why: &str) {
        self.link_gen.fetch_add(1, SeqCst);
        if let Some(Link::Tcp(s)) = self.link.lock().unwrap().take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        *self.link_since.lock().unwrap() = None;
        self.bad(why);
        self.stop_run(Some("Sending stopped: not connected."));
        self.changed();
    }

    fn disconnect(&self) {
        self.stop_run(None);
        self.link_gen.fetch_add(1, SeqCst);
        let had = match self.link.lock().unwrap().take() {
            Some(Link::Tcp(s)) => {
                let _ = s.shutdown(Shutdown::Both);
                true
            }
            Some(Link::Serial(_)) => true,
            None => false,
        };
        *self.link_since.lock().unwrap() = None;
        if had {
            self.bad("Disconnected.");
        }
        self.changed();
    }

    // ------------------------------------------------------------ sending
    fn send_bytes(&self, bytes: &[u8]) -> Result<(), String> {
        let res = {
            let mut g = self.link.lock().unwrap();
            match g.as_mut() {
                None => return Err("Connect to a TCP server or open a COM port first.".into()),
                Some(Link::Tcp(s)) => s.write_all(bytes),
                Some(Link::Serial(p)) => p.write_all(bytes).and_then(|_| p.flush()),
            }
        };
        match res {
            Ok(()) => {
                self.sent_msgs.fetch_add(1, SeqCst);
                self.sent_bytes.fetch_add(bytes.len() as u64, SeqCst);
                self.term("tx", "TX", &String::from_utf8_lossy(bytes));
                Ok(())
            }
            Err(e) => {
                self.errors.fetch_add(1, SeqCst);
                let msg = format!("Send failed: {e}");
                self.drop_link(&msg);
                Err(msg)
            }
        }
    }

    fn send_once(&self, cfg: GenCfg) -> Result<(), String> {
        let msg = self.gen.lock().unwrap().next(&cfg.sanitized())?;
        self.send_bytes(&msg)
    }

    fn start_run(self: &Arc<Self>, cfg: GenCfg) -> Result<(), String> {
        if self.link.lock().unwrap().is_none() {
            return Err("Connect to a TCP server or open a COM port first.".into());
        }
        let cfg = cfg.sanitized();
        let limit = cfg.count;
        let secs = cfg.interval_ms as f64 / 1000.0;
        let what = if cfg.mode == FIXED {
            "the fixed string".to_string()
        } else {
            let p = self.gen.lock().unwrap().protocol(&cfg.mode);
            format!("random {} messages", p.ok_or("That protocol is no longer available. Pick another message type.")?.def.name)
        };
        *self.cfg.lock().unwrap() = cfg;
        let gen = self.run_gen.fetch_add(1, SeqCst) + 1;
        self.running.store(true, SeqCst);
        *self.run_since.lock().unwrap() = Some(Instant::now());
        self.good(&format!(
            "Sending {what} every {secs} s{}",
            if limit > 0 { format!(", {limit} in total") } else { String::new() }
        ));
        let me = self.clone();
        thread::spawn(move || {
            let mut next = Instant::now();
            let mut done: u64 = 0;
            loop {
                if !me.running.load(SeqCst) || me.run_gen.load(SeqCst) != gen {
                    return;
                }
                let cfg = me.cfg.lock().unwrap().clone();
                let msg = me.gen.lock().unwrap().next(&cfg);
                let msg = match msg {
                    Ok(m) => m,
                    Err(e) => {
                        me.stop_run(Some(&format!("Sending stopped: {e}")));
                        return;
                    }
                };
                if me.send_bytes(&msg).is_err() {
                    return; // drop_link already stopped the run
                }
                done += 1;
                if cfg.count > 0 && done >= cfg.count {
                    me.stop_run(Some(&format!("Finished: {done} messages sent.")));
                    return;
                }
                next += Duration::from_millis(cfg.interval_ms);
                let now = Instant::now();
                if next < now {
                    next = now; // fell behind (slow link): don't burst to catch up
                }
                *me.next_at.lock().unwrap() = Some(next);
                while Instant::now() < next {
                    if !me.running.load(SeqCst) || me.run_gen.load(SeqCst) != gen {
                        return;
                    }
                    thread::sleep((next - Instant::now()).min(Duration::from_millis(25)));
                }
            }
        });
        self.changed();
        Ok(())
    }

    fn stop_run(&self, note: Option<&str>) {
        if !self.running.swap(false, SeqCst) {
            return;
        }
        self.run_gen.fetch_add(1, SeqCst);
        *self.run_since.lock().unwrap() = None;
        *self.next_at.lock().unwrap() = None;
        match note {
            Some(n) => self.info(n),
            None => self.info(&format!("Stopped after {} messages.", self.sent_msgs.load(SeqCst))),
        }
        self.changed();
    }

    fn stats(&self) -> Stats {
        *self.last_ui.lock().unwrap() = Some(Instant::now());
        let secs = |m: &Mutex<Option<Instant>>| m.lock().unwrap().map_or(0, |t| t.elapsed().as_secs());
        Stats {
            connected: self.link.lock().unwrap().is_some(),
            connecting: self.connecting.load(SeqCst),
            link: self.link_desc.lock().unwrap().clone(),
            link_secs: secs(&self.link_since),
            running: self.running.load(SeqCst),
            run_secs: secs(&self.run_since),
            next_ms: self
                .next_at
                .lock()
                .unwrap()
                .map(|t| t.saturating_duration_since(Instant::now()).as_millis() as u64),
            sent_msgs: self.sent_msgs.load(SeqCst),
            sent_bytes: self.sent_bytes.load(SeqCst),
            rx_bytes: self.rx_bytes.load(SeqCst),
            errors: self.errors.load(SeqCst),
            seq: self.gen.lock().unwrap().seq,
        }
    }
}

// ---------------------------------------------------------------- commands
type St<'a> = State<'a, Arc<Diag>>;

#[derive(Serialize)]
struct Init {
    version: &'static str,
    /// UI settings (stored as-is; the UI validates them)
    settings: serde_json::Value,
    /// Term Pro's appearance, so both apps look the same
    appearance: serde_json::Value,
    ports: Vec<PortInfo>,
    protocols: Vec<ProtocolInfo>,
    settings_path: String,
    /// true when this copy was installed by TermPro-Setup.exe
    installed: bool,
}

fn read_json(p: PathBuf) -> serde_json::Value {
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn list_ports_impl() -> Vec<PortInfo> {
    let mut v: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let desc = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => u.product.unwrap_or_else(|| "USB serial".into()),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                serialport::SerialPortType::PciPort => "PCI".into(),
                serialport::SerialPortType::Unknown => String::new(),
            };
            PortInfo { name: p.port_name, desc }
        })
        .collect();
    let key = |n: &str| n.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().unwrap_or(0);
    v.sort_by(|a, b| key(&a.name).cmp(&key(&b.name)).then(a.name.cmp(&b.name)));
    v
}

/// A message type in the list, and which settings it uses.
#[derive(Serialize)]
struct ProtocolInfo {
    id: String,
    name: String,
    ending: String,
    uses: Vec<String>,
    no_read: bool,
    fedex: bool,
}

/// Next to a Term Pro that has been started: the protocols switched on there.
/// On its own: everything that comes with the app.
fn load_protocols() -> Vec<Arc<Protocol>> {
    let dir = exe_dir().join(protocol::FOLDER);
    let list = if dir.is_dir() {
        let tp = read_json(exe_dir().join("TermPro.settings.json"));
        let off: Vec<&str> = tp
            .get("protocols_off")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        Store::open(dir).list().into_iter().filter(|p| !off.contains(&p.def.id.as_str())).collect()
    } else {
        protocol::included().into_iter().map(Arc::new).collect::<Vec<_>>()
    };
    list.into_iter().filter(|p| p.def.generate.is_some()).collect()
}

fn protocol_infos(d: &Diag) -> Vec<ProtocolInfo> {
    let g = d.gen.lock().unwrap();
    g.protocols
        .iter()
        .map(|p| {
            let def = p.def.generate.as_ref();
            let fedex = p.is_fedex();
            let uses = if fedex {
                ["length", "width", "height", "weight", "barcode"].map(String::from).to_vec()
            } else {
                p.template
                    .iter()
                    .filter_map(|t| match t {
                        Part::Num(n, ..) => Some(n.clone()),
                        Part::Barcode => Some("barcode".into()),
                        _ => None,
                    })
                    .collect()
            };
            ProtocolInfo {
                id: p.def.id.clone(),
                name: p.def.name.clone(),
                ending: def.map_or(String::new(), |g| g.ending.clone()),
                uses,
                no_read: fedex || def.map_or(false, |g| !g.no_read.is_empty()),
                fedex,
            }
        })
        .collect()
}

/// Reads the protocols again, so changes made in Term Pro show up.
#[tauri::command]
async fn get_protocols(st: St<'_>) -> Result<Vec<ProtocolInfo>, String> {
    let list = load_protocols();
    st.gen.lock().unwrap().protocols = list;
    Ok(protocol_infos(&st))
}

#[tauri::command]
async fn get_init(st: St<'_>) -> Result<Init, String> {
    let tp = read_json(exe_dir().join("TermPro.settings.json"));
    let mut appearance = serde_json::Map::new();
    for k in ["font_family", "font_size", "ts_color"] {
        if let Some(v) = tp.get(k) {
            appearance.insert(k.into(), v.clone());
        }
    }
    Ok(Init {
        version: env!("CARGO_PKG_VERSION"),
        settings: read_json(settings_path()),
        appearance: serde_json::Value::Object(appearance),
        ports: list_ports_impl(),
        protocols: protocol_infos(&st),
        settings_path: settings_path().display().to_string(),
        installed: install::is_this_copy(),
    })
}

#[tauri::command]
async fn save_settings(settings: serde_json::Value) -> Result<(), String> {
    if !settings.is_object() {
        return Err("bad settings".into());
    }
    let s = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(settings_path(), s).map_err(|e| e.to_string())
}

#[tauri::command]
async fn check_update() -> Result<Option<update::Release>, String> {
    tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_link(which: String) -> Result<(), String> {
    appearance::open_link(&which)
}

#[tauri::command]
async fn list_ports() -> Result<Vec<PortInfo>, String> {
    Ok(list_ports_impl())
}

#[tauri::command]
async fn tcp_connect(st: St<'_>, host: String, port: u16) -> Result<(), String> {
    if port == 0 {
        return Err("Port must be a number between 1 and 65535.".into());
    }
    let d = st.inner().clone();
    tauri::async_runtime::spawn_blocking(move || d.tcp_connect(host, port)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn serial_open(st: St<'_>, cfg: SerialCfg) -> Result<(), String> {
    let d = st.inner().clone();
    tauri::async_runtime::spawn_blocking(move || d.serial_open(cfg)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn disconnect(st: St<'_>) -> Result<(), String> {
    st.disconnect();
    Ok(())
}

#[tauri::command]
async fn send_once(st: St<'_>, cfg: GenCfg) -> Result<(), String> {
    st.send_once(cfg)
}

#[tauri::command]
async fn start(st: St<'_>, cfg: GenCfg) -> Result<(), String> {
    st.inner().start_run(cfg)
}

/// Settings changed while running: the next message uses them.
#[tauri::command]
async fn update_cfg(st: St<'_>, cfg: GenCfg) -> Result<(), String> {
    *st.cfg.lock().unwrap() = cfg.sanitized();
    Ok(())
}

#[tauri::command]
async fn stop(st: St<'_>) -> Result<(), String> {
    st.stop_run(None);
    Ok(())
}

/// A sample of what will be sent (does not advance the message number).
#[tauri::command]
async fn preview(st: St<'_>, cfg: GenCfg) -> Result<String, String> {
    let mut g = st.gen.lock().unwrap();
    let seq = g.seq;
    let msg = g.next(&cfg.sanitized());
    g.seq = seq;
    Ok(String::from_utf8_lossy(&msg?).into_owned())
}

#[tauri::command]
async fn reset_counters(st: St<'_>) -> Result<(), String> {
    st.sent_msgs.store(0, SeqCst);
    st.sent_bytes.store(0, SeqCst);
    st.rx_bytes.store(0, SeqCst);
    st.errors.store(0, SeqCst);
    st.gen.lock().unwrap().seq = 1;
    Ok(())
}

#[tauri::command]
async fn stats(st: St<'_>) -> Result<Stats, String> {
    Ok(st.stats())
}

fn main() {
    startup::pause_if_restarted();
    let app = tauri::Builder::default()
        .setup(|app| {
            let d = Arc::new(Diag::new(app.handle().clone()));
            app.manage(d.clone());
            startup::watch(app.handle().clone(), "Term Pro - Diagnostics", move || {
                d.last_ui.lock().unwrap().map_or(false, |t| t.elapsed().as_secs() < 4)
            });
            // Diagnostics has its own theme (Dark Orange unless changed in its Settings tab)
            let theme = read_json(settings_path()).get("theme").and_then(|v| v.as_str()).filter(|t| appearance::THEMES.contains(t)).unwrap_or("orange").to_string();
            let bg = appearance::window_bg(&theme);
            let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("diag/index.html".into()))
                .title("Term Pro - Diagnostics")
                .icon(tauri::image::Image::from_bytes(include_bytes!("../../icons/diag.ico"))?)?
                .inner_size(1240.0, 800.0)
                .min_inner_size(980.0, 620.0)
                .decorations(false)
                .shadow(true)
                .background_color(bg)
                .visible(false)
                .center();
            if let Some(dir) = data_dir() {
                b = b.data_directory(dir);
            }
            b.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_init,
            get_protocols,
            save_settings,
            list_ports,
            open_link,
            check_update,
            tcp_connect,
            serial_open,
            disconnect,
            send_once,
            start,
            update_cfg,
            stop,
            preview,
            reset_counters,
            stats,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Term Pro - Diagnostics");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            handle.state::<Arc<Diag>>().disconnect();
        }
    });
}
