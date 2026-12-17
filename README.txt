TERM PRO v1.0.0  (Rust rewrite of Term Pro v3.5)
=================================================

A TCP server / TCP client / serial terminal with a DWS parser,
restyled to match the Fluent look of Argus (Windows 11 task manager).


PORTABLE - HOW TO USE
---------------------
Copy dist\TermPro.exe anywhere (USB stick, network share, desktop)
and run it. No installer, no .NET, nothing to set up.

Files it creates next to itself:
  TermPro.settings.json   your settings (delete it to reset)
  TermPro.data\           WebView2 cache (safe to delete)

If the folder is read-only, the cache goes to the normal user folder
and settings are kept for the session only.

Needs the Microsoft Edge WebView2 Runtime, which is built in to
Windows 11 and to up-to-date Windows 10.


WHAT IS IN IT
-------------
 TCP Server   listen on any port, see each client, broadcast to all
 TCP Client   connect to a host:port, ping it
 Serial       port, baud, data bits, parity (None/Even/Odd),
              stop bits (1/2), handshake (None/RTS-CTS/XON-XOFF)
 Parser       Dims & Weight, Dims only, Volume (mid), barcode-only,
              FedEx ADC 3.3.1 (SE telegrams), with read-rate KPI,
              column order / hide, CSV export and SIM XML export
 Web view     live FedEx feed at http://<this PC>:<port>/ (Settings)
 Session log  "Log" button writes everything to a text file
 Terminal     streams like Hercules: text joins the current line and a
              new line starts only after CR / LF ("test" + "test" with
              no ending shows "testtest"). Right-click a terminal for:
              timestamps, RX/TX label, sender IP:port, new line on
              CR/LF, special characters (ASCII names <STX>, dots,
              hex <02>, decimal <2>, text mode), copy, pause, clear.
 Send boxes   <STX> <ETX> <CR> <LF> <ESC> ... or <0x1B> send that byte
 Appearance   dark / light, 6 accent colours, terminal font + size,
              timestamp colour


TERM PRO - DIAGNOSTICS  (dist\TermPro-Diagnostics.exe)
------------------------------------------------------
A second portable exe for testing Term Pro and real systems.
Connects as a TCP client or to a serial port and sends, on a timer
you choose (10 ms and up, or "Send once"):
 - a fixed string (<STX>-style tokens, {n} = message number,
   {time} = clock), or
 - random parser test messages:
     Dims & Weight   L:0060.0 | W:040.0 | H:030.0 | Weight:012.4  (CR LF)
     Dims Only       L:0060.0 | W:040.0 | H:030.0                 (CR LF)
     Volume MID      0060.0   040.0  030.0                        (CR ... LF)
     FedEx ADC 3.3.1 SE telegram, 1-3 random barcodes of 1-50
                     characters, optional % of no-reads    (STX ... ETX)
   with min / max ranges for each dimension (cm) and weight (kg),
   and an optional % of zero-dimension (failed) measurements.
Formats follow the SIM output formats Term Pro exports, and the unit
tests check every generated message against Term Pro's own parser.
Uses Term Pro's theme and accent if TermPro.settings.json is next to
it. Its own files: TermPro.Diagnostics.settings.json and
TermPro.Diagnostics.data\.


BUILDING FROM SOURCE
--------------------
Needs Rust and the Visual Studio C++ Build Tools:
  winget install Rustlang.Rustup
  winget install Microsoft.VisualStudio.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

Then run build.bat. It runs the tests and writes dist\TermPro.exe and
dist\TermPro-Diagnostics.exe.

Layout:
  src\main.rs       window + commands the UI calls
  src\ctl.rs        control-character tokens (shared)
  src\diag\         Term Pro - Diagnostics (engine + message generator)
  ui\term.js        terminal + right-click menu (shared by both apps)
  ui\diag\          Diagnostics interface
  src\engine.rs     TCP server/client, serial, parser feed, log, CSV
  src\parser.rs     DWS / FedEx parsers (+ unit tests)
  src\simxml.rs     SIM XML export
  src\webview.rs    built-in web view server (HTTP + live events)
  src\settings.rs   portable settings
  ui\               the interface (HTML / CSS / JS)


CHANGES FROM v3.5 (C#)
----------------------
 - New Fluent / Argus-style interface: status cards with live
   graphs, details pane, status bar.
 - The 11 colour themes became dark / light + 6 accent colours.
 - Serial: Mark / Space parity and 1.5 stop bits are not offered
   (not supported by the Rust serial library).
 - Fixes for the review findings in v3.5:
     * a short or malformed FedEx telegram can no longer crash the app
     * an STX without an ETX no longer swallows all later data
     * a bad settings file is repaired instead of stopping start-up
     * CSV export quotes fields and guards against Excel formulas
     * the web view escapes all values (no script injection)
     * moving / hiding parser columns keeps the data in the right column
 - SIM XML units are exactly as in v3.5 (not changed).
