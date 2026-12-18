//! Update check shared by Term Pro and Term Pro - Diagnostics.
//!
//! Asks two public places for the newest version and uses the higher one:
//!   * latest.json on the releases page (docs/latest.json in this project)
//!   * the latest GitHub release (only answers while the repository is public)
//! Nothing about the user or PC is sent, and nothing is downloaded or run:
//! the popup only opens the releases page.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SITE_URL: &str = "https://thepixelworkshop.co.uk/Releases/termpro/latest.json";
const GITHUB_API: &str = "https://api.github.com/repos/navypixel/termpro/releases/latest";
/// Set when compiling a test build, to read a local file server instead.
const TEST_URL: Option<&str> = option_env!("TERMPRO_UPDATE_TEST_URL");

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
}

/// "v1.2.3" -> (1, 2, 3). Anything that is not plain numbers is refused.
fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(|c| c == 'v' || c == 'V');
    let mut it = s.split('.').map(|p| p.parse::<u32>().ok());
    let v = (it.next()??, it.next().unwrap_or(Some(0))?, it.next().unwrap_or(Some(0))?);
    it.next().is_none().then_some(v)
}

/// Reads either latest.json ({"version", "notes": []}) or a GitHub release.
fn parse_release(body: &str) -> Option<Release> {
    let j: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    let (a, b, c) = parse_version(j.get("version").or_else(|| j.get("tag_name"))?.as_str()?)?;
    let notes = j
        .get("notes")
        .and_then(|n| n.as_array())
        .map(|n| {
            n.iter()
                .filter_map(|x| x.as_str())
                .map(|x| x.chars().take(200).collect())
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    Some(Release { version: format!("{a}.{b}.{c}"), notes })
}

/// Downloads a small text file with the curl that is part of Windows 10 / 11.
fn fetch(url: &str) -> Option<String> {
    let curl = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\curl.exe");
    let proto = if TEST_URL.is_some() { "=http,https" } else { "=https" };
    let out = Command::new(curl)
        .args(["-q", "--silent", "--fail", "--location", "--max-time", "10", "--max-filesize", "262144"])
        .args(["--proto", proto, "--user-agent", "TermPro", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Highest version of those found, if it is newer than the running one.
fn newest(found: Vec<Release>, current: &str) -> Option<Release> {
    let mut best: Option<Release> = None;
    for r in found {
        // on a tie the first (our own latest.json, which has notes) wins
        if best.as_ref().map_or(true, |b| parse_version(&r.version) > parse_version(&b.version)) {
            best = Some(r);
        }
    }
    best.filter(|r| parse_version(&r.version) > parse_version(current))
}

/// Ok(Some) = update available, Ok(None) = up to date, Err = could not check.
pub fn check() -> Result<Option<Release>, String> {
    let urls = match TEST_URL {
        Some(u) => vec![u],
        None => vec![SITE_URL, GITHUB_API],
    };
    let jobs: Vec<_> = urls
        .into_iter()
        .map(|u| std::thread::spawn(move || fetch(u).and_then(|b| parse_release(&b))))
        .collect();
    let found: Vec<Release> = jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect();
    if found.is_empty() {
        return Err("Could not check for updates. Check the internet connection and try again.".into());
    }
    Ok(newest(found, env!("CARGO_PKG_VERSION")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(v: &str) -> Release {
        Release { version: v.into(), notes: vec![] }
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(parse_version("1.0.10") > parse_version("1.0.9"));
        assert!(parse_version("v1.10") > parse_version("1.9.9"));
        for bad in ["", "v", "1.x", "1.0.0-beta", "1.2.3.4"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_both_sources() {
        let site = parse_release("\u{feff}{\"version\":\"1.2.0\",\"notes\":[\"One\",\"Two\"]}").unwrap();
        assert_eq!(site.notes, ["One", "Two"]);
        assert_eq!(parse_release(r#"{"tag_name":"v1.3.0","body":"x"}"#).unwrap().version, "1.3.0");
        assert_eq!(parse_release("<html>not found</html>"), None);
        assert_eq!(parse_release(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn only_a_higher_version_is_an_update() {
        assert_eq!(newest(vec![rel("1.0.0")], "1.0.0"), None);
        assert_eq!(newest(vec![rel("0.9.0")], "1.0.0"), None);
        assert_eq!(newest(vec![rel("1.0.1"), rel("1.1.0")], "1.0.0").unwrap().version, "1.1.0");
    }

    #[test]
    fn published_latest_json_is_valid() {
        let r = parse_release(include_str!("../docs/latest.json")).expect("docs/latest.json");
        assert_eq!(r.version, env!("CARGO_PKG_VERSION"), "run tools/set-version.ps1");
    }
}
