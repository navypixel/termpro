//! Test-message generator for Term Pro - Diagnostics.
//!
//! Every generated format is exactly what Term Pro's parser modes expect
//! (the unit tests below run each one through Term Pro's real parser):
//!   Dims & Weight  "L:0060.0 | W:040.0 | H:030.0 | Weight:012.4"   (cm / kg, as the SIM format)
//!   Dims Only      "L:0060.0 | W:040.0 | H:030.0"
//!   Volume MID     "0060.0   040.0  030.0"                          (sent as CR ... LF)
//!   FedEx ADC      SE telegram, fixed positions, 1-3 barcodes        (sent as STX ... ETX)

use serde::Deserialize;

pub const MODES: [&str; 5] = ["Fixed string", "Dims & Weight", "Dims Only", "Volume MID", "FedEx ADC 3.3.1"];

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct GenCfg {
    pub mode: String,
    /// fixed message; <STX>-style tokens, {n} = message number, {time} = clock
    pub fixed: String,
    /// none | cr | lf | crlf | stxetx | crlf_wrap (CR before, LF after)
    pub ending: String,
    pub len_min: f64,
    pub len_max: f64,
    pub wid_min: f64,
    pub wid_max: f64,
    pub hgt_min: f64,
    pub hgt_max: f64,
    pub wt_min: f64,
    pub wt_max: f64,
    pub bc_min: u32,
    pub bc_max: u32,
    pub bc_count: u32,
    /// digits | alnum
    pub bc_chars: String,
    /// % of FedEx messages that are a barcode no-read (?NOCODE)
    pub noread_pct: u32,
    /// % of messages with zero dimensions (failed measurement)
    pub zero_pct: u32,
    pub system: String,
    pub interval_ms: u64,
    /// stop after this many messages; 0 = run until stopped
    pub count: u64,
}

impl Default for GenCfg {
    fn default() -> Self {
        GenCfg {
            mode: "Dims & Weight".into(),
            fixed: "test".into(),
            ending: "crlf".into(),
            len_min: 10.0,
            len_max: 120.0,
            wid_min: 10.0,
            wid_max: 80.0,
            hgt_min: 5.0,
            hgt_max: 60.0,
            wt_min: 0.1,
            wt_max: 30.0,
            bc_min: 10,
            bc_max: 30,
            bc_count: 1,
            bc_chars: "digits".into(),
            noread_pct: 0,
            zero_pct: 0,
            system: "GBZFCAST1CWC001".into(),
            interval_ms: 1000,
            count: 0,
        }
    }
}

impl GenCfg {
    /// Clamp every value so a bad entry can never panic or overflow a field.
    pub fn sanitized(mut self) -> Self {
        let d = GenCfg::default();
        if !MODES.contains(&self.mode.as_str()) {
            self.mode = d.mode;
        }
        if !["none", "cr", "lf", "crlf", "stxetx", "crlf_wrap"].contains(&self.ending.as_str()) {
            self.ending = d.ending;
        }
        // fixed-width fields: dims up to 999.9 cm, weight up to 999.9 kg
        fn range(a: f64, b: f64, max: f64) -> (f64, f64) {
            let f = |v: f64| if v.is_finite() { v.clamp(0.0, max) } else { 0.0 };
            let (a, b) = (f(a), f(b));
            if a <= b { (a, b) } else { (b, a) }
        }
        (self.len_min, self.len_max) = range(self.len_min, self.len_max, 999.9);
        (self.wid_min, self.wid_max) = range(self.wid_min, self.wid_max, 999.9);
        (self.hgt_min, self.hgt_max) = range(self.hgt_min, self.hgt_max, 999.9);
        (self.wt_min, self.wt_max) = range(self.wt_min, self.wt_max, 999.9);
        self.bc_min = self.bc_min.clamp(1, 50);
        self.bc_max = self.bc_max.clamp(1, 50);
        if self.bc_min > self.bc_max {
            std::mem::swap(&mut self.bc_min, &mut self.bc_max);
        }
        self.bc_count = self.bc_count.clamp(1, 3);
        if self.bc_chars != "alnum" {
            self.bc_chars = "digits".into();
        }
        self.noread_pct = self.noread_pct.min(100);
        self.zero_pct = self.zero_pct.min(100);
        self.system = format!("{:<15.15}", self.system.trim());
        self.interval_ms = self.interval_ms.clamp(10, 86_400_000);
        if self.fixed.len() > 8192 {
            self.fixed.truncate(self.fixed.char_indices().nth(8192).map_or(self.fixed.len(), |(i, _)| i));
        }
        self
    }
}

/// Small, fast PRNG (xorshift64*). Good enough for test data.
pub struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9);
        Rng(t | 1)
    }
    #[cfg(test)]
    pub fn seeded(s: u64) -> Self {
        Rng(s | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// 0.0 ..= 1.0
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / ((1u64 << 53) - 1) as f64
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn int(&mut self, a: u32, b: u32) -> u32 {
        a + (self.next() % (b - a + 1) as u64) as u32
    }
    fn chance(&mut self, pct: u32) -> bool {
        pct > 0 && (self.next() % 100) < pct as u64
    }
}

pub struct Gen {
    pub rng: Rng,
    /// number of the next message (1, 2, 3 ...)
    pub seq: u64,
}

impl Gen {
    pub fn new() -> Self {
        Gen { rng: Rng::new(), seq: 1 }
    }

    /// Builds the next message. Returns the bytes to send.
    pub fn next(&mut self, c: &GenCfg) -> Vec<u8> {
        let n = self.seq;
        self.seq += 1;
        let body: Vec<u8> = match c.mode.as_str() {
            "Fixed string" => {
                let t = chrono::Local::now().format("%H:%M:%S").to_string();
                crate::ctl::expand(&c.fixed.replace("{n}", &n.to_string()).replace("{time}", &t))
            }
            "FedEx ADC 3.3.1" => self.fedex(c, n).into_bytes(),
            mode => {
                let (l, w, h, wt) = self.dims(c);
                match mode {
                    "Dims Only" => format!("L:{l:06.1} | W:{w:05.1} | H:{h:05.1}"),
                    "Volume MID" => format!("{l:06.1}   {w:05.1}  {h:05.1}"),
                    _ => format!("L:{l:06.1} | W:{w:05.1} | H:{h:05.1} | Weight:{wt:05.1}"),
                }
                .into_bytes()
            }
        };
        frame(body, &c.ending)
    }

    fn dims(&mut self, c: &GenCfg) -> (f64, f64, f64, f64) {
        if self.rng.chance(c.zero_pct) {
            return (0.0, 0.0, 0.0, 0.0);
        }
        // round to the 0.1 / 0.01 that the formats carry, so values stay in range
        let r = |v: f64| (v * 100.0).round() / 100.0;
        (
            r(self.rng.between(c.len_min, c.len_max)),
            r(self.rng.between(c.wid_min, c.wid_max)),
            r(self.rng.between(c.hgt_min, c.hgt_max)),
            r(self.rng.between(c.wt_min, c.wt_max)),
        )
    }

    fn barcode(&mut self, c: &GenCfg) -> String {
        const DIGITS: &[u8] = b"0123456789";
        const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let set = if c.bc_chars == "alnum" { ALNUM } else { DIGITS };
        let len = self.rng.int(c.bc_min, c.bc_max) as usize;
        (0..len).map(|_| set[(self.rng.next() % set.len() as u64) as usize] as char).collect()
    }

    /// FedEx ADC 3.3.1 SE telegram (layout as validated in Term Pro's parser).
    fn fedex(&mut self, c: &GenCfg, n: u64) -> String {
        let (l, w, h, wt) = self.dims(c);
        let pkg: String = std::iter::once("69".to_string())
            .chain((0..13).map(|_| (b'0' + (self.rng.next() % 10) as u8) as char).map(String::from))
            .collect();
        let mut b = String::from("SE");
        b += &c.system; // 15
        b += "S";
        b += &format!("{:06}", n % 1_000_000);
        b += &format!("{pkg:<15}");
        b += &format!("{:<10}", "HLC0000002");
        b += &format!("{:<15}", "GBZFCAST1DIM001");
        b += &format!("{:<5}", "OK");
        b += &format!("{l:06.2}{w:06.2}{h:06.2}");
        b += "CM";
        b += "00000000";
        b += "10";
        b += "1";
        b += &" ".repeat(25);
        b += &format!("{:<15}", "GBZFCAST1SCL001");
        b += &format!("{:<5}", "OK");
        b += &format!("{wt:06.2}");
        b += "KG";
        b += "00";
        b += &" ".repeat(25);
        b += "Y  N S";
        b += &chrono::Local::now().format("%Y%m%d%H%M%S%3f").to_string();
        b += "+000000N";
        // barcode block: <block length><entry>... ; entry = AIM id(3) + "99" + length(4) + data
        let mut block = String::new();
        if self.rng.chance(c.noread_pct) {
            block += "]UN000011?NOCODE";
        } else {
            for _ in 0..c.bc_count {
                let data = self.barcode(c);
                block += &format!("]C199{:04}{data}", data.len() + 4);
            }
        }
        b += &format!("{:04}", block.len() + 4);
        b += &block;
        format!("{:04}{b}", b.len() + 4)
    }
}

fn frame(mut body: Vec<u8>, ending: &str) -> Vec<u8> {
    match ending {
        "cr" => body.push(b'\r'),
        "lf" => body.push(b'\n'),
        "crlf" => body.extend_from_slice(b"\r\n"),
        "stxetx" => {
            body.insert(0, 2);
            body.push(3);
        }
        "crlf_wrap" => {
            body.insert(0, b'\r');
            body.push(b'\n');
        }
        _ => {}
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn cfg(mode: &str, ending: &str) -> GenCfg {
        GenCfg { mode: mode.into(), ending: ending.into(), ..GenCfg::default() }.sanitized()
    }
    fn unframe(b: Vec<u8>) -> String {
        String::from_utf8(b).unwrap().trim_matches(|c| c == '\r' || c == '\n' || c == '\u{2}' || c == '\u{3}').to_string()
    }

    #[test]
    fn dims_formats_parse() {
        let mut g = Gen { rng: Rng::seeded(7), seq: 1 };
        for _ in 0..200 {
            let m = unframe(g.next(&cfg("Dims & Weight", "crlf")));
            let p = parse("Dims & Weight", &m).expect(&m);
            assert!(p.values["weight"].parse::<f64>().unwrap() <= 30.0, "{m}");
            let m = unframe(g.next(&cfg("Dims Only", "crlf")));
            assert!(parse("Dims Only", &m).is_some(), "{m}");
            let m = unframe(g.next(&cfg("Volume MID", "crlf_wrap")));
            let p = parse("Volume MID", &m).expect(&m);
            let l: f64 = p.values["length"].parse().unwrap();
            assert!((10.0..=120.0).contains(&l), "{m}");
        }
    }

    #[test]
    fn fedex_parses_with_random_barcodes() {
        let mut g = Gen { rng: Rng::seeded(42), seq: 1 };
        for (min, max, count) in [(1, 1, 1), (50, 50, 1), (1, 50, 3), (12, 20, 2)] {
            let c = GenCfg { bc_min: min, bc_max: max, bc_count: count, bc_chars: "alnum".into(), ..cfg("FedEx ADC 3.3.1", "stxetx") }.sanitized();
            for _ in 0..100 {
                let raw = g.next(&c);
                assert_eq!(raw[0], 2);
                assert_eq!(*raw.last().unwrap(), 3);
                let m = unframe(raw);
                let p = parse("FedEx ADC 3.3.1", &m).expect(&m);
                assert!(p.good, "{m}");
                assert_eq!(p.values["system"], "GBZFCAST1CWC001");
                assert_eq!(p.values["package"].len(), 15);
                for i in 1..=3 {
                    let bc = &p.values[&format!("bc{i}")];
                    if i <= count as usize {
                        assert!((min as usize..=max as usize).contains(&bc.len()), "bc{i}={bc} in {m}");
                    } else {
                        assert!(bc.is_empty());
                    }
                }
                let l: f64 = p.values["length"].parse().unwrap(); // mm
                assert!((100.0..=1200.0).contains(&l), "{m}");
                let wt: f64 = p.values["weight"].parse().unwrap(); // g
                assert!((100.0..=30000.0).contains(&wt), "{m}");
            }
        }
    }

    #[test]
    fn fedex_no_read_and_zero_dims() {
        let mut g = Gen { rng: Rng::seeded(3), seq: 1 };
        let c = GenCfg { noread_pct: 100, zero_pct: 100, ..cfg("FedEx ADC 3.3.1", "stxetx") };
        let p = parse("FedEx ADC 3.3.1", &unframe(g.next(&c))).unwrap();
        assert!(!p.good);
        assert_eq!(p.values["bc1"], "?NOCODE");
        assert_eq!(p.values["length"], "0");
    }

    #[test]
    fn fixed_string_tokens_and_counter() {
        let mut g = Gen { rng: Rng::seeded(1), seq: 1 };
        let c = GenCfg { fixed: "<STX>msg {n}<ETX>".into(), ..cfg("Fixed string", "none") };
        assert_eq!(g.next(&c), b"\x02msg 1\x03");
        assert_eq!(g.next(&c), b"\x02msg 2\x03");
        let c = GenCfg { fixed: "test".into(), ..cfg("Fixed string", "crlf") };
        assert_eq!(g.next(&c), b"test\r\n");
    }

    #[test]
    fn sanitize_clamps() {
        let c = GenCfg { bc_min: 0, bc_max: 99, len_min: 5000.0, len_max: -3.0, interval_ms: 0, ..GenCfg::default() }.sanitized();
        assert_eq!((c.bc_min, c.bc_max), (1, 50));
        assert_eq!((c.len_min, c.len_max), (0.0, 999.9));
        assert_eq!(c.interval_ms, 10);
    }
}
