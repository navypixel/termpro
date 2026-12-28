//! Installed (non-portable) copies of Term Pro: shared by TermPro-Setup.exe,
//! which installs, and TermPro.exe, which uninstalls itself when Windows runs
//! it with `--uninstall` (Settings > Apps > Installed apps).
//!
//! Everything is per-user: the files go to a folder the user picks (default
//! %LOCALAPPDATA%\Programs\Term Pro), shortcuts to the user's Start menu and
//! desktop, and the uninstall entry to HKCU. No admin rights are needed.

#![allow(dead_code)] // each binary uses its own half

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\TermPro";
pub const PUBLISHER: &str = "The Pixel Workshop";
pub const MAIN_EXE: &str = "TermPro.exe";
pub const DIAG_EXE: &str = "TermPro-Diagnostics.exe";
pub const START_MENU_FOLDER: &str = "Term Pro";
pub const MAIN_LNK: &str = "Term Pro.lnk";
pub const DIAG_LNK: &str = "Term Pro - Diagnostics.lnk";

/// The files and folders an installed copy can have. Uninstall removes only
/// these, so a folder the user also keeps other things in is left alone.
const OWN_FILES: [&str; 4] = [MAIN_EXE, DIAG_EXE, "TermPro.settings.json", "TermPro.Diagnostics.settings.json"];
const OWN_DIRS: [&str; 3] = ["TermPro.data", "TermPro.Diagnostics.data", "TermPro.protocols"];

pub struct Installed {
    pub dir: PathBuf,
    pub version: String,
}

/// Reads one REG_SZ value of the uninstall entry.
fn reg_value(name: &str) -> Option<String> {
    let out = Command::new("reg")
        .args(["query", REG_KEY, "/v", name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find_map(|l| l.split_once("REG_SZ").filter(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

/// The installed copy, if Setup has installed one for this user.
pub fn installed() -> Option<Installed> {
    let dir = PathBuf::from(reg_value("InstallLocation")?);
    let version = reg_value("DisplayVersion").unwrap_or_default();
    Some(Installed { dir, version })
}

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'))
}

/// True when the running exe is the copy Setup installed (not a portable one).
pub fn is_this_copy() -> bool {
    installed().map_or(false, |i| same_dir(&i.dir, &exe_dir()))
}

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
        .join("Programs")
        .join("Term Pro")
}

/// Runs a PowerShell script hidden, with the given environment variables
/// (paths go in through the environment, so no quoting can break them).
fn powershell(script: &str, env: &[(&str, String)]) -> Command {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &base64(&utf16)]);
    for (k, v) in env {
        c.env(k, v);
    }
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    c
}

fn run_powershell(script: &str, env: &[(&str, String)]) -> Result<(), String> {
    let out = powershell(script, env).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

const PS_SHORTCUT_FN: &str = r#"
$ErrorActionPreference = 'Stop'
$wsh = New-Object -ComObject WScript.Shell
function New-Link($lnk, $target, $desc) {
  $s = $wsh.CreateShortcut($lnk)
  $s.TargetPath = $target
  $s.WorkingDirectory = Split-Path -Parent $target
  $s.IconLocation = "$target,0"
  $s.Description = $desc
  $s.Save()
}
"#;

/// Start menu shortcuts and the Installed apps entry. Called after the exes are copied.
pub fn register(dir: &Path, version: &str, with_diag: bool, size_kb: u64) -> Result<(), String> {
    let script = format!(
        r#"{PS_SHORTCUT_FN}
$dir = $env:TP_DIR
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) '{START_MENU_FOLDER}'
New-Item -ItemType Directory -Force -Path $menu | Out-Null
New-Link (Join-Path $menu '{MAIN_LNK}') (Join-Path $dir '{MAIN_EXE}') 'TCP and serial terminal with a live parser'
$diag = Join-Path $menu '{DIAG_LNK}'
if ($env:TP_DIAG -eq '1') {{ New-Link $diag (Join-Path $dir '{DIAG_EXE}') 'Sends test messages to a TCP server or serial device' }}
elseif (Test-Path -LiteralPath $diag) {{ Remove-Item -LiteralPath $diag -Force }}

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TermPro'
New-Item -Force -Path $key | Out-Null
$exe = Join-Path $dir '{MAIN_EXE}'
Set-ItemProperty -Path $key -Name DisplayName -Value 'Term Pro'
Set-ItemProperty -Path $key -Name DisplayVersion -Value $env:TP_VER
Set-ItemProperty -Path $key -Name Publisher -Value '{PUBLISHER}'
Set-ItemProperty -Path $key -Name DisplayIcon -Value "$exe,0"
Set-ItemProperty -Path $key -Name InstallLocation -Value $dir
Set-ItemProperty -Path $key -Name UninstallString -Value ('"' + $exe + '" --uninstall')
Set-ItemProperty -Path $key -Name URLInfoAbout -Value '{url}'
Set-ItemProperty -Path $key -Name NoModify -Value 1 -Type DWord
Set-ItemProperty -Path $key -Name NoRepair -Value 1 -Type DWord
Set-ItemProperty -Path $key -Name EstimatedSize -Value ([int]$env:TP_SIZE) -Type DWord
"#,
        url = crate::appearance::DEVELOPER_URL
    );
    run_powershell(
        &script,
        &[
            ("TP_DIR", dir.display().to_string()),
            ("TP_VER", version.to_string()),
            ("TP_DIAG", if with_diag { "1" } else { "0" }.to_string()),
            ("TP_SIZE", size_kb.to_string()),
        ],
    )
    .map_err(|e| format!("The files were copied, but the Start menu entry could not be made: {e}"))
}

/// A Term Pro shortcut on the user's desktop.
pub fn desktop_shortcut(dir: &Path) -> Result<(), String> {
    let script = format!(
        r#"{PS_SHORTCUT_FN}
New-Link (Join-Path ([Environment]::GetFolderPath('Desktop')) '{MAIN_LNK}') (Join-Path $env:TP_DIR '{MAIN_EXE}') 'TCP and serial terminal with a live parser'
"#
    );
    run_powershell(&script, &[("TP_DIR", dir.display().to_string())])
}

/// `TermPro.exe --uninstall`: asks, then removes this installed copy once
/// this process has exited (a running exe cannot delete itself).
pub fn uninstall() {
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
    let Some(inst) = installed().filter(|i| same_dir(&i.dir, &exe_dir())) else {
        MessageDialog::new()
            .set_title("Term Pro")
            .set_description("This copy of Term Pro was not installed by Setup, so there is nothing to uninstall. A portable copy can simply be deleted.")
            .set_level(MessageLevel::Info)
            .show();
        return;
    };
    let ok = MessageDialog::new()
        .set_title("Uninstall Term Pro")
        .set_description(format!(
            "Remove Term Pro and Term Pro - Diagnostics from\n{}\n\nTheir settings, protocols and shortcuts are removed too. Close Term Pro - Diagnostics first if it is open.",
            inst.dir.display()
        ))
        .set_level(MessageLevel::Warning)
        .set_buttons(MessageButtons::YesNo)
        .show();
    if ok != MessageDialogResult::Yes {
        return;
    }
    let files = OWN_FILES.map(|f| format!("'{f}'")).join(",");
    let dirs = OWN_DIRS.map(|f| format!("'{f}'")).join(",");
    let script = format!(
        r#"
$ErrorActionPreference = 'SilentlyContinue'
Wait-Process -Id ([int]$env:TP_PID) -Timeout 30
Start-Sleep -Milliseconds 500
$dir = $env:TP_DIR
foreach ($n in @({files})) {{ Remove-Item -LiteralPath (Join-Path $dir $n) -Force }}
foreach ($n in @({dirs})) {{ Remove-Item -LiteralPath (Join-Path $dir $n) -Recurse -Force }}
if (-not (Get-ChildItem -LiteralPath $dir -Force)) {{ Remove-Item -LiteralPath $dir -Force }}
# Shortcuts and the Installed apps entry are removed only while they still
# belong to this folder: Term Pro may have been installed again elsewhere since.
$wsh = New-Object -ComObject WScript.Shell
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) '{START_MENU_FOLDER}'
foreach ($l in (Join-Path $menu '{MAIN_LNK}'), (Join-Path $menu '{DIAG_LNK}'),
               (Join-Path ([Environment]::GetFolderPath('Desktop')) '{MAIN_LNK}'),
               (Join-Path ([Environment]::GetFolderPath('Desktop')) '{DIAG_LNK}')) {{
  if ((Test-Path -LiteralPath $l) -and ($wsh.CreateShortcut($l).TargetPath -like "$dir\*")) {{ Remove-Item -LiteralPath $l -Force }}
}}
if ((Test-Path -LiteralPath $menu) -and -not (Get-ChildItem -LiteralPath $menu -Force)) {{ Remove-Item -LiteralPath $menu -Force }}
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TermPro'
$loc = (Get-ItemProperty -Path $key).InstallLocation
if ($loc -and ($loc.TrimEnd('\') -eq $dir.TrimEnd('\'))) {{ Remove-Item -Path $key -Recurse -Force }}
# Tell Explorer, or the removed icons stay on the desktop until it is refreshed
Add-Type -Namespace TP -Name Shell -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern void SHChangeNotify(int e, uint f, string a, IntPtr b);'
foreach ($n in '{MAIN_LNK}','{DIAG_LNK}') {{ [TP.Shell]::SHChangeNotify(4, 5, (Join-Path ([Environment]::GetFolderPath('Desktop')) $n), [IntPtr]::Zero) }}
foreach ($f in [Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs')) {{ [TP.Shell]::SHChangeNotify(0x1000, 5, $f, [IntPtr]::Zero) }}
[TP.Shell]::SHChangeNotify(0x08000000, 0, $null, [IntPtr]::Zero)
"#
    );
    let spawned = powershell(
        &script,
        &[("TP_DIR", inst.dir.display().to_string()), ("TP_PID", std::process::id().to_string())],
    )
    .stderr(Stdio::null())
    .spawn();
    if let Err(e) = spawned {
        MessageDialog::new()
            .set_title("Uninstall Term Pro")
            .set_description(format!("Could not start the uninstall: {e}"))
            .set_level(MessageLevel::Error)
            .show();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_known_values() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}
