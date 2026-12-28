//! Protocols: small JSON files (`*.tpprotocol`) that teach the Parser a message
//! format. Shared by Term Pro (parses) and Diagnostics (generates test data).
//!
//! A protocol file is data only. It can describe a pattern or fixed character
//! positions, or switch on an engine that is built in to the app; it can never
//! run anything. Every file is checked, and its own sample messages are
//! parsed, before it is accepted. The format is described in protocols/README.md.

#![allow(dead_code)] // each binary uses its own half

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::parser;

pub const FOLDER: &str = "TermPro.protocols";
pub const EXT: &str = "tpprotocol";
/// Newest file format this app understands.
const FORMAT: u32 = 1;
const MAX_FILE: u64 = 256 * 1024;
const ENDINGS: [&str; 6] = ["none", "cr", "lf", "crlf", "stxetx", "crlf_wrap"];
const SIM_XML: [&str; 3] = ["dims-weight", "dims-only", "volume-mid"];

/// Protocols that come with the app. They are only used once added.
const INCLUDED: [&str; 4] = [
    include_str!("../protocols/dims-weight.tpprotocol"),
    include_str!("../protocols/dims-only.tpprotocol"),
    include_str!("../protocols/volume-mid.tpprotocol"),
    include_str!("../protocols/fedex-adc.tpprotocol"),
];

/// Parser mode names saved by v1.0.0 -> protocol ids.
pub fn legacy_id(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "Dims & Weight" => "dims-weight",
        "Dims Only" => "dims-only",
        "Volume MID" => "volume-mid",
        "FedEx ADC 3.3.1" => "fedex-adc",
        _ => return None,
    })
}

// ---------------------------------------------------------------- file format

#[derive(Clone, Deserialize)]
pub struct Def {
    format: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// heading of the details pane, e.g. "Dimension data"
    #[serde(default)]
    pub title: String,
    parse: ParseDef,
    pub fields: Vec<Field>,
    /// turns on GOOD READ / NO READ and the read rate
    #[serde(default)]
    read: Option<ReadRule>,
    #[serde(default)]
    pub sim_xml: Option<String>,
    #[serde(default)]
    pub generate: Option<Generate>,
    samples: Vec<Sample>,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ParseDef {
    /// a regular expression; each field is a named group
    Pattern { pattern: String },
    /// characters at fixed positions, counted from the start of the message
    /// or from the first match of `find`
    Fixed {
        #[serde(default)]
        find: Option<String>,
        #[serde(default)]
        min_length: Option<usize>,
    },
    /// a parser compiled in to the app
    Builtin { engine: String },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub numeric: bool,
    #[serde(default, skip_serializing)]
    start: Option<usize>,
    #[serde(default, skip_serializing)]
    length: Option<usize>,
    /// multiply the number by this
    #[serde(default, skip_serializing)]
    scale: Option<f64>,
    /// decimals to keep when the number is converted
    #[serde(default, skip_serializing)]
    decimals: Option<usize>,
    /// where the unit is, and what to multiply by for each one
    #[serde(default, skip_serializing)]
    unit: Option<Unit>,
}

#[derive(Clone, Deserialize)]
struct Unit {
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    start: Option<usize>,
    #[serde(default)]
    length: Option<usize>,
    factors: HashMap<String, f64>,
}

#[derive(Clone, Deserialize)]
struct ReadRule {
    /// a message is a NO READ when this field is empty or starts with one of `no_read`
    field: String,
    #[serde(default)]
    no_read: Vec<String>,
}

/// How Diagnostics makes test messages for this protocol.
#[derive(Clone, Deserialize)]
pub struct Generate {
    #[serde(default)]
    pub template: String,
    pub ending: String,
    /// sent in place of {barcode} for a no-read
    #[serde(default)]
    pub no_read: String,
}

#[derive(Clone, Deserialize)]
struct Sample {
    message: String,
    expect: HashMap<String, String>,
    #[serde(default)]
    good: Option<bool>,
}

// ---------------------------------------------------------------- compiled form

enum Engine {
    Pattern(Regex),
    Fixed { find: Option<Regex>, min_length: usize },
    FedexSe,
}

pub enum Part {
    Text(String),
    /// name, minimum width, pad with zeros, decimals
    Num(String, usize, bool, usize),
    Barcode,
    Seq,
    Time,
}

pub struct Protocol {
    pub def: Def,
    engine: Engine,
    pub template: Vec<Part>,
}

fn safe_id(s: &str, dash: bool) -> bool {
    (1..=40).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || (dash && c == '-') || (!dash && c == '_'))
}

/// Device names Windows will not use as a file name, whatever the extension.
fn reserved(s: &str) -> bool {
    matches!(s, "con" | "prn" | "aux" | "nul")
        || (s.len() == 4 && (s.starts_with("com") || s.starts_with("lpt")) && s.ends_with(|c: char| c.is_ascii_digit()))
}

fn regex(what: &str, p: &str) -> Result<Regex, String> {
    RegexBuilder::new(p).size_limit(1 << 20).build().map_err(|e| format!("The {what} is not valid: {e}"))
}

fn text(what: &str, s: &str, min: usize, max: usize) -> Result<(), String> {
    let n = s.trim().chars().count();
    if n < min || n > max || s.chars().any(char::is_control) {
        return Err(format!("The {what} must be {min} to {max} characters of plain text."));
    }
    Ok(())
}

/// "{length:06.1}" style tokens.
fn parse_template(t: &str) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        if i > 0 {
            parts.push(Part::Text(rest[..i].into()));
        }
        let end = rest[i..].find('}').ok_or("The test message template has a { without a }.")? + i;
        let tok = &rest[i + 1..end];
        let (name, spec) = tok.split_once(':').unwrap_or((tok, ""));
        let bad = || format!("The test message template has an unknown token {{{tok}}}.");
        parts.push(match name {
            "length" | "width" | "height" | "weight" => {
                let (w, d) = spec.split_once('.').unwrap_or((spec, "1"));
                let width = if w.is_empty() { 0 } else { w.parse().map_err(|_| bad())? };
                let dec: usize = d.parse().map_err(|_| bad())?;
                if width > 20 || dec > 6 {
                    return Err(bad());
                }
                Part::Num(name.into(), width, w.starts_with('0'), dec)
            }
            "barcode" if spec.is_empty() => Part::Barcode,
            "n" if spec.is_empty() => Part::Seq,
            "time" if spec.is_empty() => Part::Time,
            _ => return Err(bad()),
        });
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest.into()));
    }
    Ok(parts)
}

/// Characters start..start+len of the message, shorter if it ends early.
fn cut(c: &[char], start: usize, len: usize) -> String {
    c.iter().skip(start).take(len).collect()
}

impl Protocol {
    /// Reads and checks a protocol file, including its own samples.
    pub fn from_text(s: &str) -> Result<Protocol, String> {
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }
        let s = s.trim_start_matches('\u{feff}');
        let head: Head = serde_json::from_str(s).map_err(|_| "This is not a Term Pro protocol file.".to_string())?;
        if head.format > FORMAT {
            return Err("This protocol needs a newer version of Term Pro.".into());
        }
        let def: Def = serde_json::from_str(s).map_err(|e| format!("The protocol file has a mistake: {e}"))?;
        let p = Self::compile(def)?;
        p.self_test()?;
        Ok(p)
    }

    fn compile(def: Def) -> Result<Protocol, String> {
        if def.format == 0 {
            return Err("The format number must be 1.".into());
        }
        if !safe_id(&def.id, true) || reserved(&def.id) {
            return Err("The id must be 1 to 40 lower-case letters, digits or dashes, starting with a letter.".into());
        }
        text("name", &def.name, 1, 60)?;
        text("version", &def.version, 1, 20)?;
        text("author", &def.author, 0, 80)?;
        text("description", &def.description, 0, 300)?;
        text("title", &def.title, 0, 60)?;
        if !(1..=40).contains(&def.fields.len()) {
            return Err("A protocol needs 1 to 40 fields.".into());
        }
        let mut seen = HashSet::new();
        for f in &def.fields {
            if !safe_id(&f.id, false) || !seen.insert(f.id.as_str()) {
                return Err(format!("The field id \"{}\" is not valid or is used twice.", f.id));
            }
            text("field label", &f.label, 1, 40)?;
            let factors = f.unit.iter().flat_map(|u| u.factors.values());
            if f.scale.iter().chain(factors).any(|v| !v.is_finite()) || f.decimals.unwrap_or(0) > 6 {
                return Err(format!("The conversion of field \"{}\" is not valid.", f.id));
            }
        }
        let engine = match &def.parse {
            ParseDef::Pattern { pattern } => {
                let r = regex("pattern", pattern)?;
                let has = |g: &str| r.capture_names().flatten().any(|n| n == g);
                for f in &def.fields {
                    if !has(&f.id) {
                        return Err(format!("The pattern has no group named \"{}\".", f.id));
                    }
                    if let Some(u) = &f.unit {
                        if !u.group.as_deref().map_or(false, has) {
                            return Err(format!("The unit of field \"{}\" must name a group in the pattern.", f.id));
                        }
                    }
                }
                Engine::Pattern(r)
            }
            ParseDef::Fixed { find, min_length } => {
                let mut end = 0;
                let mut pos = |id: &str, s: Option<usize>, l: Option<usize>| match (s, l) {
                    (Some(s), Some(l)) if s <= 100_000 && (1..=10_000).contains(&l) => {
                        end = end.max(s + l);
                        Ok(())
                    }
                    _ => Err(format!("Field \"{id}\" needs a start and a length.")),
                };
                for f in &def.fields {
                    pos(&f.id, f.start, f.length)?;
                    if let Some(u) = &f.unit {
                        pos(&f.id, u.start, u.length)?;
                    }
                }
                let min_length = min_length.unwrap_or(end).max(1);
                Engine::Fixed { find: find.as_deref().map(|p| regex("find pattern", p)).transpose()?, min_length }
            }
            ParseDef::Builtin { engine } if engine == "fedex-se" => {
                const KEYS: [&str; 10] =
                    ["facility", "system", "package", "length", "width", "height", "weight", "bc1", "bc2", "bc3"];
                if let Some(f) = def.fields.iter().find(|f| !KEYS.contains(&f.id.as_str())) {
                    return Err(format!("The FedEx parser has no field \"{}\".", f.id));
                }
                Engine::FedexSe
            }
            ParseDef::Builtin { .. } => return Err("This protocol needs a newer version of Term Pro.".into()),
        };
        if let Some(r) = &def.read {
            if !def.fields.iter().any(|f| f.id == r.field) {
                return Err(format!("The read rule uses an unknown field \"{}\".", r.field));
            }
        }
        if def.sim_xml.as_deref().map_or(false, |x| !SIM_XML.contains(&x)) {
            return Err("This protocol needs a newer version of Term Pro.".into());
        }
        let mut template = Vec::new();
        if let Some(g) = &def.generate {
            if !ENDINGS.contains(&g.ending.as_str()) {
                return Err(format!("Unknown message ending \"{}\".", g.ending));
            }
            template = parse_template(&g.template)?;
            if template.is_empty() && !matches!(engine, Engine::FedexSe) {
                return Err("The test message template is empty.".into());
            }
        }
        if !(1..=50).contains(&def.samples.len()) {
            return Err("A protocol needs 1 to 50 sample messages, so it can be tested.".into());
        }
        Ok(Protocol { def, engine, template })
    }

    fn self_test(&self) -> Result<(), String> {
        for (i, s) in self.def.samples.iter().enumerate() {
            let n = i + 1;
            let p = self.parse(&s.message).ok_or(format!("Sample {n} does not match the protocol."))?;
            for (k, want) in &s.expect {
                let got = p.values.get(k).ok_or(format!("Sample {n} expects an unknown field \"{k}\"."))?;
                if got != want {
                    return Err(format!("Sample {n}: {k} should be \"{want}\" but is \"{got}\"."));
                }
            }
            if s.good.map_or(false, |g| g != p.good) {
                return Err(format!("Sample {n} gives the wrong good / no-read result."));
            }
        }
        Ok(())
    }

    pub fn is_fedex(&self) -> bool {
        matches!(self.engine, Engine::FedexSe)
    }

    /// Whether messages are marked GOOD READ / NO READ.
    pub fn has_result(&self) -> bool {
        self.is_fedex() || self.def.read.is_some()
    }

    /// Parses one message (framing already removed). None = not this format.
    pub fn parse(&self, body: &str) -> Option<parser::Parsed> {
        let mut values = HashMap::new();
        match &self.engine {
            Engine::FedexSe => return parser::parse_fedex_se(body),
            Engine::Pattern(r) => {
                let c = r.captures(body)?;
                let get = |g: &str| c.name(g).map_or("", |m| m.as_str());
                for f in &self.def.fields {
                    let unit = f.unit.as_ref().and_then(|u| u.group.as_deref()).map(get);
                    values.insert(f.id.clone(), convert(f, get(&f.id), unit));
                }
            }
            Engine::Fixed { find, min_length } => {
                let from = match find {
                    Some(r) => r.find(body)?.start(),
                    None => 0,
                };
                let c: Vec<char> = body[from..].chars().collect();
                if c.len() < *min_length {
                    return None;
                }
                for f in &self.def.fields {
                    let raw = cut(&c, f.start?, f.length?);
                    let unit = match &f.unit {
                        Some(u) => Some(cut(&c, u.start?, u.length?)),
                        None => None,
                    };
                    values.insert(f.id.clone(), convert(f, &raw, unit.as_deref()));
                }
            }
        }
        let good = self.def.read.as_ref().map_or(true, |r| {
            let v = &values[&r.field];
            !v.is_empty() && !r.no_read.iter().any(|n| !n.is_empty() && v.starts_with(n.as_str()))
        });
        Some(parser::Parsed { values, good })
    }
}

/// Text fields are trimmed. Fields with a scale, unit or decimals are numbers:
/// one that can't be read, or has an unknown unit, is left empty, not guessed.
fn convert(f: &Field, raw: &str, unit: Option<&str>) -> String {
    let raw = raw.trim();
    if f.scale.is_none() && f.unit.is_none() && f.decimals.is_none() {
        return raw.to_string();
    }
    let mut factor = f.scale.unwrap_or(1.0);
    if let Some(u) = &f.unit {
        match u.factors.get(unit.unwrap_or("").trim()) {
            Some(x) => factor *= x,
            None => return String::new(),
        }
    }
    match raw.parse::<f64>() {
        Ok(v) if (v * factor).is_finite() => format!("{:.*}", f.decimals.unwrap_or(0), v * factor),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- installed protocols

struct Item {
    proto: Arc<Protocol>,
    path: PathBuf,
}

#[derive(Clone, Serialize)]
pub struct LoadError {
    pub file: String,
    pub error: String,
}

pub struct Added {
    pub id: String,
    pub name: String,
    pub version: String,
    /// the version it took the place of
    pub replaced: Option<String>,
    /// false: the folder is read-only, so it is kept until the app closes
    pub saved: bool,
}

/// The protocols in the TermPro.protocols folder.
pub struct Store {
    dir: PathBuf,
    items: Vec<Item>,
    pub errors: Vec<LoadError>,
}

pub fn included() -> Vec<Protocol> {
    INCLUDED.iter().filter_map(|t| Protocol::from_text(t).ok()).collect()
}

fn read_file(path: &Path) -> Result<String, String> {
    let size = fs::metadata(path).map_err(|e| format!("Could not read the file: {e}"))?.len();
    if size > MAX_FILE {
        return Err("The file is too big to be a protocol.".into());
    }
    let b = fs::read(path).map_err(|e| format!("Could not read the file: {e}"))?;
    String::from_utf8(b).map_err(|_| "This is not a Term Pro protocol file.".into())
}

impl Store {
    pub fn open(dir: PathBuf) -> Store {
        let mut s = Store { dir, items: Vec::new(), errors: Vec::new() };
        let mut files: Vec<PathBuf> = fs::read_dir(&s.dir)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.retain(|p| p.is_file() && p.extension().map_or(false, |e| e.eq_ignore_ascii_case(EXT)));
        files.sort();
        for path in files {
            let res = read_file(&path).and_then(|t| Protocol::from_text(&t)).and_then(|p| match s.get(&p.def.id) {
                Some(o) => Err(format!("Another file already provides \"{}\".", o.def.name)),
                None => Ok(p),
            });
            match res {
                Ok(p) => s.items.push(Item { proto: Arc::new(p), path }),
                Err(error) => {
                    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    s.errors.push(LoadError { file, error });
                }
            }
        }
        s.sort();
        s
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|i| (i.proto.def.name.to_lowercase(), i.proto.def.id.clone()));
    }

    pub fn list(&self) -> Vec<Arc<Protocol>> {
        self.items.iter().map(|i| i.proto.clone()).collect()
    }

    pub fn get(&self, id: &str) -> Option<Arc<Protocol>> {
        self.items.iter().find(|i| i.proto.def.id == id).map(|i| i.proto.clone())
    }

    /// The folder is made on first start. Its presence means "already set up".
    pub fn create_folder(&self) {
        let _ = fs::create_dir_all(&self.dir);
    }

    /// Adds a protocol, or replaces the one with the same id.
    pub fn add_text(&mut self, content: &str) -> Result<Added, String> {
        let p = Protocol::from_text(content)?;
        let path = self.dir.join(format!("{}.{EXT}", p.def.id));
        let tmp = path.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&self.dir)?;
            fs::write(&tmp, content)?;
            fs::rename(&tmp, &path)
        };
        let saved = write().is_ok();
        if !saved {
            let _ = fs::remove_file(&tmp);
        }
        let mut added = Added {
            id: p.def.id.clone(),
            name: p.def.name.clone(),
            version: p.def.version.clone(),
            replaced: None,
            saved,
        };
        if let Some(i) = self.items.iter().position(|i| i.proto.def.id == p.def.id) {
            let old = self.items.remove(i);
            added.replaced = Some(old.proto.def.version.clone());
            // it may have been copied in by hand under another file name
            let same = old.path.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy());
            if saved && !same {
                let _ = fs::remove_file(&old.path);
            }
        }
        if saved {
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            self.errors.retain(|e| !e.file.eq_ignore_ascii_case(&file));
        }
        self.items.push(Item { proto: Arc::new(p), path });
        self.sort();
        Ok(added)
    }

    pub fn add_file(&mut self, path: &Path) -> Result<Added, String> {
        let t = read_file(path)?;
        self.add_text(&t)
    }

    pub fn add_included(&mut self, id: &str) -> Result<Added, String> {
        let t = INCLUDED
            .iter()
            .find(|t| Protocol::from_text(t).map_or(false, |p| p.def.id == id))
            .ok_or("That protocol does not come with this version of Term Pro.")?;
        self.add_text(t)
    }

    pub fn add_all_included(&mut self) {
        for t in INCLUDED {
            let _ = self.add_text(t);
        }
    }

    pub fn remove(&mut self, id: &str) -> Result<String, String> {
        let i = self.items.iter().position(|i| i.proto.def.id == id).ok_or("That protocol is not installed.")?;
        match fs::remove_file(&self.items[i].path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Could not remove the protocol file: {e}"));
            }
            _ => {}
        }
        Ok(self.items.remove(i).proto.def.name.clone())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn inc(id: &str) -> Protocol {
        included().into_iter().find(|p| p.def.id == id).unwrap()
    }
    fn err(s: &str) -> String {
        Protocol::from_text(s).err().expect("should be refused")
    }
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("termpro-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    const WEIGHT: &str = r#"{ "format": 1, "id": "scale-a", "name": "Scale A", "version": "1.0",
        "parse": { "type": "pattern", "pattern": "^WT\\s*(?P<weight>[0-9.]+)\\s*(?P<unit>kg|lb)$" },
        "fields": [ { "id": "weight", "label": "Weight (g)", "numeric": true,
            "unit": { "group": "unit", "factors": { "kg": 1000, "lb": 453.59237 } } } ],
        "samples": [ { "message": "WT 12.5 kg", "expect": { "weight": "12500" } },
                     { "message": "WT 1 lb", "expect": { "weight": "454" } } ] }"#;
    const FIXED: &str = r##"{ "format": 1, "id": "fixed-a", "name": "Fixed A", "version": "2",
        "parse": { "type": "fixed", "find": "#[0-9]" },
        "fields": [ { "id": "code", "label": "Code", "start": 1, "length": 8 },
                    { "id": "length", "label": "Length (mm)", "numeric": true, "start": 9, "length": 5, "scale": 10, "decimals": 1 } ],
        "read": { "field": "code", "no_read": ["00NOREAD"] },
        "generate": { "template": "#{barcode}{length:05.1}", "ending": "stxetx", "no_read": "00NOREAD" },
        "samples": [ { "message": "xx#12345678012.3", "expect": { "code": "12345678", "length": "123.0" }, "good": true },
                     { "message": "#00NOREAD000.0", "expect": { "length": "0.0" }, "good": false } ] }"##;

    #[test]
    fn included_protocols_are_valid() {
        for t in INCLUDED {
            if let Err(e) = Protocol::from_text(t) {
                panic!("{e}\n{t}");
            }
        }
        for m in ["Dims & Weight", "Dims Only", "Volume MID", "FedEx ADC 3.3.1"] {
            assert_eq!(inc(legacy_id(m).unwrap()).def.name, m);
        }
    }

    #[test]
    fn example_in_the_guide_works() {
        let guide = include_str!("../protocols/README.md").replace("\r\n", "\n");
        let json = guide.split("```json\n").nth(1).unwrap().split("```").next().unwrap();
        assert_eq!(Protocol::from_text(json).map_err(|e| panic!("{e}")).unwrap().def.id, "example-scale");
    }

    #[test]
    fn dims_and_volume_mid() {
        let p = inc("dims-weight").parse("L:0600 | W:0400 | H:0300 | Weight:12500").unwrap();
        assert_eq!(p.values["weight"], "12500");
        assert!(p.good);
        let p = inc("volume-mid").parse("0039.5   030.5  020.5").unwrap();
        assert_eq!(p.values["length"], "0039.5");
        assert!(inc("dims-only").parse("garbage").is_none());
    }

    #[test]
    fn patterns_fixed_positions_units_and_no_reads() {
        let w = Protocol::from_text(WEIGHT).unwrap();
        assert!(!w.has_result());
        assert!(w.parse("WT 5 oz").is_none());
        let f = Protocol::from_text(FIXED).unwrap();
        assert!(f.has_result());
        assert!(f.parse("#1234").is_none(), "too short");
        // positions are characters, not bytes
        assert_eq!(f.parse("é#1é345678001.0").unwrap().values["code"], "1é345678");
        assert_eq!(f.parse("#12345678abcde").unwrap().values["length"], "");
    }

    #[test]
    fn unknown_unit_is_left_empty() {
        let t = WEIGHT.replace("kg|lb", "kg|lb|oz");
        assert_eq!(Protocol::from_text(&t).unwrap().parse("WT 5 oz").unwrap().values["weight"], "");
    }

    #[test]
    fn bad_files_are_refused_with_a_reason() {
        assert!(err("hello").contains("not a Term Pro protocol"));
        assert!(err(r#"{"format": 2}"#).contains("newer version"));
        assert!(err(&WEIGHT.replace("scale-a", "../evil")).contains("id must be"));
        assert!(err(&WEIGHT.replace("scale-a", "nul")).contains("id must be"));
        assert!(err(&WEIGHT.replace("12500", "12501")).contains("should be"));
        assert!(err(&WEIGHT.replace("WT 1 lb", "W 1 lb")).contains("Sample 2"));
        assert!(err(&WEIGHT.replace("P<weight>", "P<w>")).contains("no group"));
        assert!(err(&FIXED.replace("{barcode}", "{bar}")).contains("unknown token"));
        assert!(err(&FIXED.replace("\"start\": 9,", "")).contains("start and a length"));
        assert!(err(&inc_text("fedex-adc").replace("fedex-se", "other")).contains("newer version"));
    }
    fn inc_text(id: &str) -> &'static str {
        INCLUDED.into_iter().find(|t| t.contains(&format!("\"id\": \"{id}\""))).unwrap()
    }

    #[test]
    fn store_adds_replaces_reloads_and_removes() {
        let dir = temp("store");
        let mut s = Store::open(dir.clone());
        assert!(s.list().is_empty() && s.errors.is_empty());
        let a = s.add_text(WEIGHT).unwrap();
        assert!(a.saved && a.replaced.is_none());
        assert!(s.add_text("junk").is_err());
        s.add_included("fedex-adc").unwrap();
        let a = s.add_text(&WEIGHT.replace("\"1.0\"", "\"1.1\"")).unwrap();
        assert_eq!((a.replaced.as_deref(), a.version.as_str()), (Some("1.0"), "1.1"));
        fs::write(dir.join("broken.tpprotocol"), "{").unwrap();
        fs::write(dir.join("zz-copy.tpprotocol"), WEIGHT).unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();

        let mut s = Store::open(dir.clone());
        let names: Vec<_> = s.list().iter().map(|p| p.def.name.clone()).collect();
        assert_eq!(names, ["FedEx ADC 3.3.1", "Scale A"]);
        assert_eq!(s.get("scale-a").unwrap().def.version, "1.1");
        assert_eq!(s.errors.len(), 2);
        s.remove("scale-a").unwrap();
        assert!(s.remove("scale-a").is_err());
        assert!(!dir.join("scale-a.tpprotocol").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_only_folder_keeps_protocols_for_the_session() {
        let file = temp("not-a-folder");
        fs::write(&file, "x").unwrap(); // a file where the folder should be
        let mut s = Store::open(file.clone());
        assert!(!s.add_text(WEIGHT).unwrap().saved);
        assert!(s.get("scale-a").is_some());
        fs::remove_file(file).unwrap();
    }
}
