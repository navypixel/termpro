//! SICK SIM output-format expression generator
//! (verified against a real exported "VOLUME MID" format).

fn num_const(v: &str) -> String {
    format!("<num_const value=\"{v}\"/>")
}
fn str_const(s: &str) -> String {
    format!("<str_const><![CDATA[{s}]]></str_const>")
}
fn bool_const(b: bool) -> String {
    format!("<bool_const value=\"{}\"/>", if b { "true" } else { "false" })
}
fn byte(hex: &str) -> String {
    format!("<byte hex_val=\"{hex}\"/>")
}
fn attr(n: &str) -> String {
    format!("<attr name=\"{n}\"/>")
}
fn num_fmt(inner: &str) -> String {
    format!(
        "<func name=\"numFmt\">{inner}{}{}{}{}{}</func>",
        str_const("float"),
        num_const("10"),
        num_const("1"),
        bool_const(true),
        bool_const(false)
    )
}
fn div10(a: &str) -> String {
    format!("<num_conj type=\"div\">{}{}</num_conj>", attr(a), num_const("10"))
}
fn add(inner: &str, val: &str) -> String {
    format!("<num_conj type=\"add\">{inner}{}</num_conj>", num_const(val))
}
fn prefix(inner: &str, pad: &str, width: usize) -> String {
    format!("<func name=\"prefix\">{inner}{}{}</func>", str_const(pad), num_const(&width.to_string()))
}
fn for_each(inner: &str, pad: &str) -> String {
    format!(
        "<func name=\"forEach\">{}<concat>{inner}</concat>{}{}{}{}{}{}{}</func>",
        str_const("VolumeData"),
        str_const(";"),
        str_const("id"),
        str_const("ascending"),
        num_const("1"),
        num_const("0"),
        bool_const(true),
        str_const(pad)
    )
}
fn dim_field(a: &str, width: usize, height_nudge: bool) -> String {
    let mut core = div10(a);
    if height_nudge {
        core = add(&core, "0.05");
    }
    for_each(&prefix(&num_fmt(&core), "0", width), &"0".repeat(width))
}

const OBJ_L: &str = "Trigger/VolumeData/objectLength";
const OBJ_W: &str = "Trigger/VolumeData/objectWidth";
const OBJ_H: &str = "Trigger/VolumeData/objectHeight";
const OBJ_WT: &str = "Trigger/VolumeData/weight";

fn wrap(name: &str, body: &str) -> String {
    format!(
        "<exprs><expr relation=\"Trigger\" name=\"{name}\" type=\"string\"><gui_content><![CDATA[null]]></gui_content><concat>{body}</concat></expr></exprs>"
    )
}

pub fn volume_mid() -> String {
    let body = [
        byte("0x0D"),
        dim_field(OBJ_L, 6, false),
        byte("0x20"),
        byte("0x20"),
        byte("0x20"),
        dim_field(OBJ_W, 5, false),
        byte("0x20"),
        byte("0x20"),
        dim_field(OBJ_H, 5, true),
        byte("0x0A"),
    ]
    .concat();
    wrap("VOLUME MID", &body)
}

pub fn dims_only() -> String {
    let body = [
        str_const("L:"),
        dim_field(OBJ_L, 6, false),
        str_const(" | W:"),
        dim_field(OBJ_W, 5, false),
        str_const(" | H:"),
        dim_field(OBJ_H, 5, true),
        byte("0x0D"),
        byte("0x0A"),
    ]
    .concat();
    wrap("DIMS ONLY", &body)
}

pub fn dims_weight() -> String {
    let wt = for_each(&prefix(&num_fmt(&attr(OBJ_WT)), "0", 5), "00000");
    let body = [
        str_const("L:"),
        dim_field(OBJ_L, 6, false),
        str_const(" | W:"),
        dim_field(OBJ_W, 5, false),
        str_const(" | H:"),
        dim_field(OBJ_H, 5, true),
        str_const(" | Weight:"),
        wt,
        byte("0x0D"),
        byte("0x0A"),
    ]
    .concat();
    wrap("DIMS AND WEIGHT", &body)
}

/// `kind` is the "sim_xml" value of a protocol file.
pub fn for_kind(kind: &str) -> Option<String> {
    match kind {
        "volume-mid" => Some(volume_mid()),
        "dims-only" => Some(dims_only()),
        "dims-weight" => Some(dims_weight()),
        _ => None,
    }
}
