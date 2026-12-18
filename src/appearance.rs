//! Shared by Term Pro and Term Pro - Diagnostics: theme ids, accent names,
//! window colours and the About page links. Keep the ids in step with
//! ui/themes.js and the [data-theme] blocks in ui/style.css.

use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// "dark" is Dark Purple (the original theme, kept as "dark" so old settings files still match).
pub const THEMES: [&str; 8] = ["dark", "orange", "red", "blue", "green", "teal", "graphite", "light"];
#[allow(dead_code)] // only Term Pro checks its saved accent in Rust
pub const ACCENTS: [&str; 8] = ["blue", "purple", "green", "teal", "amber", "orange", "red", "pink"];

pub const GITHUB_URL: &str = "https://github.com/navypixel/termpro";
pub const RELEASES_URL: &str = "https://thepixelworkshop.co.uk/Releases/termpro/";
pub const DEVELOPER_URL: &str = "https://thepixelworkshop.co.uk/";

/// Window colour shown before the page paints (matches the theme's backdrop).
pub fn window_bg(theme: &str) -> tauri::window::Color {
    let (r, g, b) = match theme {
        "orange" => (31, 25, 21),
        "red" => (31, 23, 24),
        "blue" => (22, 27, 36),
        "green" => (21, 28, 24),
        "teal" => (20, 28, 30),
        "graphite" => (29, 29, 30),
        "light" => (243, 243, 243),
        _ => (27, 25, 32),
    };
    tauri::window::Color(r, g, b, 255)
}

/// Opens one of the About page links in the default browser. Only these
/// fixed addresses can be opened, never one passed in from the page.
pub fn open_link(which: &str) -> Result<(), String> {
    let url = match which {
        "github" => GITHUB_URL,
        "releases" => RELEASES_URL,
        "pixel" => DEVELOPER_URL,
        _ => return Err("Unknown link.".into()),
    };
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
