//! Engineering drawings from a 3D part.
//!
//! Give it one or more triangle meshes (one per body, in millimetres, each triangle tagged with
//! the CAD face it came from) and it makes a drawing sheet: standard orthographic views with
//! visible and hidden lines, an isometric view, a border and title block, and overall dimensions.
//! The sheet exports as SVG, PDF and DXF, all written here in plain Rust.
//!
//! ```text
//! let drawing = make_drawing(&[mesh], &DrawingOptions::default())?;
//! std::fs::write("part.svg", drawing.to_svg())?;
//! std::fs::write("part.pdf", drawing.to_pdf())?;
//! std::fs::write("part.dxf", drawing.to_dxf())?;
//! ```
//!
//! # Method
//!
//! 1. **Mesh check and weld.** Every coordinate must be finite and within ±1e12 mm, every index
//!    in range, every triangle non-degenerate, `tri_face` one entry per triangle. Vertices of a
//!    body that coincide (within 1e-9 of the model's diagonal) are welded so that faces that were
//!    tessellated separately share their edges. If per-vertex normals are given, a triangle whose
//!    winding disagrees with them is flipped; otherwise winding must be counter-clockwise seen
//!    from outside (the usual convention).
//! 2. **Edges to draw.** An edge of the welded mesh is a *feature* edge, drawn in every view,
//!    when it borders two different CAD faces that meet at an angle (more than 0.5°), when it is a
//!    crease inside one face sharper than [`EdgeOptions::crease_angle_deg`], or when it is open or
//!    non-manifold. Every other edge is *smooth* (tessellation inside a curved face, or a seam
//!    between tangent faces) and is drawn only where it is a silhouette for the view: where one
//!    neighbouring triangle faces the viewer and the other does not.
//! 3. **Hidden-line removal** (orthographic projection, all views). Each edge is projected and
//!    tested exactly against every triangle whose screen bounds it crosses (a uniform screen
//!    grid prunes the rest): the part of the segment inside the triangle's projection (three
//!    half-plane clips) and behind the triangle's plane (one linear depth clip) is occluded. The
//!    union of occluded intervals is hidden, the rest visible. Tolerances are relative to the
//!    model size, and a segment lying on a triangle's border counts as inside it, so seams
//!    between coplanar triangles never open gaps in a hidden line.
//! 4. **Clean-up.** Projected pieces are grouped by supporting line; on each line visible pieces
//!    are merged, hidden pieces are merged and then cut wherever a visible line covers them
//!    (a visible line takes precedence, ISO 128-20), and pieces shorter than 1e-5 of the model's
//!    diagonal are dropped. Collinear segments therefore come out as one line. A closed loop of
//!    at least 12 segments whose vertices lie on one circle (least-squares fit, 0.1 % radial
//!    tolerance, no step over 31°) is replaced by a true circle; visible circles in the
//!    orthographic views get a diameter dimension.
//! 5. **Sheet.** Views are laid out in projection order (first angle, ISO 5456-2 method E, or
//!    third angle, method A), aligned on their shared axes, with the isometric view in a free
//!    corner. The scale is the largest standard ratio (ISO 5455: 50:1 … 1:1000) at which all
//!    views, with their dimensions, fit in the frame above the title block. The frame follows
//!    ISO 5457 (20 mm filing margin, 10 mm elsewhere); the title block (180 mm wide, after
//!    ISO 7200) holds title, part name, drawn by, date, scale, units, sheet size and the
//!    projection symbol.
//! 6. **Dimensions** (ISO 129-1 style): overall width (X) and height (Z) on the front view and
//!    depth (Y) on the top view (falling back to other principal views when those are absent),
//!    with extension lines, dimension lines with open 30° arrowheads and 3.5 mm text in mm.
//!
//! # Conventions
//!
//! - Model axes: X right, Y back, Z up. The front view looks along +Y (from −Y), the top view
//!   down −Z, the right view along −X. The isometric view looks from the front-right-top corner
//!   (direction (1, −1, 1)) and is a true axonometric projection (not enlarged by 1.22).
//! - Sheet coordinates are millimetres with the origin at the bottom-left corner, y up. SVG and
//!   PDF flip/convert as their formats need; DXF entities are written in sheet millimetres.
//! - Lines (ISO 128-20 / 128-24, line group 0.5): visible lines continuous wide (0.5 mm), hidden
//!   lines dashed narrow (0.25 mm, 3 mm dashes, 0.75 mm gaps), dimension lines continuous narrow
//!   (0.25 mm), frame and title block 0.5 mm. Text is Helvetica, sized by cap height.
//!
//! # Limits
//!
//! - Curved faces are drawn from their tessellation: silhouettes follow the facets, so they are
//!   polylines, and a circle is recognised only from 12 or more segments.
//! - Hidden-line removal is O(edges × triangles per grid cell); it is meant for parts of up to
//!   some hundred thousand triangles, not assemblies of millions.
//! - A parts list holds the rows given; rows that name their bodies get a balloon on the
//!   isometric view (or the first view), its leader to a point near the body's corner nearest
//!   the viewer (another part in front of that corner is not seen to).
//! - One section view, cut square to a principal view's line of sight: full, half, or offset
//!   (the plane stepping between depths along the view; ISO 128-44), not broken-out or
//!   aligned (turned) sections; its cut face is hatched at 45°.
//! - One detail view: a circled area of a principal view drawn larger where the sheet has room
//!   (lines clipped to the circle; circles only whole).
//! - No centre lines, auxiliary views, tolerances or GD&T. Only
//!   overall sizes and circle diameters are dimensioned, and dimension placement does not avoid
//!   crossing geometry.
//! - Tangent edges between faces that meet at an angle of more than 0.5° are drawn as visible
//!   lines (ISO 128 would allow narrow or omitted tangent lines).
//! - PDF text uses the standard Helvetica font (WinAnsi); characters outside it print as `?`
//!   (the diameter sign is mapped to `Ø`). DXF is R12 ASCII with no line weights.

mod drawing;
mod dxf;
mod font;
mod geom;
mod hlr;
mod mesh;
mod pdf;
mod section;
mod sheet;
mod svg;
mod view;

pub use drawing::{Anchor, DetailSpec, Drawing, DrawingOptions, Entity, Layer, LengthUnit, PartsRow, PlacedView, make_drawing};
pub use geom::Rect;
pub use hlr::{Circle2, Segment2, ViewProjection, project_view};
pub use mesh::{EdgeOptions, Mesh, WELD_MM};
pub use section::{Section, Step, section_view};
pub use sheet::{Orientation, Projection, STANDARD_SCALES, Scale, SheetSize};
pub use view::ViewKind;

/// Why a drawing could not be made.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawingError {
    /// No bodies, or a body with no positions or no triangles.
    Empty {
        /// Which body (index into the slice given).
        body: usize,
    },
    /// A coordinate or normal is NaN, infinite or beyond ±1e12 mm.
    NonFinite {
        /// Which body.
        body: usize,
        /// What was not finite.
        what: &'static str,
    },
    /// A triangle refers to a vertex that does not exist.
    IndexOutOfRange {
        /// Which body.
        body: usize,
        /// Which triangle.
        triangle: usize,
    },
    /// A triangle has (nearly) zero area, or repeats a vertex.
    DegenerateTriangle {
        /// Which body.
        body: usize,
        /// Which triangle.
        triangle: usize,
    },
    /// `tri_face` or `normals` does not have one entry per triangle / vertex.
    CountMismatch {
        /// Which body.
        body: usize,
        /// Which array.
        what: &'static str,
    },
    /// The body has more vertices than a `u32` index can address.
    TooLarge {
        /// Which body.
        body: usize,
    },
    /// All vertices coincide: the part has no size.
    NoSize,
    /// An option is out of range (named in the message).
    InvalidOption(String),
    /// The views do not fit on the sheet even at the smallest standard scale (or at the fixed
    /// scale asked for).
    DoesNotFit {
        /// The sheet asked for, e.g. "A4 landscape".
        sheet: String,
    },
}

impl std::fmt::Display for DrawingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DrawingError::Empty { body } => write!(f, "body {body} has no geometry (or there are no bodies)"),
            DrawingError::NonFinite { body, what } => write!(f, "body {body}: {what} is not a finite number within ±1e12 mm"),
            DrawingError::IndexOutOfRange { body, triangle } => write!(f, "body {body}: triangle {triangle} refers to a missing vertex"),
            DrawingError::DegenerateTriangle { body, triangle } => write!(f, "body {body}: triangle {triangle} has no area"),
            DrawingError::CountMismatch { body, what } => write!(f, "body {body}: {what} has the wrong number of entries"),
            DrawingError::TooLarge { body } => write!(f, "body {body} has more vertices than fit a 32-bit index"),
            DrawingError::NoSize => write!(f, "the part has no size: all its vertices coincide"),
            DrawingError::InvalidOption(why) => write!(f, "invalid option: {why}"),
            DrawingError::DoesNotFit { sheet } => write!(f, "the views do not fit on {sheet} at any standard scale"),
        }
    }
}

impl std::error::Error for DrawingError {}
