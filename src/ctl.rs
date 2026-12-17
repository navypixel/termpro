//! Control-character helpers shared by Term Pro and Term Pro Diagnostics.
//!
//! Send boxes accept tokens such as `<STX>`, `<ETX>`, `<CR>`, `<LF>` (any
//! ASCII control name, any case) or `<0x1B>` and send the matching byte.
//! Anything else in angle brackets is sent as typed.

pub const NAMES: [&str; 32] = [
    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SO", "SI",
    "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
];

fn token_byte(tok: &str) -> Option<u8> {
    let t = tok.to_ascii_uppercase();
    if let Some(h) = t.strip_prefix("0X") {
        if (1..=2).contains(&h.len()) {
            return u8::from_str_radix(h, 16).ok();
        }
        return None;
    }
    match t.as_str() {
        "TAB" => Some(9),
        "DEL" => Some(127),
        _ => NAMES.iter().position(|n| *n == t).map(|i| i as u8),
    }
}

/// Expands `<STX>`-style tokens to bytes.
pub fn expand(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.extend_from_slice(rest[..i].as_bytes());
        let after = &rest[i + 1..];
        match after.find('>') {
            Some(j) if j <= 6 => match token_byte(&after[..j]) {
                Some(b) => {
                    out.push(b);
                    rest = &after[j + 1..];
                    continue;
                }
                None => out.push(b'<'),
            },
            _ => out.push(b'<'),
        }
        rest = after;
    }
    out.extend_from_slice(rest.as_bytes());
    out
}

/// One-line, printable form for log files: control characters become <NAME>.
pub fn printable(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        let n = c as u32;
        if n < 32 {
            s.push('<');
            s.push_str(NAMES[n as usize]);
            s.push('>');
        } else if n == 127 {
            s.push_str("<DEL>");
        } else {
            s.push(c);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        assert_eq!(expand("<stx>test<ETX>"), b"\x02test\x03");
        assert_eq!(expand("a<CR><LF>"), b"a\r\n");
        assert_eq!(expand("<0x1b>x<0X7F>"), b"\x1bx\x7f");
        assert_eq!(expand("1 < 2 > 0 <b>"), b"1 < 2 > 0 <b>");
        assert_eq!(expand("<<STX>"), b"<\x02");
        assert_eq!(printable("\x02a\r\n"), "<STX>a<CR><LF>");
    }
}
