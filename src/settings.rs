//! Portable settings: one JSON file next to the exe. Every value is
//! sanitised on load, so a hand-edited file can never stop the app starting.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use crate::appearance::{ACCENTS, THEMES};
use crate::protocol::legacy_id;
const LINE_ENDINGS: [&str; 4] = ["None", "CR", "LF", "CRLF"];
const SPECIAL_CHARS: [&str; 5] = ["names", "dots", "hex", "dec", "text"];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    pub timestamps: bool,
    pub show_dir: bool,
    pub show_addr: bool,
    /// how control characters are drawn: names | dots | hex | dec | text
    pub special_chars: String,
    /// start a new terminal line after CR / LF
    pub break_lines: bool,
    pub ts_color: String,
    pub font_family: String,
    pub font_size: u32,
    pub line_ending: String,
    pub server_port: String,
    pub client_host: String,
    pub client_port: String,
    pub serial_port: String,
    pub baud: String,
    pub data_bits: String,
    pub parity: String,
    pub stop_bits: String,
    pub handshake: String,
    /// id of the protocol the Parser is using ("" = none)
    pub parser_mode: String,
    /// ids of installed protocols that are switched off
    pub protocols_off: Vec<String>,
    pub webview_port: u16,
    pub details_pane: bool,
    /// look for a newer version at start-up
    pub check_updates: bool,
    /// newest version the update popup has already been shown for
    pub update_seen: String,
    pub col_order: HashMap<String, Vec<String>>,
    pub col_hidden: HashMap<String, Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            accent: "blue".into(),
            timestamps: false,
            show_dir: false,
            show_addr: false,
            special_chars: "names".into(),
            break_lines: true,
            ts_color: "#4cc2ff".into(),
            font_family: "Cascadia Mono".into(),
            font_size: 12,
            line_ending: "CRLF".into(),
            server_port: "8080".into(),
            client_host: "127.0.0.1".into(),
            client_port: "8080".into(),
            serial_port: String::new(),
            baud: "9600".into(),
            data_bits: "8".into(),
            parity: "None".into(),
            stop_bits: "1".into(),
            handshake: "OFF".into(),
            parser_mode: String::new(),
            protocols_off: Vec::new(),
            webview_port: 8745,
            details_pane: true,
            check_updates: true,
            update_seen: String::new(),
            col_order: HashMap::new(),
            col_hidden: HashMap::new(),
        }
    }
}

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Settings {
    pub fn path() -> PathBuf {
        exe_dir().join("TermPro.settings.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn sanitized(mut self) -> Self {
        let d = Settings::default();
        if !THEMES.contains(&self.theme.as_str()) {
            self.theme = d.theme.clone();
        }
        if !ACCENTS.contains(&self.accent.as_str()) {
            self.accent = d.accent.clone();
        }
        if !is_hex_color(&self.ts_color) {
            self.ts_color = d.ts_color.clone();
        }
        self.font_size = self.font_size.clamp(8, 24);
        if self.font_family.trim().is_empty() || self.font_family.len() > 64 {
            self.font_family = d.font_family.clone();
        }
        if !SPECIAL_CHARS.contains(&self.special_chars.as_str()) {
            self.special_chars = d.special_chars.clone();
        }
        if !LINE_ENDINGS.contains(&self.line_ending.as_str()) {
            self.line_ending = d.line_ending.clone();
        }
        // v1.0.0 stored parser names; protocols go by id
        if let Some(id) = legacy_id(&self.parser_mode) {
            self.parser_mode = id.into();
        }
        for m in [&mut self.col_order, &mut self.col_hidden] {
            *m = std::mem::take(m)
                .into_iter()
                .map(|(k, v)| (legacy_id(&k).map_or(k, String::from), v))
                .collect();
        }
        if self.webview_port < 1024 {
            self.webview_port = d.webview_port;
        }
        self
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = fs::write(Self::path(), s);
        }
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// WebView2 cache folder kept next to the exe so the app leaves nothing
/// behind on the PC. Falls back to the default (LocalAppData) when the
/// exe's folder is read-only, e.g. on a locked network share.
pub fn portable_data_dir(name: &str) -> Option<PathBuf> {
    let dir = exe_dir().join(name);
    fs::create_dir_all(&dir).ok()?;
    let probe = dir.join(".write-test");
    fs::write(&probe, b"ok").ok()?;
    let _ = fs::remove_file(probe);
    Some(dir)
}
