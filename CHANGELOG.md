# Changelog

## Unreleased

### Added
- **Installer:** `TermPro-Setup.exe` installs Term Pro and (optionally) Term Pro Diagnostics for the current Windows account, with no admin rights needed. It adds Start menu shortcuts, an optional desktop shortcut and an entry in Installed apps, which uninstalls cleanly. The portable exes are still available.
- Eight themes: Dark Purple (the original), Dark Orange, Dark Red, Dark Blue, Dark Green, Dark Teal, Graphite and Light. Picking a theme also picks its matching accent.
- Two new accent colours: teal and red.
- About page (both apps): links to GitHub and to the releases page, plus a "Developed by The Pixel Workshop" credit.
- Diagnostics has its own Settings tab for theme and accent. It starts in Dark Orange.

### Changed
- Send 1, Send 2 and Send 3 use the accent colour in three steps from light to dark.
- The status bar says "Installed" instead of "Portable" for copies installed by Setup.

## v1.0.0 — 2026-12-17

The first release of Term Pro rewritten in Rust (Tauri 2 / WebView2), replacing Term Pro 3.5 (C#).

### Term Pro
- New Fluent-style interface: five status cards with live graphs, a details pane and a status bar.
- TCP server (many clients, broadcast), TCP client (with ping) and serial terminal.
- Streaming terminal: text joins the current line and a new line starts only on CR / LF.
- Right-click menu: timestamps, RX / TX labels, sender IP : port, new line on CR / LF, special characters (ASCII names, dots, hex, decimal, text), copy, pause, clear.
- Send boxes understand `<STX>`, `<ETX>`, `<CR>`, `<LF>`, `<ESC>` and `<0xNN>` tokens.
- Parser: Dims & Weight, Dims only, Volume MID, barcode strings and FedEx ADC 3.3.1 SE telegrams (up to three barcodes), with read rate, column order / hide, CSV and SIM XML export.
- Live web view of parsed FedEx packages, including all three barcodes.
- Dark / light themes with six accent colours.
- Portable: settings and the WebView2 cache are stored next to the exe.

### Term Pro Diagnostics (new)
- Sends a fixed string or random Dims & Weight, Dims only, Volume MID or FedEx ADC 3.3.1 messages over TCP or serial, on a timer from 10 ms to 24 h.
- Min / max ranges for each dimension and the weight, 1–3 random barcodes of 1–50 characters, a no-read percentage and a zero-dimension percentage.
- Every generated format is tested against Term Pro's parser.

### Fixed since 3.5
- A short or malformed FedEx telegram no longer crashes the app.
- An STX without an ETX no longer swallows all later data.
- A damaged settings file is repaired instead of stopping start-up.
- CSV export quotes fields and guards against spreadsheet formulas.
- The web view escapes every value.
- Moving or hiding parser columns keeps the data in the right column.

### Changed since 3.5
- The eleven colour themes became dark / light with six accent colours.
- Mark / Space parity and 1.5 stop bits are no longer offered (not supported by the Rust serial library).
