//! Tiny built-in web server for the live FedEx feed (localhost only).
//! Serves one page and pushes each parsed record over Server-Sent Events.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const INDEX_HTML: &str = include_str!("webview_page.html");

pub struct WebView {
    subs: Mutex<Vec<TcpStream>>,
    port: Mutex<Option<u16>>,
}

impl WebView {
    pub fn new() -> Self {
        WebView { subs: Mutex::new(Vec::new()), port: Mutex::new(None) }
    }

    pub fn url(&self) -> Option<String> {
        self.port.lock().unwrap().map(|p| format!("http://localhost:{p}/"))
    }

    pub fn is_running(&self) -> bool {
        self.port.lock().unwrap().is_some()
    }

    pub fn start(self: &Arc<Self>, port: u16) -> Result<String, String> {
        if let Some(u) = self.url() {
            return Ok(u);
        }
        let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| {
            format!(
                "Could not start the web view on port {port}: {e}\n\nAnother program may already be using that port. Pick a different port in Settings."
            )
        })?;
        *self.port.lock().unwrap() = Some(port);
        let me = self.clone();
        thread::spawn(move || {
            for s in l.incoming().flatten() {
                let me2 = me.clone();
                thread::spawn(move || me2.handle(s));
            }
        });
        Ok(format!("http://localhost:{port}/"))
    }

    fn handle(&self, mut s: TcpStream) {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut req = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            match s.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    req.extend_from_slice(&buf[..n]);
                    if req.windows(4).any(|w| w == b"\r\n\r\n") || req.len() > 16384 {
                        break;
                    }
                }
                Err(_) => return,
            }
        }
        let head = String::from_utf8_lossy(&req);
        let line = head.lines().next().unwrap_or("");
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let path = parts.next().unwrap_or("/").split('?').next().unwrap_or("/");

        if method != "GET" {
            let _ = s.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
        match path {
            "/events" => {
                let hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nretry: 2000\n\n";
                if s.write_all(hdr.as_bytes()).is_ok() {
                    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
                    self.subs.lock().unwrap().push(s);
                }
            }
            "/" | "/index.html" => {
                let body = INDEX_HTML.as_bytes();
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(body);
            }
            _ => {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        }
    }

    pub fn broadcast(&self, json: &str) {
        let msg = format!("data: {json}\n\n");
        let mut subs = self.subs.lock().unwrap();
        subs.retain_mut(|s| s.write_all(msg.as_bytes()).is_ok());
    }
}
