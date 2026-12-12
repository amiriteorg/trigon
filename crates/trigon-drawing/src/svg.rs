//! SVG 1.1 writer: millimetre page size, viewBox in millimetres, one group per layer.

use crate::drawing::{Anchor, Drawing, Entity, Layer};
use crate::font::{CAP_HEIGHT, clean};
use std::fmt::Write;

/// A number with up to four decimals and no trailing zeros.
pub(crate) fn num(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in clean(text).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn write(d: &Drawing) -> String {
    let h = d.height;
    let y = |v: f64| num(h - v);
    let mut s = String::new();
    let _ = writeln!(s, r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="{w}mm" height="{hh}mm" viewBox="0 0 {w} {hh}">"#,
        w = num(d.width),
        hh = num(d.height)
    );
    let _ = writeln!(s, r#"<title>{}</title>"#, escape(&format!("{} ({}, {})", d.sheet.name(), d.scale, d.projection.label())));
    let _ = writeln!(s, r##"<rect x="0" y="0" width="{}" height="{}" fill="#ffffff"/>"##, num(d.width), num(d.height));
    for layer in Layer::ALL {
        let dash = match layer.dash_mm() {
            Some((a, b)) => format!(r#" stroke-dasharray="{} {}""#, num(a), num(b)),
            None => String::new(),
        };
        let _ = writeln!(
            s,
            r##"<g id="{}" fill="none" stroke="#000000" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"{dash}>"##,
            layer.name(),
            num(layer.line_width_mm())
        );
        for e in d.entities.iter().filter(|e| e.layer() == layer) {
            match e {
                Entity::Line { a, b, .. } => {
                    let _ = writeln!(s, r#"<line x1="{}" y1="{}" x2="{}" y2="{}"/>"#, num(a[0]), y(a[1]), num(b[0]), y(b[1]));
                }
                Entity::Circle { center, radius, .. } => {
                    let _ = writeln!(s, r#"<circle cx="{}" cy="{}" r="{}"/>"#, num(center[0]), y(center[1]), num(*radius));
                }
                Entity::Arc { center, radius, start_deg, end_deg, .. } => {
                    let sweep = (end_deg - start_deg).rem_euclid(360.0);
                    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
                    let (a0, a1) = (start_deg.to_radians(), (start_deg + sweep.min(359.999)).to_radians());
                    let p0 = [center[0] + radius * a0.cos(), center[1] + radius * a0.sin()];
                    let p1 = [center[0] + radius * a1.cos(), center[1] + radius * a1.sin()];
                    let large = if sweep > 180.0 { 1 } else { 0 };
                    // Counter-clockwise in y-up is sweep-flag 0 once y is flipped.
                    let _ = writeln!(
                        s,
                        r#"<path d="M {} {} A {r} {r} 0 {large} 0 {} {}"/>"#,
                        num(p0[0]),
                        y(p0[1]),
                        num(p1[0]),
                        y(p1[1]),
                        r = num(*radius)
                    );
                }
                Entity::Text { pos, height, rotation_deg, anchor, text, .. } => {
                    let anchor = match anchor {
                        Anchor::Left => "start",
                        Anchor::Center => "middle",
                        Anchor::Right => "end",
                    };
                    let rot = if *rotation_deg != 0.0 {
                        format!(r#" transform="rotate({} {} {})""#, num(-rotation_deg), num(pos[0]), y(pos[1]))
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        s,
                        r##"<text x="{}" y="{}" font-family="Helvetica, Arial, sans-serif" font-size="{}" text-anchor="{anchor}" fill="#000000" stroke="none"{rot}>{}</text>"##,
                        num(pos[0]),
                        y(pos[1]),
                        num(height / CAP_HEIGHT),
                        escape(text)
                    );
                }
            }
        }
        let _ = writeln!(s, "</g>");
    }
    let _ = writeln!(s, "</svg>");
    s
}
