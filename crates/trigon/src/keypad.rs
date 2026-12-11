//! Trigon's number pad: a finger that taps a text field gets a small keypad beside it, not the
//! system keyboard, which in landscape covers half the screen and squeezes the model above it.
//! ABC brings the system keyboard for words.
//!
//! The keypad is drawn over SolidCraft's interface but egui never sees a touch on it: a tap
//! outside a text field would take its focus. The host asks [`Keypad::touch`] first; a touch
//! that starts on the keypad is the keypad's until it lifts, and a key is typed when the finger
//! lifts on the key it pressed.

use egui::{Pos2, Rect, pos2, vec2};

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Types this text.
    Text(&'static str),
    Backspace,
    /// Commits the value, as Enter does.
    Enter,
    /// The system keyboard instead, for words.
    Abc,
}

/// The keys, row by row; the last row's Enter is twice as wide.
const ROWS: [&[(&str, Key)]; 4] = [
    &[("7", Key::Text("7")), ("8", Key::Text("8")), ("9", Key::Text("9")), ("⌫", Key::Backspace)],
    &[("4", Key::Text("4")), ("5", Key::Text("5")), ("6", Key::Text("6")), ("−", Key::Text("-"))],
    &[("1", Key::Text("1")), ("2", Key::Text("2")), ("3", Key::Text("3")), (".", Key::Text("."))],
    &[("ABC", Key::Abc), ("0", Key::Text("0")), ("⏎", Key::Enter)],
];

/// A key's size and the gap around keys, in points: past iPadOS's 44-point touch target.
const KEY: f32 = 52.0;
const GAP: f32 = 6.0;
/// Room kept between the keypad and the field.
const OFFSET: f32 = 8.0;

/// The keypad's size.
pub fn size() -> egui::Vec2 {
    vec2(4.0 * KEY + 5.0 * GAP, 4.0 * KEY + 5.0 * GAP)
}

/// Where the keypad goes for a field at `field` on `screen`: below it, or above when there is
/// no room below, lined up with the field's left edge; always on screen and never over the field.
pub fn place(field: Rect, screen: Rect) -> Rect {
    let s = size();
    let x = field.left().clamp(screen.left(), (screen.right() - s.x).max(screen.left()));
    let below = field.bottom() + OFFSET;
    let y = if below + s.y <= screen.bottom() {
        below
    } else if field.top() - OFFSET - s.y >= screen.top() {
        field.top() - OFFSET - s.y
    } else {
        // No room above or below: beside the field, on the side with more room.
        let right = screen.right() - field.right();
        let x = if right >= field.left() - screen.left() { field.right() + OFFSET } else { field.left() - OFFSET - s.x };
        let y = (field.center().y - s.y / 2.0).clamp(screen.top(), (screen.bottom() - s.y).max(screen.top()));
        return Rect::from_min_size(pos2(x.clamp(screen.left(), (screen.right() - s.x).max(screen.left())), y), s);
    };
    Rect::from_min_size(pos2(x, y), s)
}

/// Each key with its label and place on a keypad at `pad`.
pub fn keys(pad: Rect) -> Vec<(Rect, &'static str, Key)> {
    let mut out = Vec::new();
    for (r, row) in ROWS.iter().enumerate() {
        let mut x = pad.left() + GAP;
        let y = pad.top() + GAP + r as f32 * (KEY + GAP);
        for (i, (label, key)) in row.iter().enumerate() {
            // The last row has three keys: its last (Enter) is two keys wide.
            let w = if row.len() == 3 && i == 2 { 2.0 * KEY + GAP } else { KEY };
            out.push((Rect::from_min_size(pos2(x, y), vec2(w, KEY)), *label, *key));
            x += w + GAP;
        }
    }
    out
}

/// The key under `at` on a keypad at `pad`.
pub fn key_at(pad: Rect, at: Pos2) -> Option<Key> {
    keys(pad).into_iter().find(|(r, ..)| r.expand(GAP / 2.0).contains(at)).map(|(.., k)| k)
}

/// What the host does with a touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// Not the keypad's: SolidCraft gets it.
    Pass,
    /// The keypad's: nobody else sees it.
    Swallow,
    /// The keypad's, and a key was tapped.
    Typed(Key),
}

/// The keypad's state between frames.
#[derive(Debug, Default)]
pub struct Keypad {
    /// Where it was drawn last (`None`: not shown).
    pub shown: Option<Rect>,
    /// The key a touch on the keypad pressed, while it is down (`Some(None)`: between keys).
    pressed: Option<Option<Key>>,
}

/// A touch's phases, as the keypad needs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

impl Keypad {
    /// A touch at `at` (egui points): the keypad's if it starts on the keypad, until it lifts.
    pub fn touch(&mut self, phase: Phase, at: Pos2) -> Touch {
        match (phase, self.pressed) {
            (Phase::Down, _) => match self.shown.filter(|pad| pad.contains(at)) {
                Some(pad) => {
                    self.pressed = Some(key_at(pad, at));
                    Touch::Swallow
                }
                None => {
                    self.pressed = None;
                    Touch::Pass
                }
            },
            (_, None) => Touch::Pass,
            (Phase::Move, Some(_)) => Touch::Swallow,
            (Phase::Cancel, Some(_)) => {
                self.pressed = None;
                Touch::Swallow
            }
            (Phase::Up, Some(pressed)) => {
                self.pressed = None;
                let lifted = self.shown.and_then(|pad| key_at(pad, at));
                match pressed.filter(|k| Some(*k) == lifted) {
                    Some(key) => Touch::Typed(key),
                    None => Touch::Swallow,
                }
            }
        }
    }

    /// The key held down now, to draw it pressed.
    pub fn held(&self) -> Option<Key> {
        self.pressed.flatten()
    }
}

/// Draw the keypad at `pad` (no interaction: the host routes its touches).
pub fn paint(ctx: &egui::Context, pad: Rect, held: Option<Key>) {
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("trigon_keypad"));
    let painter = ctx.layer_painter(layer);
    let v = ctx.global_style().visuals.clone();
    painter.rect_filled(pad, 12.0, v.window_fill);
    painter.rect_stroke(pad, 12.0, v.window_stroke, egui::StrokeKind::Inside);
    for (r, label, key) in keys(pad) {
        let fill = if held == Some(key) {
            v.selection.bg_fill
        } else if matches!(key, Key::Enter) {
            v.selection.bg_fill.gamma_multiply(0.7)
        } else {
            v.widgets.inactive.weak_bg_fill
        };
        painter.rect_filled(r, 8.0, fill);
        if key == Key::Backspace {
            backspace(&painter, r.center(), v.text_color());
            continue;
        }
        let size = if label.len() > 2 { 16.0 } else { 22.0 };
        painter.text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(size), v.text_color());
    }
}

/// The backspace mark, drawn (the bundled fonts have no ⌫): a tag pointing left with an ×.
fn backspace(painter: &egui::Painter, c: Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, color);
    let (w, h) = (13.0, 9.0);
    let outline =
        vec![pos2(c.x - w - 6.0, c.y), pos2(c.x - w + 1.0, c.y - h), pos2(c.x + w, c.y - h), pos2(c.x + w, c.y + h), pos2(c.x - w + 1.0, c.y + h)];
    painter.add(egui::Shape::closed_line(outline, stroke));
    let x = c + vec2(2.0, 0.0);
    painter.line_segment([x + vec2(-4.0, -4.0), x + vec2(4.0, 4.0)], stroke);
    painter.line_segment([x + vec2(-4.0, 4.0), x + vec2(4.0, -4.0)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1146.0, 860.0) };

    /// The keypad goes below the field, or above it near the bottom, or beside it when neither
    /// fits; on screen and clear of the field every time.
    #[test]
    fn the_keypad_sits_by_the_field_on_screen_and_never_over_it() {
        let fields = [
            Rect::from_min_size(pos2(500.0, 300.0), vec2(120.0, 24.0)),
            Rect::from_min_size(pos2(500.0, 780.0), vec2(120.0, 24.0)),
            Rect::from_min_size(pos2(1100.0, 780.0), vec2(120.0, 24.0)),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 24.0)),
        ];
        let short = Rect::from_min_size(pos2(0.0, 0.0), vec2(1146.0, 300.0));
        for screen in [SCREEN, short] {
            // A field the finger tapped is on screen.
            for field in fields.into_iter().filter(|f| screen.contains_rect(*f)) {
                let pad = place(field, screen);
                assert!(screen.contains_rect(pad), "{field:?} on {screen:?}: {pad:?} is on screen");
                assert!(!pad.intersects(field), "{field:?} on {screen:?}: {pad:?} leaves the field clear");
            }
        }
        let field = fields[0];
        assert!(place(field, SCREEN).top() > field.bottom(), "below when there is room");
        let low = fields[1];
        assert!(place(low, SCREEN).bottom() < low.top(), "above near the bottom");
    }

    /// Every key is at least a touch target wide, and a tap anywhere on it (gaps split evenly)
    /// is that key.
    #[test]
    fn every_key_is_finger_sized_and_found_where_it_is_drawn() {
        let pad = place(Rect::from_min_size(pos2(500.0, 300.0), vec2(120.0, 24.0)), SCREEN);
        let all = keys(pad);
        assert_eq!(all.len(), 15);
        for (r, label, key) in &all {
            assert!(r.width() >= 44.0 && r.height() >= 44.0, "{label} is finger-sized");
            assert!(pad.contains_rect(*r), "{label} is on the keypad");
            assert_eq!(key_at(pad, r.center()), Some(*key), "{label}");
            assert_eq!(key_at(pad, r.left_top() + vec2(1.0, 1.0)), Some(*key), "{label}'s corner");
        }
        assert_eq!(key_at(pad, pad.left_top() - vec2(10.0, 10.0)), None);
    }

    /// A touch that starts on the keypad is the keypad's until it lifts, and types the key it
    /// pressed if it lifts there; one that slid off types nothing. Touches elsewhere pass.
    #[test]
    fn a_tap_on_a_key_types_it_and_nothing_else_sees_the_touch() {
        let pad = place(Rect::from_min_size(pos2(500.0, 300.0), vec2(120.0, 24.0)), SCREEN);
        let at = |label: &str| keys(pad).into_iter().find(|(_, l, _)| *l == label).map(|(r, ..)| r.center()).unwrap_or(Pos2::ZERO);
        let mut k = Keypad { shown: Some(pad), ..Default::default() };
        assert_eq!(k.touch(Phase::Down, at("7")), Touch::Swallow);
        assert_eq!(k.held(), Some(Key::Text("7")));
        assert_eq!(k.touch(Phase::Move, at("7")), Touch::Swallow);
        assert_eq!(k.touch(Phase::Up, at("7")), Touch::Typed(Key::Text("7")));
        assert_eq!(k.held(), None);

        assert_eq!(k.touch(Phase::Down, at("8")), Touch::Swallow);
        assert_eq!(k.touch(Phase::Move, pos2(10.0, 10.0)), Touch::Swallow, "slid off: still the keypad's");
        assert_eq!(k.touch(Phase::Up, pos2(10.0, 10.0)), Touch::Swallow, "and types nothing");

        assert_eq!(k.touch(Phase::Down, at("⏎")), Touch::Swallow);
        assert_eq!(k.touch(Phase::Cancel, at("⏎")), Touch::Swallow);
        assert_eq!(k.touch(Phase::Up, at("⏎")), Touch::Pass, "a cancelled touch is over");

        assert_eq!(k.touch(Phase::Down, pos2(10.0, 10.0)), Touch::Pass, "off the keypad");
        assert_eq!(k.touch(Phase::Move, pos2(20.0, 10.0)), Touch::Pass);
        assert_eq!(k.touch(Phase::Up, pos2(20.0, 10.0)), Touch::Pass);

        k.shown = None;
        assert_eq!(k.touch(Phase::Down, at("7")), Touch::Pass, "a hidden keypad takes nothing");
    }
}
