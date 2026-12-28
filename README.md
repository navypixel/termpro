<div align="center">

<img src="docs/assets/logo.png" width="112" alt="Term Pro">

# Term Pro

**A portable TCP & serial terminal with a live parser for dimensioning, weighing and scanning systems.**<br>
One 8 MB exe for Windows. No installer, no runtime, nothing left behind.

[**Download**](https://github.com/navypixel/termpro/releases/latest) &nbsp;·&nbsp;
[Website](https://navypixel.github.io/termpro/) &nbsp;·&nbsp;
[Diagnostics](#term-pro-diagnostics) &nbsp;·&nbsp;
[Build from source](#build-from-source) &nbsp;·&nbsp;
[Changelog](CHANGELOG.md)

![Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%7C%2011-4cc2ff?style=flat-square&logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-7b61ff?style=flat-square&logo=rust&logoColor=white)
![Portable](https://img.shields.io/badge/portable-single%20exe-3ccf91?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-f0a830?style=flat-square)

<img src="docs/assets/screenshot-parser.png" width="900" alt="Term Pro parsing FedEx ADC telegrams: a live table of packages with dimensions, weight and up to three barcodes, the read rate and a details pane with the raw telegram">

</div>

> Commissioning a DWS line means staring at raw telegrams in a terminal, counting characters to find the weight field, and guessing why one package in twenty comes through as a no-read.
>
> **Term Pro** is the terminal and the parser in one window. Point a scanner, dimensioner or PLC at it over TCP or a COM port and you get the raw stream *and* a table of packages, with the read rate, a CSV export and a live page your team can open in a browser. It ships with **Term Pro Diagnostics**, a test-traffic generator that fakes the whole line when the hardware isn't there yet.

## Quick start

| App | What it does | Download |
| --- | --- | --- |
| <img src="docs/assets/logo.png" width="20" align="center"> **Term Pro** | TCP server, TCP client, serial terminal and parser | [`TermPro.exe`](https://github.com/navypixel/termpro/releases/latest/download/TermPro.exe) (8.4 MB) |
| <img src="docs/assets/logo-diagnostics.png" width="20" align="center"> **Term Pro Diagnostics** | Sends random test telegrams on a timer | [`TermPro-Diagnostics.exe`](https://github.com/navypixel/termpro/releases/latest/download/TermPro-Diagnostics.exe) (8.1 MB) |
| <img src="docs/assets/logo.png" width="20" align="center"> **Installer** | Both apps, with Start menu and desktop shortcuts | [`TermPro-Setup.exe`](https://github.com/navypixel/termpro/releases/latest/download/TermPro-Setup.exe) (23.0 MB) |

1. **Download** the exe and put it anywhere: desktop, USB stick or a network share. Or run `TermPro-Setup.exe` to install both apps.
2. **Run it.** Start a TCP server, connect to a device as a client, or open a COM port.
3. **Working with parsed data?** Add a protocol on the Protocols tab, and the Parser appears.

> **Needs:** Windows 10 or 11 (x64) with the Microsoft Edge WebView2 Runtime, which is built in to Windows 11 and up-to-date Windows 10.<br>
> **Portable:** settings live in `TermPro.settings.json` next to the exe. Delete it to reset. The portable exes write nothing to the registry.<br>
> **Installer:** installs for your Windows account only (no admin rights), by default to `%LOCALAPPDATA%\Programs\Term Pro`. Remove it from Settings > Apps > Installed apps.<br>
> **Updates:** both apps look for a newer version at start-up and show a notice. They send nothing about you, download nothing by themselves, and the check can be turned off in Settings.

## How it fits in

<div align="center">
<img src="docs/assets/how-it-works.svg" width="900" alt="Devices such as dimensioners, scanners and PLCs connect to Term Pro over TCP server, TCP client or serial. Term Pro shows the stream in a terminal, parses it and outputs a live web view, CSV, SIM XML and a session log. Term Pro Diagnostics feeds it test traffic.">
</div>

## What's inside

<table>
<tr>
<td width="50%" valign="top">

### A terminal that streams properly
Text joins the current line and a new line starts only on CR / LF, like a hardware serial monitor. Send `test` twice with no line ending and you see `testtest`.

Right-click the terminal for:
- **Timestamps**, **RX / TX labels** and **sender IP : port**
- **Special characters** shown as ASCII names `<STX>`, dots, hex `<02>`, decimal `<2>` or hidden
- Copy, pause auto-scroll and clear

Send boxes understand tokens: `<STX>` `<ETX>` `<CR>` `<LF>` `<ESC>` or any byte as `<0x1B>`.

</td>
<td width="50%" valign="top">

<img src="docs/assets/screenshot-terminal.png" alt="Term Pro TCP server tab streaming dimension messages, each line with a timestamp, an RX label and the sender's address">

</td>
</tr>
<tr>
<td width="50%" valign="top">

<img src="docs/assets/screenshot-protocols.png" alt="The Protocols tab: Dims & Weight and FedEx ADC installed and switched on, with Dims Only and Volume MID ready to add">

<img src="docs/assets/screenshot-webview.png" alt="The live parser feed in a browser: each package as a card with dimensions, weight, three barcodes and a GOOD READ or NO READ badge">

</td>
<td width="50%" valign="top">

### Protocols, only when you need them
Term Pro starts as a plain terminal. Add a protocol and the **Parser** appears, turning messages into a table.
- **Included:** Dims & Weight, Dims Only, Volume MID and **FedEx ADC 3.3.1** SE telegrams with up to three barcodes
- **Import** more, or [write your own](protocols/README.md): a small text file, no programming
- Live **read rate**, no-reads and zero dimensions highlighted
- Reorder and hide columns, export **CSV** (Excel-safe) or **SIM XML**

### A live web view
Turn it on and watch packages arrive in a browser on the same PC, at `http://localhost:8745/`, with every barcode and the raw telegram one click away.

</td>
</tr>
</table>

### Everything else

| | |
| --- | --- |
| **TCP server** | Any port, many clients at once, see each client, broadcast to all |
| **TCP client** | Connect to any host : port, with a built-in ping |
| **Serial** | Baud, data bits, parity, stop bits, RTS/CTS or XON/XOFF handshake |
| **Status cards** | Server, client, serial, throughput and parser, each with a live graph |
| **Session log** | One click writes every byte to a text file, control characters included |
| **Appearance** | Eight themes, eight accent colours, terminal font, size and timestamp colour |

## Term Pro Diagnostics

<img src="docs/assets/logo-diagnostics.png" width="56" align="right" alt="">

A second portable exe that plays the part of the device. It connects to a TCP server or opens a COM port and sends a message every *X* seconds, from 10 ms up to 24 hours, or once at the click of a button.

- **Fixed string** with control-character tokens, `{n}` for a message number and `{time}` for the clock
- **Random protocol messages:** the included formats and your own protocols, with your own min / max for every dimension and the weight
- **FedEx telegrams** with 1 to 3 random barcodes of 1 to 50 characters and a chosen percentage of no-reads
- **Zero-dimension rate** to test how your system handles failed measurements
- A **preview** of the next message, live send rate and a "stop after N messages" limit

Every generated format is checked in the unit tests against Term Pro's own parser, so what Diagnostics sends is what Term Pro (and your line) expects.

<div align="center">
<img src="docs/assets/screenshot-diagnostics.png" width="900" alt="Term Pro Diagnostics sending a random FedEx ADC telegram every 0.5 seconds with three barcodes and a few no-reads, its terminal showing each sent telegram">
</div>

## Under the hood

- **Rust + Tauri 2.** The engine (sockets, serial, parsers, web view server) is Rust; the interface is plain HTML, CSS and JavaScript rendered by the WebView2 already in Windows. No Electron, no .NET, no bundled browser.
- **Built into the exe.** The interface is compiled into the binary, so there is one file to copy and nothing to unpack.
- **Robust parsing.** Short, malformed or unterminated telegrams are reported, never crash the app and never swallow the data after them.
- **Safe outputs.** CSV fields are quoted and protected against spreadsheet formulas, and the web view escapes every value.

<details>
<summary><b>Build from source</b></summary>

<a id="build-from-source"></a>

You need Rust and the Visual Studio C++ Build Tools:

```powershell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

Then run `build.bat`. It runs the tests, builds both apps and writes them to `dist\`:

```powershell
.\build.bat
```

To prepare a new version, set the number and the notes shown in the update popup, then build:

```powershell
.\tools\set-version.ps1 1.1.1 "What changed" "What else changed"
```

Upload the three exes and the contents of `docs/` to the releases page, with `latest.json` last. Running copies read that file, so that is when they start offering the update.

`build.bat` also gives `TermPro-Diagnostics.exe` its own orange icon. Tauri links one icon into every exe in a project, so `tools\set-exe-icon.ps1` swaps it after the build.

| Path | What it is |
| --- | --- |
| `src/main.rs` | Term Pro window and the commands the interface calls |
| `src/engine.rs` | TCP server / client, serial, parser feed, log, CSV |
| `src/protocol.rs` | Protocol files: checking, parsing and storing them |
| `src/parser.rs` | Built-in FedEx ADC parser, with unit tests |
| `protocols/` | The included protocols and the file format guide |
| `src/simxml.rs` | SIM XML export |
| `src/webview.rs` | Built-in web view server (HTTP + live events) |
| `src/ctl.rs` | Control-character tokens, shared by both apps |
| `src/update.rs` | Update check, shared by both apps |
| `src/install.rs`, `src/setup/` | The installer and the uninstaller |
| `src/diag/` | Term Pro Diagnostics: engine and message generator |
| `ui/` | The interface (HTML / CSS / JS); `ui/term.js` is the shared terminal |
| `icons/` | App icons and their SVG sources |
| `docs/` | This project's website (GitHub Pages) |

</details>

## Support

Found a bug or have a device that sends something Term Pro can't parse? [Open an issue](https://github.com/navypixel/termpro/issues) with a few sample telegrams. The Session log button captures exactly what arrived, control characters included.

<div align="center">
<sub>Released under the <a href="LICENSE">MIT licence</a> · Built by <a href="https://github.com/navypixel">navypixel</a></sub>
</div>
