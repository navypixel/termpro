//! Parsers for SICK DWS strings and FedEx ADC "SE" telegrams.
//! Direct port of the validated C# v3.5 logic, with these fixes:
//!   * a negative barcode length field no longer crashes the app
//!   * offsets are counted in characters, so non-ASCII bytes cannot
//!     shift the fixed-position fields

use regex::{Captures, Regex};
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Parsed {
    pub values: HashMap<String, String>,
    pub good: bool,
    pub fedex: bool,
}

struct Res {
    dw: Regex,
    d: Regex,
    volmid: Regex,
    se_find: Regex,
    elide: Regex,
    aim: Regex,
    dims: Regex,
    wt: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| Res {
        dw: Regex::new(
            r"(?i)L:\s*([0-9.]+)\s*\|\s*W:\s*([0-9.]+)\s*\|\s*H:\s*([0-9.]+)\s*\|\s*Weight:\s*([0-9.]+)",
        )
        .unwrap(),
        d: Regex::new(r"(?i)L:\s*([0-9.]+)\s*\|\s*W:\s*([0-9.]+)\s*\|\s*H:\s*([0-9.]+)").unwrap(),
        // SICK SIM "Volume MID": three zero-padded decimals (cm), CR ... LF framed
        volmid: Regex::new(r"^\s*([0-9]{1,6}\.[0-9])\s+([0-9]{1,5}\.[0-9])\s+([0-9]{1,5}\.[0-9])\s*$")
            .unwrap(),
        se_find: Regex::new(r"[0-9]{4}SE").unwrap(),
        elide: Regex::new(r"<[0-9]{1,4}>").unwrap(),
        aim: Regex::new(r"\]([A-Za-z])([0-9A-Za-z])").unwrap(),
        dims: Regex::new(r"([0-9 .]{6})([0-9 .]{6})([0-9 .]{6})(CM|IN)").unwrap(),
        wt: Regex::new(r"([0-9 .]{6})(KG|LB)").unwrap(),
    })
}

pub fn parse(mode: &str, body: &str) -> Option<Parsed> {
    let r = res();
    match mode {
        "FedEx ADC 3.3.1" => parse_fedex_se(body),
        "Dims & Weight" => r.dw.captures(body).map(|c| simple(&c, &["length", "width", "height", "weight"])),
        "Volume MID" => r.volmid.captures(body.trim()).map(|c| simple(&c, &["length", "width", "height"])),
        _ => r.d.captures(body).map(|c| simple(&c, &["length", "width", "height"])),
    }
}

fn simple(c: &Captures, keys: &[&str]) -> Parsed {
    let mut values = HashMap::new();
    for (i, k) in keys.iter().enumerate() {
        values.insert(k.to_string(), c.get(i + 1).map_or("", |m| m.as_str()).to_string());
    }
    Parsed { values, good: true, fedex: false }
}

/// Substring by character position; out-of-range parts are simply empty.
fn sub(c: &[char], start: i64, len: i64) -> String {
    if start < 0 || len <= 0 || start as usize >= c.len() {
        return String::new();
    }
    let s = start as usize;
    let e = (s + len as usize).min(c.len());
    c[s..e].iter().collect()
}

fn num(raw: &str, factor: f64) -> String {
    match raw.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => format!("{}", (v * factor).round() as i64),
        _ => String::new(),
    }
}

fn char_index(s: &str, byte_idx: usize) -> i64 {
    s[..byte_idx].chars().count() as i64
}

fn blank_fedex(c: &[char]) -> HashMap<String, String> {
    let adc = sub(c, 6, 15);
    let mut v = HashMap::new();
    v.insert("facility".into(), adc.chars().take(6).collect::<String>().trim().to_string());
    v.insert("system".into(), adc.trim().to_string());
    v.insert("package".into(), sub(c, 28, 15).trim().to_string());
    for k in ["length", "width", "height", "weight", "bc1", "bc2", "bc3"] {
        v.insert(k.into(), String::new());
    }
    v
}

fn is_good_code(bid: &str, data: &str) -> bool {
    !data.is_empty() && !data.starts_with("?NOCODE") && bid != "]UN"
}

pub fn parse_fedex_se(body: &str) -> Option<Parsed> {
    let r = res();
    let mut b = body.to_string();
    {
        let c: Vec<char> = b.chars().collect();
        if c.len() < 6 || sub(&c, 4, 2) != "SE" {
            let m = r.se_find.find(&b)?;
            b = b[m.start()..].to_string();
        }
    }
    if let Some(m) = r.elide.find(&b) {
        b.truncate(m.start()); // drop the log-truncation marker "<139>"
    }
    let c: Vec<char> = b.chars().collect();
    if c.len() < 28 || sub(&c, 4, 2) != "SE" {
        return None;
    }
    let unit = sub(&c, 91, 2);
    if c.len() < 93 || (unit != "CM" && unit != "IN") {
        return Some(parse_heuristic(&b, &c));
    }

    let df = if unit == "IN" { 25.4 } else { 10.0 };
    let wf = if c.len() >= 157 && sub(&c, 155, 2) == "LB" { 453.59237 } else { 1000.0 };
    let mut v = blank_fedex(&c);
    v.insert("length".into(), num(&sub(&c, 73, 6), df));
    v.insert("width".into(), num(&sub(&c, 79, 6), df));
    v.insert("height".into(), num(&sub(&c, 85, 6), df));
    if c.len() >= 157 {
        v.insert("weight".into(), num(&sub(&c, 149, 6), wf));
    }

    let mut good = false;
    let (mut pos, mut n) = (219i64, 0);
    let len = c.len() as i64;
    while pos + 9 <= len && n < 3 {
        let bid = sub(&c, pos, 3);
        let dlen: i64 = match sub(&c, pos + 5, 4).trim().parse() {
            Ok(d) if d >= 0 => d,
            _ => break,
        };
        let data = sub(&c, pos + 9, (dlen - 4).max(0)).trim().to_string();
        n += 1;
        if is_good_code(&bid, &data) {
            good = true;
        }
        v.insert(format!("bc{n}"), data);
        pos += dlen + 5;
    }
    Some(Parsed { values: v, good, fedex: true })
}

/// Anchor-based fallback for protocol versions with different offsets.
fn parse_heuristic(b: &str, c: &[char]) -> Parsed {
    let r = res();
    let mut v = blank_fedex(c);
    if c.len() < 43 {
        v.insert("package".into(), String::new());
    }
    let dm = r.dims.captures(b);
    if let Some(dm) = &dm {
        let f = if &dm[4] == "IN" { 25.4 } else { 10.0 };
        v.insert("length".into(), num(&dm[1], f));
        v.insert("width".into(), num(&dm[2], f));
        v.insert("height".into(), num(&dm[3], f));
    }
    let from = dm.as_ref().map_or(0, |m| m.get(0).unwrap().end());
    if let Some(wm) = r.wt.captures_at(b, from) {
        let f = if &wm[2] == "LB" { 453.59237 } else { 1000.0 };
        v.insert("weight".into(), num(&wm[1], f));
    }

    let mut good = false;
    let mut n = 0;
    for m in r.aim.find_iter(b) {
        if n >= 3 {
            break;
        }
        let pos = char_index(b, m.start());
        let bid = sub(c, pos, 3);
        let len_field = sub(c, pos + 5, 4);
        let data = match len_field.parse::<i64>() {
            Ok(d) if len_field.chars().count() == 4 && d >= 0 => sub(c, pos + 9, (d - 4).max(0)),
            _ => {
                let rest: String = c.iter().skip(pos as usize + 1).collect();
                let nxt = rest.find(']').map(|i| char_index(&rest, i) + pos + 1);
                match nxt {
                    Some(e) => sub(c, pos + 3, e - pos - 3),
                    None => sub(c, pos + 3, c.len() as i64),
                }
            }
        }
        .trim()
        .to_string();
        n += 1;
        if is_good_code(&bid, &data) {
            good = true;
        }
        v.insert(format!("bc{n}"), data);
    }
    Parsed { values: v, good, fedex: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad_r(s: &str, n: usize) -> String {
        format!("{s:<n$}")
    }
    fn pad_l(s: &str, n: usize) -> String {
        format!("{s:>n$}")
    }

    fn build_se(dims: [&str; 3], wt: &str, bc: &str) -> String {
        let mut b = String::from("SE");
        b += "GBZFCAST1CWC001";
        b += "S";
        b += "000043";
        b += &pad_r("690000000000002", 15);
        b += &pad_r("HLC0000002", 10);
        b += &pad_r("GBZFCAST1DIM001", 15);
        b += &pad_r("OK", 5);
        for d in dims {
            b += &pad_l(d, 6);
        }
        b += "CM";
        b += "00000000";
        b += "10";
        b += "1";
        b += &pad_r("", 25);
        b += &pad_r("GBZFCAST1SCL001", 15);
        b += &pad_r("OK", 5);
        b += &pad_l(wt, 6);
        b += "KG";
        b += "00";
        b += &pad_r("", 25);
        b += "Y  N S20260612120000123+010000N";
        b += &format!("{:04}", bc.len() + 4);
        b += bc;
        format!("{:04}{}", b.len() + 4, b)
    }

    #[test]
    fn fedex_good_read() {
        let se = build_se(["023.50", "040.00", "030.00"], "012.40", "]C19900269612019012345612345688");
        let p = parse("FedEx ADC 3.3.1", &se).unwrap();
        assert!(p.fedex && p.good);
        assert_eq!(p.values["facility"], "GBZFCA");
        assert_eq!(p.values["system"], "GBZFCAST1CWC001");
        assert_eq!(p.values["package"], "690000000000002");
        assert_eq!(p.values["length"], "235");
        assert_eq!(p.values["width"], "400");
        assert_eq!(p.values["height"], "300");
        assert_eq!(p.values["weight"], "12400");
        assert_eq!(p.values["bc1"], "9612019012345612345688");
    }

    #[test]
    fn fedex_no_read() {
        let se = build_se(["0.0000", "0.0000", "0.0000"], "00.000", "]UN000011?NOCODE");
        let p = parse("FedEx ADC 3.3.1", &se).unwrap();
        assert!(!p.good);
        assert_eq!(p.values["length"], "0");
        assert_eq!(p.values["bc1"], "?NOCODE");
    }

    #[test]
    fn negative_barcode_length_does_not_panic() {
        let se = build_se(["023.50", "040.00", "030.00"], "012.40", "]C199-999XXXX");
        let p = parse("FedEx ADC 3.3.1", &se).unwrap();
        assert_eq!(p.values["bc1"], "");
    }

    #[test]
    fn fedex_from_log_line_with_truncation() {
        let line = "2021-08-04T14:35:14.477: INFO: HLC@ETH1.HOST1;TCPIPServer.transmit;192.168.0.116:56451;;message;;0239SEGBZFCAST1CWC001C000005                       -1GBZFCAST1DIM001 00000039.50030.50020.5CM0000<139>456";
        let p = parse("FedEx ADC 3.3.1", line).unwrap();
        assert!(p.fedex);
        assert_eq!(p.values["system"], "GBZFCAST1CWC001");
        assert_eq!(p.values["length"], "395");
        assert_eq!(p.values["width"], "305");
        assert_eq!(p.values["height"], "205");
    }

    #[test]
    fn dims_and_volume_mid() {
        let p = parse("Dims & Weight", "L:0600 | W:0400 | H:0300 | Weight:12500").unwrap();
        assert_eq!(p.values["weight"], "12500");
        let p = parse("Volume MID", "0039.5   030.5  020.5").unwrap();
        assert_eq!(p.values["length"], "0039.5");
        assert!(parse("Dims Only", "garbage").is_none());
    }
}
