# Changelog

## v1.0.0 — 2026-12-18

The first release of Term Pro and Term Pro Diagnostics.

### Term Pro
- Fluent-style interface: five status cards with live graphs, a details pane and a status bar.
- TCP server (many clients, broadcast), TCP client (with ping) and serial terminal.
- Streaming terminal: text joins the current line and a new line starts only on CR / LF.
- Right-click menu: timestamps, RX / TX labels, sender IP : port, new line on CR / LF, special characters (ASCII names, dots, hex, decimal, text), copy, pause, clear.
- Send boxes understand `<STX>`, `<ETX>`, `<CR>`, `<LF>`, `<ESC>` and `<0xNN>` tokens.
- Parser: Dims & Weight, Dims only, Volume MID, barcode strings and FedEx ADC 3.3.1 SE telegrams (up to three barcodes), with read rate, column order / hide, CSV and SIM XML export.
- Live web view of parsed FedEx packages, including all three barcodes.

### Term Pro Diagnostics
- Sends a fixed string or random Dims & Weight, Dims only, Volume MID or FedEx ADC 3.3.1 messages over TCP or serial, on a timer from 10 ms to 24 h.
- Min / max ranges for each dimension and the weight, 1–3 random barcodes of 1–50 characters, a no-read percentage and a zero-dimension percentage.
- Every generated format is tested against Term Pro's parser.

### Both apps
- Eight themes (Dark Purple, Dark Orange, Dark Red, Dark Blue, Dark Green, Dark Teal, Graphite and Light) and eight accent colours.
- Update check: a popup and a notice at the bottom left when a newer version is out. It can be turned off in Settings, and nothing is downloaded automatically.
- Portable: settings and the WebView2 cache are stored next to the exe.
- `TermPro-Setup.exe` installs both apps for the current Windows account, with no admin rights needed, and uninstalls cleanly from Installed apps.
- If an overlay stops WebView2 from starting, the app retries and then explains how to fix it.
