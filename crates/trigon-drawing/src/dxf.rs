//! DXF R12 (AC1009) ASCII writer: HEADER, TABLES (LTYPE, LAYER) and ENTITIES with LINE,
//! CIRCLE, ARC and TEXT on the layers VISIBLE, HIDDEN, DIM and BORDER. Sheet millimetres.

use crate::drawing::{Anchor, Drawing, Entity, Layer};
use crate::font::{DIAMETER, clean};
use crate::svg::num;
use std::fmt::Write;

/// Appends one group: the code right-aligned in three columns, then the value.
fn g(s: &mut String, code: u16, value: &str) {
    let _ = writeln!(s, "{code:>3}\n{value}");
}

fn gf(s: &mut String, code: u16, v: f64) {
    let t = num(v);
    // DXF readers want a decimal point on real values.
    let t = if t.contains('.') { t } else { format!("{t}.0") };
    g(s, code, &t);
}

/// Text for a DXF string value: one line, ASCII, diameter sign as the %%c control code.
fn dxf_text(text: &str) -> String {
    let mut out = String::new();
    for c in clean(text).chars() {
        match c {
            DIAMETER | 'Ø' => out.push_str("%%c"),
            ' '..='~' => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

fn color(layer: Layer) -> &'static str {
    match layer {
        Layer::Visible => "7",
        Layer::Hidden => "5",
        Layer::Dim => "3",
        Layer::Border => "7",
    }
}

pub(crate) fn write(d: &Drawing) -> String {
    let mut s = String::new();
    // HEADER
    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "HEADER");
    g(&mut s, 9, "$ACADVER");
    g(&mut s, 1, "AC1009");
    g(&mut s, 9, "$INSBASE");
    gf(&mut s, 10, 0.0);
    gf(&mut s, 20, 0.0);
    gf(&mut s, 30, 0.0);
    for (name, x, y) in [("$EXTMIN", 0.0, 0.0), ("$EXTMAX", d.width, d.height), ("$LIMMIN", 0.0, 0.0), ("$LIMMAX", d.width, d.height)] {
        g(&mut s, 9, name);
        gf(&mut s, 10, x);
        gf(&mut s, 20, y);
        if name.starts_with("$EXT") {
            gf(&mut s, 30, 0.0);
        }
    }
    g(&mut s, 0, "ENDSEC");

    // TABLES: line types, then layers.
    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "TABLES");
    g(&mut s, 0, "TABLE");
    g(&mut s, 2, "LTYPE");
    g(&mut s, 70, "2");
    g(&mut s, 0, "LTYPE");
    g(&mut s, 2, "CONTINUOUS");
    g(&mut s, 70, "0");
    g(&mut s, 3, "Solid line");
    g(&mut s, 72, "65");
    g(&mut s, 73, "0");
    gf(&mut s, 40, 0.0);
    let (dash, gap) = Layer::Hidden.dash_mm().unwrap_or((3.0, 0.75));
    g(&mut s, 0, "LTYPE");
    g(&mut s, 2, "DASHED");
    g(&mut s, 70, "0");
    g(&mut s, 3, "Dashed __ __ __");
    g(&mut s, 72, "65");
    g(&mut s, 73, "2");
    gf(&mut s, 40, dash + gap);
    gf(&mut s, 49, dash);
    gf(&mut s, 49, -gap);
    g(&mut s, 0, "ENDTAB");
    g(&mut s, 0, "TABLE");
    g(&mut s, 2, "LAYER");
    g(&mut s, 70, &(Layer::ALL.len() + 1).to_string());
    for (name, col, lt) in std::iter::once(("0", "7", "CONTINUOUS"))
        .chain(Layer::ALL.iter().map(|&l| (l.name(), color(l), if l.dash_mm().is_some() { "DASHED" } else { "CONTINUOUS" })))
    {
        g(&mut s, 0, "LAYER");
        g(&mut s, 2, name);
        g(&mut s, 70, "0");
        g(&mut s, 62, col);
        g(&mut s, 6, lt);
    }
    g(&mut s, 0, "ENDTAB");
    g(&mut s, 0, "ENDSEC");

    // ENTITIES
    g(&mut s, 0, "SECTION");
    g(&mut s, 2, "ENTITIES");
    for e in &d.entities {
        let layer = e.layer().name();
        match e {
            Entity::Line { a, b, .. } => {
                g(&mut s, 0, "LINE");
                g(&mut s, 8, layer);
                gf(&mut s, 10, a[0]);
                gf(&mut s, 20, a[1]);
                gf(&mut s, 30, 0.0);
                gf(&mut s, 11, b[0]);
                gf(&mut s, 21, b[1]);
                gf(&mut s, 31, 0.0);
            }
            Entity::Circle { center, radius, .. } => {
                g(&mut s, 0, "CIRCLE");
                g(&mut s, 8, layer);
                gf(&mut s, 10, center[0]);
                gf(&mut s, 20, center[1]);
                gf(&mut s, 30, 0.0);
                gf(&mut s, 40, *radius);
            }
            Entity::Arc { center, radius, start_deg, end_deg, .. } => {
                g(&mut s, 0, "ARC");
                g(&mut s, 8, layer);
                gf(&mut s, 10, center[0]);
                gf(&mut s, 20, center[1]);
                gf(&mut s, 30, 0.0);
                gf(&mut s, 40, *radius);
                gf(&mut s, 50, *start_deg);
                gf(&mut s, 51, *end_deg);
            }
            Entity::Text { pos, height, rotation_deg, anchor, text, .. } => {
                g(&mut s, 0, "TEXT");
                g(&mut s, 8, layer);
                gf(&mut s, 10, pos[0]);
                gf(&mut s, 20, pos[1]);
                gf(&mut s, 30, 0.0);
                gf(&mut s, 40, *height);
                g(&mut s, 1, &dxf_text(text));
                gf(&mut s, 50, *rotation_deg);
                let just = match anchor {
                    Anchor::Left => 0,
                    Anchor::Center => 1,
                    Anchor::Right => 2,
                };
                if just != 0 {
                    g(&mut s, 72, &just.to_string());
                    gf(&mut s, 11, pos[0]);
                    gf(&mut s, 21, pos[1]);
                    gf(&mut s, 31, 0.0);
                }
            }
        }
    }
    g(&mut s, 0, "ENDSEC");
    g(&mut s, 0, "EOF");
    s
}
