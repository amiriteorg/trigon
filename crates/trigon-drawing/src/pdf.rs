//! PDF 1.4 writer: one page the size of the sheet, vector paths, Helvetica text.

use crate::drawing::{Drawing, Entity, Layer};
use crate::font::{CAP_HEIGHT, DIAMETER, clean, text_width};
use crate::svg::num;
use std::fmt::Write;

/// Points per millimetre.
const PT: f64 = 72.0 / 25.4;
/// Bézier handle length for a quarter circle.
const KAPPA: f64 = 0.552_284_749_830_793_6;

fn p(v: f64) -> String {
    num(v * PT)
}

/// The text as a PDF literal string in WinAnsiEncoding (the diameter sign becomes Ø; ×, °
/// and ± are WinAnsi's own).
fn pdf_string(text: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in clean(text).chars() {
        let byte = match c {
            DIAMETER | 'Ø' => 0xD8,
            '×' => 0xD7,
            '°' => 0xB0,
            '±' => 0xB1,
            '(' | ')' | '\\' => {
                out.push(b'\\');
                c as u8
            }
            ' '..='~' => c as u8,
            _ => b'?',
        };
        out.push(byte);
    }
    out.push(b')');
    out
}

/// Bézier curves for a counter-clockwise arc, at most 90° each, starting with a moveto.
fn arc_path(s: &mut String, c: [f64; 2], r: f64, start_deg: f64, sweep_deg: f64) {
    let pieces = (sweep_deg / 90.0).ceil().max(1.0) as usize;
    let step = (sweep_deg / pieces as f64).to_radians();
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut a = start_deg.to_radians();
    let pt = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let first = pt(a);
    let _ = writeln!(s, "{} {} m", p(first[0]), p(first[1]));
    for _ in 0..pieces {
        let b = a + step;
        let (p0, p3) = (pt(a), pt(b));
        let p1 = [p0[0] - k * r * a.sin(), p0[1] + k * r * a.cos()];
        let p2 = [p3[0] + k * r * b.sin(), p3[1] - k * r * b.cos()];
        let _ = writeln!(s, "{} {} {} {} {} {} c", p(p1[0]), p(p1[1]), p(p2[0]), p(p2[1]), p(p3[0]), p(p3[1]));
        a = b;
    }
}

fn content(d: &Drawing) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut s = String::new();
    let _ = writeln!(s, "1 J 1 j 0 G 0 g");
    for layer in Layer::ALL {
        let _ = writeln!(s, "{} w", p(layer.line_width_mm()));
        match layer.dash_mm() {
            Some((a, b)) => {
                let _ = writeln!(s, "[{} {}] 0 d", p(a), p(b));
            }
            None => {
                let _ = writeln!(s, "[] 0 d");
            }
        }
        let mut any = false;
        for e in d.entities.iter().filter(|e| e.layer() == layer) {
            match e {
                Entity::Line { a, b, .. } => {
                    let _ = writeln!(s, "{} {} m {} {} l", p(a[0]), p(a[1]), p(b[0]), p(b[1]));
                    any = true;
                }
                Entity::Circle { center, radius, .. } => {
                    let (x, y, r) = (center[0], center[1], *radius);
                    let k = KAPPA * r;
                    let _ = writeln!(s, "{} {} m", p(x + r), p(y));
                    for (c1, c2, e2) in [
                        ([x + r, y + k], [x + k, y + r], [x, y + r]),
                        ([x - k, y + r], [x - r, y + k], [x - r, y]),
                        ([x - r, y - k], [x - k, y - r], [x, y - r]),
                        ([x + k, y - r], [x + r, y - k], [x + r, y]),
                    ] {
                        let _ = writeln!(s, "{} {} {} {} {} {} c", p(c1[0]), p(c1[1]), p(c2[0]), p(c2[1]), p(e2[0]), p(e2[1]));
                    }
                    any = true;
                }
                Entity::Arc { center, radius, start_deg, end_deg, .. } => {
                    let sweep = (end_deg - start_deg).rem_euclid(360.0);
                    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
                    arc_path(&mut s, *center, *radius, *start_deg, sweep);
                    any = true;
                }
                Entity::Text { .. } => {}
            }
        }
        if any {
            let _ = writeln!(s, "S");
        }
        out.extend_from_slice(s.as_bytes());
        s.clear();
        for e in d.entities.iter().filter(|e| e.layer() == layer) {
            if let Entity::Text { pos, height, rotation_deg, anchor, text, .. } = e {
                let size = height / CAP_HEIGHT;
                let w = text_width(text, *height) * anchor.fraction();
                let (sin, cos) = rotation_deg.to_radians().sin_cos();
                let start = [pos[0] - w * cos, pos[1] - w * sin];
                let _ = write!(s, "BT /F1 {} Tf {} {} {} {} {} {} Tm ", p(size), num(cos), num(sin), num(-sin), num(cos), p(start[0]), p(start[1]));
                out.extend_from_slice(s.as_bytes());
                s.clear();
                out.extend_from_slice(&pdf_string(text));
                out.extend_from_slice(b" Tj ET\n");
            }
        }
    }
    out
}

pub(crate) fn write(d: &Drawing) -> Vec<u8> {
    let stream = content(d);
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
            p(d.width),
            p(d.height)
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        {
            let mut o = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
            o.extend_from_slice(&stream);
            o.extend_from_slice(b"\nendstream");
            o
        },
    ];
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for off in offsets {
        // Each entry is exactly 20 bytes: 10 + 1 + 5 + 1 + 1 + " \n".
        let _ = writeln!(x, "{off:010} 00000 n ");
    }
    let _ = writeln!(x, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF", objects.len() + 1);
    out.extend_from_slice(x.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hole count's times sign, degrees and plus-minus print as themselves in
    /// WinAnsiEncoding, not as `?`.
    #[test]
    fn dimension_signs_are_encoded() -> Result<(), String> {
        let got = pdf_string("12× ⌀3.5 45° ±0.1");
        let want = [b"(12".as_slice(), &[0xD7], b" ", &[0xD8], b"3.5 45", &[0xB0], b" ", &[0xB1], b"0.1)"].concat();
        if got == want { Ok(()) } else { Err(format!("{:?}", String::from_utf8_lossy(&got))) }
    }
}
