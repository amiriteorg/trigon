//! The standard views and their projection bases.

use crate::geom::V3;
use serde::{Deserialize, Serialize};

/// A standard view of the part (model axes: X right, Y back, Z up).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewKind {
    /// Seen from the front (from −Y): X to the right, Z up.
    Front,
    /// Seen from the back (from +Y).
    Back,
    /// Seen from above (from +Z): X to the right, Y up.
    Top,
    /// Seen from below (from −Z).
    Bottom,
    /// Seen from the left (from −X).
    Left,
    /// Seen from the right (from +X): Y to the right, Z up.
    Right,
    /// Isometric, seen from the front-right-top corner (direction (1, −1, 1)).
    Isometric,
}

impl ViewKind {
    /// Screen right, screen up and toward-the-viewer unit vectors (right-handed:
    /// right × up = toward).
    pub(crate) fn basis(self) -> (V3, V3, V3) {
        match self {
            ViewKind::Front => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
            ViewKind::Back => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ViewKind::Top => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ViewKind::Bottom => ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
            ViewKind::Left => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
            ViewKind::Right => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            ViewKind::Isometric => {
                let r = 1.0 / 2f64.sqrt();
                let u = 1.0 / 6f64.sqrt();
                let w = 1.0 / 3f64.sqrt();
                ([r, r, 0.0], [-u, u, 2.0 * u], [w, -w, w])
            }
        }
    }

    /// True for the six principal (orthographic) views.
    pub fn is_principal(self) -> bool {
        self != ViewKind::Isometric
    }

    /// Upper-case name, as printed on a sheet.
    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Front => "FRONT",
            ViewKind::Back => "BACK",
            ViewKind::Top => "TOP",
            ViewKind::Bottom => "BOTTOM",
            ViewKind::Left => "LEFT",
            ViewKind::Right => "RIGHT",
            ViewKind::Isometric => "ISOMETRIC",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{cross3, dot3, len3, sub3};

    #[test]
    fn bases_are_right_handed_and_orthonormal() -> Result<(), String> {
        for v in [ViewKind::Front, ViewKind::Back, ViewKind::Top, ViewKind::Bottom, ViewKind::Left, ViewKind::Right, ViewKind::Isometric] {
            let (r, u, w) = v.basis();
            let ok =
                (len3(r) - 1.0).abs() < 1e-12 && (len3(u) - 1.0).abs() < 1e-12 && dot3(r, u).abs() < 1e-12 && len3(sub3(cross3(r, u), w)) < 1e-12;
            if !ok {
                return Err(format!("{v:?} basis is not right-handed orthonormal"));
            }
        }
        Ok(())
    }
}
