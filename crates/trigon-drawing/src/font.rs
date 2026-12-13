//! Helvetica metrics (from the standard Adobe AFM) for placing and measuring text.

/// Cap height of Helvetica as a fraction of the font size: text heights in a drawing are cap
/// heights (ISO 3098), so font size = height / this.
pub(crate) const CAP_HEIGHT: f64 = 0.718;

/// Widths (1/1000 em) of the printable ASCII characters 32..=126.
const ASCII_WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, // ' '../
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // 0..9
    278, 278, 584, 584, 584, 556, 1015, // :..@
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, // A..Z
    278, 278, 278, 469, 556, 333, // [..`
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, // a..z
    334, 260, 334, 584, // {..~
];

/// The diameter sign used in dimension texts.
pub(crate) const DIAMETER: char = '⌀';

/// Width of one character in 1/1000 em (unknown characters print as `?`).
fn char_width(c: char) -> u16 {
    match c {
        DIAMETER | 'Ø' => 778,
        // Helvetica's widths.
        '×' | '±' => 584,
        '°' => 400,
        ' '..='~' => ASCII_WIDTHS.get(c as usize - 32).copied().unwrap_or(556),
        _ => 556,
    }
}

/// Width in millimetres of `text` set at cap height `height`.
pub(crate) fn text_width(text: &str, height: f64) -> f64 {
    let em = height / CAP_HEIGHT;
    text.chars().map(|c| char_width(c) as f64 / 1000.0 * em).sum()
}

/// The text with control characters replaced by spaces (they are not allowed in XML 1.0 and
/// would break DXF lines).
pub(crate) fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// `text` cut short (ending in "..") so that it fits `width` mm at cap height `height`.
pub(crate) fn fit(text: &str, height: f64, width: f64) -> String {
    let text = clean(text);
    if text_width(&text, height) <= width {
        return text;
    }
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if text_width(&format!("{out}.."), height) > width {
            out.pop();
            break;
        }
    }
    out.push_str("..");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_to_fit() -> Result<(), String> {
        let long = "A very long drawing title that cannot possibly fit in the cell\u{7}";
        let cut = fit(long, 5.0, 60.0);
        if !(cut.ends_with("..") && text_width(&cut, 5.0) <= 60.0 && !cut.contains('\u{7}')) {
            return Err(format!("{cut:?} is {} mm", text_width(&cut, 5.0)));
        }
        if fit("short", 3.5, 60.0) != "short" {
            return Err("short text changed".into());
        }
        Ok(())
    }
}
