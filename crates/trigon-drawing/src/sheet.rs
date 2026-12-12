//! Sheet sizes, scales and projection methods.

use serde::{Deserialize, Serialize};

/// A drawing sheet size (ISO 216 A series or ANSI/ASME Y14.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SheetSize {
    /// 210 × 297 mm.
    A4,
    /// 297 × 420 mm.
    A3,
    /// 420 × 594 mm.
    A2,
    /// 594 × 841 mm.
    A1,
    /// 841 × 1189 mm.
    A0,
    /// 8.5 × 11 in.
    AnsiA,
    /// 11 × 17 in.
    AnsiB,
    /// 17 × 22 in.
    AnsiC,
    /// 22 × 34 in.
    AnsiD,
    /// 34 × 44 in.
    AnsiE,
}

impl SheetSize {
    /// (short side, long side) in millimetres.
    pub fn short_long_mm(self) -> (f64, f64) {
        let inch = 25.4;
        match self {
            SheetSize::A4 => (210.0, 297.0),
            SheetSize::A3 => (297.0, 420.0),
            SheetSize::A2 => (420.0, 594.0),
            SheetSize::A1 => (594.0, 841.0),
            SheetSize::A0 => (841.0, 1189.0),
            SheetSize::AnsiA => (8.5 * inch, 11.0 * inch),
            SheetSize::AnsiB => (11.0 * inch, 17.0 * inch),
            SheetSize::AnsiC => (17.0 * inch, 22.0 * inch),
            SheetSize::AnsiD => (22.0 * inch, 34.0 * inch),
            SheetSize::AnsiE => (34.0 * inch, 44.0 * inch),
        }
    }

    /// (width, height) in millimetres for the orientation.
    pub fn size_mm(self, orientation: Orientation) -> (f64, f64) {
        let (s, l) = self.short_long_mm();
        match orientation {
            Orientation::Landscape => (l, s),
            Orientation::Portrait => (s, l),
        }
    }

    /// The name printed in the title block.
    pub fn name(self) -> &'static str {
        match self {
            SheetSize::A4 => "A4",
            SheetSize::A3 => "A3",
            SheetSize::A2 => "A2",
            SheetSize::A1 => "A1",
            SheetSize::A0 => "A0",
            SheetSize::AnsiA => "ANSI A",
            SheetSize::AnsiB => "ANSI B",
            SheetSize::AnsiC => "ANSI C",
            SheetSize::AnsiD => "ANSI D",
            SheetSize::AnsiE => "ANSI E",
        }
    }
}

/// Which way the sheet lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Orientation {
    /// Long side horizontal.
    Landscape,
    /// Long side vertical.
    Portrait,
}

/// Where the views go relative to the front view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Projection {
    /// First angle (ISO 5456-2 method E, usual in Europe): the top view below the front view,
    /// the view from the right on its left.
    FirstAngle,
    /// Third angle (method A, usual in North America): the top view above the front view, the
    /// view from the right on its right.
    ThirdAngle,
}

impl Projection {
    /// The words printed next to the symbol.
    pub fn label(self) -> &'static str {
        match self {
            Projection::FirstAngle => "FIRST ANGLE",
            Projection::ThirdAngle => "THIRD ANGLE",
        }
    }
}

/// A drawing scale as a ratio, e.g. 1:2 (reduction) or 5:1 (enlargement).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Scale {
    /// Sheet length.
    pub num: u32,
    /// Part length.
    pub den: u32,
}

impl Scale {
    /// Sheet millimetres per model millimetre.
    pub fn factor(self) -> f64 {
        self.num as f64 / self.den.max(1) as f64
    }
}

impl std::fmt::Display for Scale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.num, self.den)
    }
}

/// The standard scales (ISO 5455), largest first; the automatic choice is the first that fits.
pub const STANDARD_SCALES: [Scale; 16] = [
    Scale { num: 50, den: 1 },
    Scale { num: 20, den: 1 },
    Scale { num: 10, den: 1 },
    Scale { num: 5, den: 1 },
    Scale { num: 2, den: 1 },
    Scale { num: 1, den: 1 },
    Scale { num: 1, den: 2 },
    Scale { num: 1, den: 5 },
    Scale { num: 1, den: 10 },
    Scale { num: 1, den: 20 },
    Scale { num: 1, den: 50 },
    Scale { num: 1, den: 100 },
    Scale { num: 1, den: 200 },
    Scale { num: 1, den: 500 },
    Scale { num: 1, den: 1000 },
    Scale { num: 1, den: 2000 },
];
