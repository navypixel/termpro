//! Connection engine: TCP server, TCP client, serial port, session log,
//! parser framing and record history. Everything runs on background
//! threads; the UI is told about changes through Tauri events.

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::protocol::{self, Added, Field, LoadError, Protocol, Store};
use crate::settings::{exe_dir, Settings, CREATE_NO_WINDOW};
use crate::webview::WebView;

const MAX_RECORDS: usize = 2000;
/// An STX that has not seen its ETX after this many characters is treated
/// as line noise and dropped, so newline-framed data keeps flowing.
const MAX_PENDING_FRAME: usize = 2048;
const MAX_BUF: usize = 20000;

pub fn now_ts() -> String {
    chrono::Local::now().format("%H:%M:%S%.3f").to_string()
}

#[derive(Clone, Serialize)]
struct TermMsg<'a> {
    which: &'a str,
    kind: &'a str,
    dir: &'a str,
    addr: Option<&'a str>,
    text: &'a str,
    ts: &'a str,
}

#[derive(Clone, Serialize)]
pub struct Record {
    pub id: u64,
    pub ts: String,
    /// id of the protocol that read it
    pub mode: String,
    pub values: HashMap<String, String>,
    pub good: bool,
    pub raw: String,
}

#[derive(Serialize)]
pub struct ConnInfo {
    pub addr: String,
    pub secs: u64,
}

#[derive(Serialize)]
pub struct Stats {
    pub sent: u64,
    pub rx_server: u64,
    pub rx_client: u64,
    pub rx_serial: u64,
    pub server: bool,
    pub server_port: u16,
    pub server_secs: u64,
    pub clients: Vec<ConnInfo>,
    pub client: bool,
    pub connecting: bool,
    pub client_peer: String,
    pub client_secs: u64,
    pub serial: bool,
    pub serial_desc: String,
    pub serial_secs: u64,
    pub total: u64,
    pub good: u64,
    pub records: usize,
    pub log: Option<String>,
    pub web: Option<String>,
}

#[derive(Serialize)]
pub struct ProtocolInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub title: String,
    pub fields: Vec<Field>,
    pub enabled: bool,
    /// comes with the app, so it can always be added again
    pub included: bool,
    /// GOOD READ / NO READ and the read rate
    pub result: bool,
    pub web_view: bool,
    pub sim_xml: bool,
}

/// Everything the Protocols page shows.
#[derive(Serialize)]
pub struct ProtocolsView {
    pub installed: Vec<ProtocolInfo>,
    /// included with the app but not added
    pub available: Vec<ProtocolInfo>,
    pub errors: Vec<LoadError>,
    /// id of the protocol in use, "" when there is none
    pub active: String,
    /// goes up each time the protocol in use changes and the records are cleared
    pub epoch: u64,
}

#[derive(Serialize)]
pub struct PortInfo {
    pub name: String,
    pub desc: String,
}

#[derive(Deserialize)]
pub struct SerialCfg {
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: String,
    pub stop_bits: u8,
    pub handshake: String,
}

struct Conn {
    id: u64,
    addr: String,
    stream: TcpStream,
    since: Instant,
}

/// Streaming UTF-8 decoder: keeps a split multi-byte character for the next
/// read, and maps invalid bytes one-to-one (Latin-1) so fixed-offset
/// telegram fields never shift.
#[derive(Default)]
struct Utf8Dec {
    pend: Vec<u8>,
}

impl Utf8Dec {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.pend.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pend) {
                Ok(s) => {
                    out.push_str(s);
                    self.pend.clear();
                    break;
                }
                Err(e) => {
                    let good = e.valid_up_to();
                    out.push_str(std::str::from_utf8(&self.pend[..good]).unwrap_or(""));
                    match e.error_len() {
                        None => {
                            self.pend.drain(..good);
                            break;
                        }
                        Some(l) => {
                            for &b in &self.pend[good..good + l] {
                                out.push(b as char);
                            }
                            self.pend.drain(..good + l);
                        }
                    }
                }
            }
        }
        out
    }
}

pub fn list_ips() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();
    if let Ok(s) = UdpSocket::bind("0.0.0.0:0") {
        if s.connect("8.8.8.8:65530").is_ok() {
            if let Ok(a) = s.local_addr() {
                ips.push(a.ip().to_string());
            }
        }
    }
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        if let Ok(addrs) = (name.as_str(), 0).to_socket_addrs() {
            for a in addrs {
                if let SocketAddr::V4(v4) = a {
                    let ip = v4.ip().to_string();
                    if !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".into());
    }
    ips
}

pub fn list_ports() -> Vec<PortInfo> {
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

fn connect_any(host: &str, port: u16) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    let mut last = io::Error::new(io::ErrorKind::NotFound, "host not found");
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(6)) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub struct Core {
    app: AppHandle,
    pub settings: Mutex<Settings>,
    protocols: Mutex<Store>,
    /// the protocol the Parser is using
    active: Mutex<Option<Arc<Protocol>>>,
    epoch: AtomicU64,
    pub mica: AtomicBool,
    // TCP server
    srv_running: AtomicBool,
    srv_gen: AtomicU64,
    srv_port: Mutex<u16>,
    srv_since: Mutex<Option<Instant>>,
    conns: Mutex<Vec<Conn>>,
    conn_id: AtomicU64,
    // TCP client
    cli: Mutex<Option<TcpStream>>,
    cli_gen: AtomicU64,
    cli_connecting: AtomicBool,
    cli_peer: Mutex<String>,
    cli_since: Mutex<Option<Instant>>,
    // serial
    ser: Mutex<Option<Box<dyn serialport::SerialPort>>>,
    ser_open: AtomicBool,
    ser_gen: AtomicU64,
    ser_thread: Mutex<Option<JoinHandle<()>>>,
    ser_desc: Mutex<String>,
    ser_since: Mutex<Option<Instant>>,
    // counters
    sent: AtomicU64,
    rx_server: AtomicU64,
    rx_client: AtomicU64,
    rx_serial: AtomicU64,
    // log + parser
    log: Mutex<Option<(BufWriter<File>, String)>>,
    bufs: Mutex<HashMap<&'static str, String>>,
    records: Mutex<VecDeque<Record>>,
    rec_id: AtomicU64,
    total: AtomicU64,
    good: AtomicU64,
    web: Arc<WebView>,
    /// last time the UI polled stats - used by the startup watchdog
    pub last_ui: Mutex<Option<Instant>>,
}

impl Core {
    pub fn new(app: AppHandle) -> Self {
        // Term Pro has run from this folder before, but never with protocols
        // (v1.0.0): keep the parsers it had. New copies start with none.
        let folder = exe_dir().join(protocol::FOLDER);
        let upgrade = !folder.exists() && (Settings::path().exists() || exe_dir().join("TermPro.data").exists());
        let mut store = Store::open(folder);
        store.create_folder();
        if upgrade {
            store.add_all_included();
        }
        let core = Core {
            app,
            settings: Mutex::new(Settings::load()),
            protocols: Mutex::new(store),
            active: Mutex::new(None),
            epoch: AtomicU64::new(0),
            mica: AtomicBool::new(false),
            srv_running: AtomicBool::new(false),
            srv_gen: AtomicU64::new(0),
            srv_port: Mutex::new(0),
            srv_since: Mutex::new(None),
            conns: Mutex::new(Vec::new()),
            conn_id: AtomicU64::new(0),
            cli: Mutex::new(None),
            cli_gen: AtomicU64::new(0),
            cli_connecting: AtomicBool::new(false),
            cli_peer: Mutex::new(String::new()),
            cli_since: Mutex::new(None),
            ser: Mutex::new(None),
            ser_open: AtomicBool::new(false),
            ser_gen: AtomicU64::new(0),
            ser_thread: Mutex::new(None),
            ser_desc: Mutex::new(String::new()),
            ser_since: Mutex::new(None),
            sent: AtomicU64::new(0),
            rx_server: AtomicU64::new(0),
            rx_client: AtomicU64::new(0),
            rx_serial: AtomicU64::new(0),
            log: Mutex::new(None),
            bufs: Mutex::new(HashMap::new()),
            records: Mutex::new(VecDeque::new()),
            rec_id: AtomicU64::new(0),
            total: AtomicU64::new(0),
            good: AtomicU64::new(0),
            web: Arc::new(WebView::new()),
            last_ui: Mutex::new(None),
        };
        core.refresh_active();
        core
    }

    // ------------------------------------------------------------ messages
    fn changed(&self) {
        let _ = self.app.emit("state", ());
    }

    fn term(&self, which: &str, kind: &str, dir: &str, addr: Option<&str>, text: &str) {
        let ts = now_ts();
        let _ = self.app.emit("term", TermMsg { which, kind, dir, addr, text, ts: &ts });
        if let Ok(mut g) = self.log.lock() {
            if let Some((w, _)) = g.as_mut() {
                let mut pre = String::new();
                if !dir.is_empty() {
                    pre.push_str(dir);
                    pre.push(' ');
                }
                if let Some(a) = addr {
                    pre.push_str(a);
                    pre.push(' ');
                }
                let _ = writeln!(w, "[{ts}] [{}] {pre}{}", which.to_uppercase(), crate::ctl::printable(text));
                let _ = w.flush();
            }
        }
    }
    fn info(&self, which: &str, text: &str) {
        self.term(which, "info", "", None, text);
    }
    fn good(&self, which: &str, text: &str) {
        self.term(which, "good", "", None, text);
    }
    fn bad(&self, which: &str, text: &str) {
        self.term(which, "bad", "", None, text);
    }

    /// Bytes to send: the message with <STX>-style tokens expanded, plus the
    /// chosen line ending ("None" adds nothing).
    fn payload(&self, text: &str) -> Vec<u8> {
        let le = self.settings.lock().unwrap().line_ending.clone();
        let mut p = crate::ctl::expand(text);
        p.extend_from_slice(match le.as_str() {
            "CR" => b"\r",
            "LF" => b"\n",
            "CRLF" => b"\r\n",
            _ => b"",
        });
        p
    }

    /// Received text goes to the terminal exactly as it arrived; the UI
    /// decides where lines break (only on CR / LF), like a serial terminal.
    fn on_data(&self, which: &'static str, addr: Option<&str>, text: &str) {
        self.parser_feed(which, text);
        if !text.is_empty() {
            self.term(which, "rx", "RX", addr, text);
        }
    }

    // ------------------------------------------------------------ settings
    pub fn update_settings(&self, new: Settings) {
        let mut s = new.sanitized();
        let mut cur = self.settings.lock().unwrap();
        // these two only change through the protocol commands
        s.parser_mode = cur.parser_mode.clone();
        s.protocols_off = cur.protocols_off.clone();
        s.save();
        *cur = s;
    }

    // ------------------------------------------------------------ TCP server
    pub fn server_start(self: &Arc<Self>, port: u16) -> Result<(), String> {
        if port == 0 {
            return Err("Port must be a number between 1 and 65535.".into());
        }
        if self.srv_running.load(SeqCst) {
            return Err("The server is already running.".into());
        }
        let l = TcpListener::bind(("0.0.0.0", port))
            .map_err(|e| format!("Could not start the server on port {port}: {e}"))?;
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let gen = self.srv_gen.fetch_add(1, SeqCst) + 1;
        self.srv_running.store(true, SeqCst);
        *self.srv_port.lock().unwrap() = port;
        *self.srv_since.lock().unwrap() = Some(Instant::now());
        {
            let mut s = self.settings.lock().unwrap();
            s.server_port = port.to_string();
            s.save();
        }
        let ip = list_ips().into_iter().next().unwrap_or_else(|| "127.0.0.1".into());
        self.good(
            "server",
            &format!("Server listening on all interfaces, port {port} \u{2014} connect from other devices using {ip}:{port}"),
        );
        let me = self.clone();
        thread::spawn(move || {
            while me.srv_running.load(SeqCst) && me.srv_gen.load(SeqCst) == gen {
                match l.accept() {
                    Ok((s, a)) => me.server_add(s, a.to_string(), gen),
                    Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(40)),
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            }
        });
        self.changed();
        Ok(())
    }

    fn server_add(self: &Arc<Self>, s: TcpStream, addr: String, gen: u64) {
        let _ = s.set_nonblocking(false);
        let _ = s.set_nodelay(true);
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let mut rd = match s.try_clone() {
            Ok(r) => r,
            Err(_) => return,
        };
        let id = self.conn_id.fetch_add(1, SeqCst) + 1;
        self.conns.lock().unwrap().push(Conn { id, addr: addr.clone(), stream: s, since: Instant::now() });
        self.good("server", &format!("Client connected: {addr}"));
        self.changed();
        let me = self.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut dec = Utf8Dec::default();
            loop {
                match rd.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        me.rx_server.fetch_add(n as u64, SeqCst);
                        let t = dec.push(&buf[..n]);
                        me.on_data("server", Some(&addr), &t);
                    }
                }
            }
            let removed = {
                let mut c = me.conns.lock().unwrap();
                let before = c.len();
                c.retain(|x| x.id != id);
                before != c.len()
            };
            if removed && me.srv_running.load(SeqCst) && me.srv_gen.load(SeqCst) == gen {
                me.bad("server", &format!("Client disconnected: {addr}"));
            }
            me.changed();
        });
    }

    pub fn server_stop(&self, quiet: bool) {
        if !self.srv_running.swap(false, SeqCst) {
            return;
        }
        self.srv_gen.fetch_add(1, SeqCst);
        let conns: Vec<Conn> = self.conns.lock().unwrap().drain(..).collect();
        for c in conns {
            let _ = c.stream.shutdown(Shutdown::Both);
        }
        *self.srv_since.lock().unwrap() = None;
        if !quiet {
            self.bad("server", "Server stopped.");
        }
        self.changed();
    }

    pub fn server_send(&self, text: &str) {
        if !self.srv_running.load(SeqCst) {
            self.bad("server", "Start the server before sending.");
            return;
        }
        let payload = self.payload(text);
        let sent = {
            let conns = self.conns.lock().unwrap();
            if conns.is_empty() {
                None
            } else {
                let mut n = 0;
                for c in conns.iter() {
                    if (&c.stream).write_all(&payload).is_ok() {
                        n += 1;
                        self.sent.fetch_add(payload.len() as u64, SeqCst);
                    }
                }
                Some(n)
            }
        };
        match sent {
            None => self.bad("server", "No clients connected \u{2014} nothing sent."),
            Some(n) => {
                let to = format!("\u{2192} {n} client{}", if n == 1 { "" } else { "s" });
                self.term("server", "tx", "TX", Some(&to), &String::from_utf8_lossy(&payload));
            }
        }
    }

    // ------------------------------------------------------------ TCP client
    pub fn client_connect(self: &Arc<Self>, host: String, port: u16) -> Result<(), String> {
        let host = host.trim().to_string();
        if host.is_empty() {
            return Err("Enter a server IP address or host name.".into());
        }
        if port == 0 {
            return Err("Port must be a number between 1 and 65535.".into());
        }
        if self.cli.lock().unwrap().is_some() || self.cli_connecting.load(SeqCst) {
            return Err("Already connected \u{2014} disconnect first.".into());
        }
        let gen = self.cli_gen.fetch_add(1, SeqCst) + 1;
        self.cli_connecting.store(true, SeqCst);
        *self.cli_peer.lock().unwrap() = format!("{host}:{port}");
        self.info("client", &format!("Connecting to {host}:{port} \u{2026}"));
        self.changed();
        let me = self.clone();
        thread::spawn(move || {
            let res = connect_any(&host, port);
            if me.cli_gen.load(SeqCst) != gen {
                if let Ok(s) = res {
                    let _ = s.shutdown(Shutdown::Both);
                }
                me.changed();
                return;
            }
            me.cli_connecting.store(false, SeqCst);
            let s = match res {
                Ok(s) => s,
                Err(e) => {
                    me.bad("client", &format!("Connection failed: {e}"));
                    me.info("client", "Tip: check the IP, port and any firewall.");
                    me.changed();
                    return;
                }
            };
            let _ = s.set_nodelay(true);
            let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
            let mut rd = match s.try_clone() {
                Ok(r) => r,
                Err(e) => {
                    me.bad("client", &format!("Connection failed: {e}"));
                    me.changed();
                    return;
                }
            };
            let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_else(|_| format!("{host}:{port}"));
            *me.cli.lock().unwrap() = Some(s);
            *me.cli_peer.lock().unwrap() = peer.clone();
            *me.cli_since.lock().unwrap() = Some(Instant::now());
            {
                let mut st = me.settings.lock().unwrap();
                st.client_host = host.clone();
                st.client_port = port.to_string();
                st.save();
            }
            me.good("client", &format!("Connected to {peer}"));
            me.changed();

            let mut buf = [0u8; 8192];
            let mut dec = Utf8Dec::default();
            loop {
                match rd.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        me.rx_client.fetch_add(n as u64, SeqCst);
                        let t = dec.push(&buf[..n]);
                        me.on_data("client", None, &t);
                    }
                }
            }
            let mine = {
                let mut c = me.cli.lock().unwrap();
                if me.cli_gen.load(SeqCst) == gen && c.is_some() {
                    *c = None;
                    true
                } else {
                    false
                }
            };
            if mine {
                *me.cli_since.lock().unwrap() = None;
                me.bad("client", "Connection closed by the remote host.");
            }
            me.changed();
        });
        Ok(())
    }

    pub fn client_disconnect(&self) {
        self.cli_gen.fetch_add(1, SeqCst);
        let was_connecting = self.cli_connecting.swap(false, SeqCst);
        let taken = self.cli.lock().unwrap().take();
        *self.cli_since.lock().unwrap() = None;
        if let Some(s) = taken {
            let _ = s.shutdown(Shutdown::Both);
            self.bad("client", "Disconnected.");
        } else if was_connecting {
            self.info("client", "Connection attempt cancelled.");
        }
        self.changed();
    }

    pub fn client_send(&self, text: &str) {
        let payload = self.payload(text);
        let res = {
            let g = self.cli.lock().unwrap();
            g.as_ref().map(|s| {
                let mut w: &TcpStream = s;
                w.write_all(&payload)
            })
        };
        match res {
            None => self.bad("client", "Connect to a server before sending."),
            Some(Ok(())) => {
                self.sent.fetch_add(payload.len() as u64, SeqCst);
                self.term("client", "tx", "TX", None, &String::from_utf8_lossy(&payload));
            }
            Some(Err(e)) => self.bad("client", &format!("Send failed: {e}")),
        }
    }

    pub fn client_ping(self: &Arc<Self>, host: String) -> Result<(), String> {
        let host = host.trim().to_string();
        let valid = !host.is_empty()
            && !host.starts_with('-')
            && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:_".contains(c));
        if !valid {
            return Err("Enter a valid IP address or host name to ping.".into());
        }
        self.info("client", &format!("Pinging {host} \u{2026}"));
        let me = self.clone();
        thread::spawn(move || {
            let out = Command::new("ping")
                .args(["-n", "2", "-w", "4000", &host])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            match out {
                Ok(o) => {
                    let text = String::from_utf8_lossy(&o.stdout).to_string();
                    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        if line.starts_with("Pinging") {
                            continue;
                        }
                        let kind = if line.starts_with("Reply from") && !line.contains("unreachable") {
                            "good"
                        } else if line.contains("timed out") || line.contains("unreachable") || line.contains("could not find") {
                            "bad"
                        } else {
                            "info"
                        };
                        me.term("client", kind, "", None, &format!("    {line}"));
                    }
                }
                Err(e) => me.bad("client", &format!("Ping error: {e}")),
            }
        });
        Ok(())
    }

    // ------------------------------------------------------------ serial
    pub fn serial_open(self: &Arc<Self>, cfg: SerialCfg) -> Result<(), String> {
        use serialport::{DataBits, FlowControl, Parity, StopBits};
        if self.ser_open.load(SeqCst) {
            return Err("A port is already open \u{2014} close it first.".into());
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
        let gen = self.ser_gen.fetch_add(1, SeqCst) + 1;
        *self.ser.lock().unwrap() = Some(port);
        self.ser_open.store(true, SeqCst);
        let p = cfg.parity.chars().next().unwrap_or('N');
        let desc = format!("{name} @ {} baud, {}{p}{}, handshake {}", cfg.baud, cfg.data_bits, cfg.stop_bits, cfg.handshake);
        *self.ser_desc.lock().unwrap() = desc.clone();
        *self.ser_since.lock().unwrap() = Some(Instant::now());
        {
            let mut s = self.settings.lock().unwrap();
            s.serial_port = name.clone();
            s.baud = cfg.baud.to_string();
            s.data_bits = cfg.data_bits.to_string();
            s.parity = cfg.parity.clone();
            s.stop_bits = cfg.stop_bits.to_string();
            s.handshake = cfg.handshake.clone();
            s.save();
        }
        self.good("serial", &format!("Opened {desc}"));
        let me = self.clone();
        let h = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut dec = Utf8Dec::default();
            while me.ser_open.load(SeqCst) && me.ser_gen.load(SeqCst) == gen {
                match rd.read(&mut buf) {
                    Ok(0) => {}
                    Ok(n) => {
                        me.rx_serial.fetch_add(n as u64, SeqCst);
                        let t = dec.push(&buf[..n]);
                        me.on_data("serial", None, &t);
                    }
                    Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(e) => {
                        if me.ser_gen.load(SeqCst) == gen && me.ser_open.swap(false, SeqCst) {
                            me.bad("serial", &format!("Serial error: {e}"));
                            *me.ser.lock().unwrap() = None;
                            *me.ser_since.lock().unwrap() = None;
                            let _ = me.ser_thread.lock().unwrap().take(); // detach ourselves
                            me.bad("serial", "Port closed.");
                            me.changed();
                        }
                        break;
                    }
                }
            }
        });
        *self.ser_thread.lock().unwrap() = Some(h);
        self.changed();
        Ok(())
    }

    pub fn serial_close(&self, quiet: bool) {
        if !self.ser_open.swap(false, SeqCst) {
            return;
        }
        self.ser_gen.fetch_add(1, SeqCst);
        let h = self.ser_thread.lock().unwrap().take();
        if let Some(h) = h {
            let _ = h.join(); // reader exits within its 200 ms timeout
        }
        *self.ser.lock().unwrap() = None;
        *self.ser_since.lock().unwrap() = None;
        if !quiet {
            self.bad("serial", "Port closed.");
        }
        self.changed();
    }

    pub fn serial_send(&self, text: &str) {
        let payload = self.payload(text);
        let res = {
            let mut g = self.ser.lock().unwrap();
            g.as_mut().map(|p| p.write_all(&payload).and_then(|_| p.flush()))
        };
        match res {
            None => self.bad("serial", "Open a COM port before sending."),
            Some(Ok(())) => {
                self.sent.fetch_add(payload.len() as u64, SeqCst);
                self.term("serial", "tx", "TX", None, &String::from_utf8_lossy(&payload));
            }
            Some(Err(e)) => self.bad("serial", &format!("Send failed: {e}")),
        }
    }

    // ------------------------------------------------------------ parser
    fn parser_feed(&self, which: &'static str, text: &str) {
        if self.active.lock().unwrap().is_none() {
            return;
        }
        let raw = text.replace("<STX>", "\u{2}").replace("<ETX>", "\u{3}");
        let mut frames: Vec<String> = Vec::new();
        {
            let mut bufs = self.bufs.lock().unwrap();
            let buf = bufs.entry(which).or_default();
            buf.push_str(&raw);
            loop {
                let stx = buf.find('\u{2}');
                let nl = buf.find('\n');
                match (stx, nl) {
                    (Some(s), n) if n.map_or(true, |n| s < n) => match buf[s + 1..].find('\u{3}') {
                        Some(rel) => {
                            let e = s + 1 + rel;
                            frames.push(buf[s + 1..e].to_string());
                            buf.drain(..=e);
                        }
                        None => {
                            if buf.len() - s > MAX_PENDING_FRAME {
                                buf.drain(..=s); // runaway STX: drop it, keep the data
                                continue;
                            }
                            buf.drain(..s);
                            break;
                        }
                    },
                    (_, Some(n)) => {
                        let line = buf[..n].trim_matches(|c| c == '\r' || c == ' ').to_string();
                        buf.drain(..=n);
                        if !line.is_empty() {
                            frames.push(line);
                        }
                    }
                    _ => break, // (None, None); (Some, None) is covered by the guard above
                }
            }
            if buf.len() > MAX_BUF {
                let cut = buf.len() - MAX_BUF;
                let cut = (cut..buf.len()).find(|&i| buf.is_char_boundary(i)).unwrap_or(buf.len());
                buf.drain(..cut);
            }
        }
        for f in frames {
            self.parse_frame(&f);
        }
    }

    fn parse_frame(&self, body: &str) {
        let Some(proto) = self.active.lock().unwrap().clone() else { return };
        let Some(p) = proto.parse(body) else { return };
        let rec = Record {
            id: self.rec_id.fetch_add(1, SeqCst) + 1,
            ts: now_ts(),
            mode: proto.def.id.clone(),
            values: p.values,
            good: p.good,
            raw: body.to_string(),
        };
        {
            let mut r = self.records.lock().unwrap();
            r.push_back(rec.clone());
            while r.len() > MAX_RECORDS {
                r.pop_front();
            }
        }
        self.total.fetch_add(1, SeqCst);
        if rec.good && proto.has_result() {
            self.good.fetch_add(1, SeqCst);
        }
        let _ = self.app.emit("record", &rec);
        if proto.is_fedex() && self.web.is_running() {
            let v = |k: &str| rec.values.get(k).cloned().unwrap_or_default();
            let j = serde_json::json!({
                "type": "SE", "ts": rec.ts,
                "facility": v("facility"), "system": v("system"), "package": v("package"),
                "length": v("length"), "width": v("width"), "height": v("height"), "weight": v("weight"),
                "bc1": v("bc1"), "bc2": v("bc2"), "bc3": v("bc3"),
                "good": rec.good, "raw": rec.raw,
            });
            self.web.broadcast(&j.to_string());
        }
    }

    pub fn records(&self) -> Vec<Record> {
        self.records.lock().unwrap().iter().cloned().collect()
    }

    pub fn parser_clear(&self) {
        self.records.lock().unwrap().clear();
        self.bufs.lock().unwrap().clear();
        self.total.store(0, SeqCst);
        self.good.store(0, SeqCst);
        self.changed();
    }

    pub fn parser_set_mode(&self, id: &str) -> Result<(), String> {
        {
            let mut s = self.settings.lock().unwrap();
            if self.protocols.lock().unwrap().get(id).is_none() || s.protocols_off.iter().any(|x| x == id) {
                return Err("That protocol is not installed or is switched off.".into());
            }
            s.parser_mode = id.to_string();
            s.save();
        }
        self.refresh_active();
        Ok(())
    }

    pub fn active_protocol(&self) -> Option<Arc<Protocol>> {
        self.active.lock().unwrap().clone()
    }

    // ------------------------------------------------------------ protocols
    /// Works out which protocol the Parser should use after a change: the
    /// chosen one, else the first that is switched on. Clears old records
    /// when it is a different one (or a new version of the same one).
    fn refresh_active(&self) {
        let new = {
            let mut s = self.settings.lock().unwrap();
            let on: Vec<Arc<Protocol>> = self
                .protocols
                .lock()
                .unwrap()
                .list()
                .into_iter()
                .filter(|p| !s.protocols_off.contains(&p.def.id))
                .collect();
            let new = on.iter().find(|p| p.def.id == s.parser_mode).or(on.first()).cloned();
            let id = new.as_ref().map_or(String::new(), |p| p.def.id.clone());
            if s.parser_mode != id {
                s.parser_mode = id;
                s.save();
            }
            new
        };
        let changed = {
            let mut a = self.active.lock().unwrap();
            let same = match (a.as_ref(), new.as_ref()) {
                (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                (None, None) => true,
                _ => false,
            };
            *a = new;
            !same
        };
        if changed {
            self.epoch.fetch_add(1, SeqCst);
            self.parser_clear();
        }
    }

    pub fn protocols_view(&self) -> ProtocolsView {
        let off = self.settings.lock().unwrap().protocols_off.clone();
        let included = protocol::included();
        let info = |p: &Protocol| ProtocolInfo {
            id: p.def.id.clone(),
            name: p.def.name.clone(),
            version: p.def.version.clone(),
            author: p.def.author.clone(),
            description: p.def.description.clone(),
            title: p.def.title.clone(),
            fields: p.def.fields.clone(),
            enabled: !off.contains(&p.def.id),
            included: included.iter().any(|i| i.def.id == p.def.id),
            result: p.has_result(),
            web_view: p.is_fedex(),
            sim_xml: p.def.sim_xml.is_some(),
        };
        let (installed, errors) = {
            let st = self.protocols.lock().unwrap();
            (st.list(), st.errors.clone())
        };
        ProtocolsView {
            available: included.iter().filter(|p| !installed.iter().any(|i| i.def.id == p.def.id)).map(&info).collect(),
            installed: installed.iter().map(|p| info(p)).collect(),
            errors,
            epoch: self.epoch.load(SeqCst),
            active: self.active_protocol().map_or(String::new(), |p| p.def.id.clone()),
        }
    }

    fn protocol_added(&self, a: Added) -> String {
        {
            let mut s = self.settings.lock().unwrap();
            if s.protocols_off.contains(&a.id) {
                s.protocols_off.retain(|x| *x != a.id);
                s.save();
            }
        }
        self.refresh_active();
        let mut msg = match &a.replaced {
            Some(old) => format!("{} updated from {old} to {}.", a.name, a.version),
            None => format!("{} added.", a.name),
        };
        if !a.saved {
            msg += " This folder is read-only, so it is kept only until Term Pro closes.";
        }
        msg
    }

    pub fn protocol_add(&self, id: &str) -> Result<String, String> {
        let a = self.protocols.lock().unwrap().add_included(id)?;
        Ok(self.protocol_added(a))
    }

    pub fn protocol_import(&self, path: &std::path::Path) -> Result<String, String> {
        let a = self.protocols.lock().unwrap().add_file(path)?;
        Ok(self.protocol_added(a))
    }

    pub fn protocol_remove(&self, id: &str) -> Result<String, String> {
        let name = self.protocols.lock().unwrap().remove(id)?;
        {
            let mut s = self.settings.lock().unwrap();
            s.protocols_off.retain(|x| x != id);
            s.save();
        }
        self.refresh_active();
        Ok(format!("{name} removed."))
    }

    pub fn protocol_enable(&self, id: &str, on: bool) {
        {
            let mut s = self.settings.lock().unwrap();
            s.protocols_off.retain(|x| x != id);
            if !on {
                s.protocols_off.push(id.to_string());
            }
            s.save();
        }
        self.refresh_active();
    }

    pub fn export_csv(&self, path: PathBuf, cols: Vec<(String, String)>) -> Result<usize, String> {
        let recs = self.records();
        let result = self.active_protocol().map_or(false, |p| p.has_result());
        let cell = |s: &str| {
            let s = if s.starts_with(['=', '+', '@']) { format!("'{s}") } else { s.to_string() };
            format!("\"{}\"", s.replace('"', "\"\""))
        };
        let mut out = String::from("\u{feff}");
        let mut head = vec![cell("Time")];
        head.extend(cols.iter().map(|(_, h)| cell(h)));
        if result {
            head.push(cell("Result"));
        }
        out.push_str(&head.join(","));
        out.push_str("\r\n");
        for r in &recs {
            let mut row = vec![cell(&r.ts)];
            row.extend(cols.iter().map(|(id, _)| cell(r.values.get(id).map(String::as_str).unwrap_or(""))));
            if result {
                row.push(cell(if r.good { "GOOD READ" } else { "NO READ" }));
            }
            out.push_str(&row.join(","));
            out.push_str("\r\n");
        }
        std::fs::write(&path, out).map_err(|e| format!("Could not export: {e}"))?;
        Ok(recs.len())
    }

    // ------------------------------------------------------------ log
    pub fn log_start(&self, path: PathBuf) -> Result<String, String> {
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("Could not open log file: {e}"))?;
        let mut w = BufWriter::new(f);
        let _ = writeln!(
            w,
            "# Term Pro v{} log started {}",
            env!("CARGO_PKG_VERSION"),
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
        let _ = w.flush();
        let p = path.display().to_string();
        let old = self.log.lock().unwrap().replace((w, p.clone()));
        drop(old);
        for which in ["server", "client", "serial"] {
            self.good(which, &format!("Logging to {p}"));
        }
        self.changed();
        Ok(p)
    }

    pub fn log_stop(&self) {
        let taken = self.log.lock().unwrap().take();
        let Some((mut w, _)) = taken else { return };
        let _ = writeln!(w, "# log stopped {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        let _ = w.flush();
        drop(w);
        for which in ["server", "client", "serial"] {
            self.info(which, "Logging stopped.");
        }
        self.changed();
    }

    // ------------------------------------------------------------ web view
    pub fn webview_open(&self) -> Result<String, String> {
        let port = self.settings.lock().unwrap().webview_port;
        let was = self.web.is_running();
        let url = self.web.start(port)?;
        if !was {
            self.good("server", &format!("Web view running at {url}  (FedEx SE messages)"));
        }
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        self.changed();
        Ok(url)
    }

    // ------------------------------------------------------------ stats
    pub fn stats(&self) -> Stats {
        *self.last_ui.lock().unwrap() = Some(Instant::now());
        let secs = |m: &Mutex<Option<Instant>>| m.lock().unwrap().map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let clients = self
            .conns
            .lock()
            .unwrap()
            .iter()
            .map(|c| ConnInfo { addr: c.addr.clone(), secs: c.since.elapsed().as_secs() })
            .collect();
        Stats {
            sent: self.sent.load(SeqCst),
            rx_server: self.rx_server.load(SeqCst),
            rx_client: self.rx_client.load(SeqCst),
            rx_serial: self.rx_serial.load(SeqCst),
            server: self.srv_running.load(SeqCst),
            server_port: *self.srv_port.lock().unwrap(),
            server_secs: secs(&self.srv_since),
            clients,
            client: self.cli.lock().unwrap().is_some(),
            connecting: self.cli_connecting.load(SeqCst),
            client_peer: self.cli_peer.lock().unwrap().clone(),
            client_secs: secs(&self.cli_since),
            serial: self.ser_open.load(SeqCst),
            serial_desc: self.ser_desc.lock().unwrap().clone(),
            serial_secs: secs(&self.ser_since),
            total: self.total.load(SeqCst),
            good: self.good.load(SeqCst),
            records: self.records.lock().unwrap().len(),
            log: self.log.lock().unwrap().as_ref().map(|(_, p)| p.clone()),
            web: self.web.url(),
        }
    }

    pub fn shutdown(&self) {
        self.server_stop(true);
        self.client_disconnect();
        self.serial_close(true);
        self.log_stop();
        self.settings.lock().unwrap().save();
    }
}
