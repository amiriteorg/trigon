//! The drawing sheet: views placed at a standard scale, dimensions, frame and title block.

use crate::DrawingError;
use crate::font::{DIAMETER, fit, text_width};
use crate::geom::{Rect, V2, add2, cross2, dot2, len2, rot2, scale2, sub2};
use crate::hlr::{ViewProjection, project};
use crate::mesh::{EdgeOptions, Mesh, Model};
use crate::section::{Section, hatch, section_view};
use crate::sheet::{Orientation, Projection, STANDARD_SCALES, Scale, SheetSize};
use crate::view::ViewKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The layer (DXF) / style group (SVG, PDF) an entity is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layer {
    /// Visible outlines: continuous wide line.
    Visible,
    /// Hidden outlines: dashed narrow line.
    Hidden,
    /// Dimensions, extension lines, arrowheads and their text: continuous narrow line.
    Dim,
    /// Frame, title block and its text.
    Border,
}

impl Layer {
    /// All layers, in drawing order.
    pub const ALL: [Layer; 4] = [Layer::Border, Layer::Hidden, Layer::Dim, Layer::Visible];

    /// The DXF layer name.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Visible => "VISIBLE",
            Layer::Hidden => "HIDDEN",
            Layer::Dim => "DIM",
            Layer::Border => "BORDER",
        }
    }

    /// Line width in millimetres (ISO 128-20, line group 0.5).
    pub fn line_width_mm(self) -> f64 {
        match self {
            Layer::Visible | Layer::Border => 0.5,
            Layer::Hidden | Layer::Dim => 0.25,
        }
    }

    /// Dash and gap lengths in millimetres, for dashed layers (ISO 128-20 type 02: dash 12 d,
    /// gap 3 d).
    pub fn dash_mm(self) -> Option<(f64, f64)> {
        match self {
            Layer::Hidden => Some((3.0, 0.75)),
            _ => None,
        }
    }
}

/// Horizontal alignment of a text about its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Anchor {
    /// The text starts at the position.
    Left,
    /// The text is centred on the position.
    Center,
    /// The text ends at the position.
    Right,
}

impl Anchor {
    pub(crate) fn fraction(self) -> f64 {
        match self {
            Anchor::Left => 0.0,
            Anchor::Center => 0.5,
            Anchor::Right => 1.0,
        }
    }
}

/// Something drawn on the sheet (sheet millimetres, origin bottom-left, y up).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entity {
    /// A straight line.
    Line {
        /// Layer.
        layer: Layer,
        /// Start.
        a: [f64; 2],
        /// End.
        b: [f64; 2],
    },
    /// A full circle.
    Circle {
        /// Layer.
        layer: Layer,
        /// Centre.
        center: [f64; 2],
        /// Radius.
        radius: f64,
    },
    /// A circular arc, counter-clockwise from `start_deg` to `end_deg`.
    Arc {
        /// Layer.
        layer: Layer,
        /// Centre.
        center: [f64; 2],
        /// Radius.
        radius: f64,
        /// Start angle, degrees from +x.
        start_deg: f64,
        /// End angle, degrees from +x.
        end_deg: f64,
    },
    /// A single line of text, its baseline through `pos`.
    Text {
        /// Layer.
        layer: Layer,
        /// Baseline point the anchor refers to.
        pos: [f64; 2],
        /// Cap height in millimetres.
        height: f64,
        /// Counter-clockwise rotation in degrees.
        rotation_deg: f64,
        /// Horizontal alignment.
        anchor: Anchor,
        /// The text.
        text: String,
    },
}

impl Entity {
    /// The entity's layer.
    pub fn layer(&self) -> Layer {
        match self {
            Entity::Line { layer, .. } | Entity::Circle { layer, .. } | Entity::Arc { layer, .. } | Entity::Text { layer, .. } => *layer,
        }
    }

    /// The area the entity covers (text: an estimate from Helvetica's metrics).
    pub fn bounds(&self) -> Rect {
        let mut r = Rect::empty();
        match self {
            Entity::Line { a, b, .. } => {
                r.include(*a);
                r.include(*b);
            }
            Entity::Circle { center, radius, .. } | Entity::Arc { center, radius, .. } => {
                r.include([center[0] - radius, center[1] - radius]);
                r.include([center[0] + radius, center[1] + radius]);
            }
            Entity::Text { pos, height, rotation_deg, anchor, text, .. } => {
                let w = text_width(text, *height);
                let x0 = -w * anchor.fraction();
                for corner in [[x0, -0.3 * height], [x0 + w, -0.3 * height], [x0, *height], [x0 + w, *height]] {
                    r.include(add2(*pos, rot2(corner, *rotation_deg)));
                }
            }
        }
        r
    }

    fn translated(mut self, d: V2) -> Entity {
        match &mut self {
            Entity::Line { a, b, .. } => {
                *a = add2(*a, d);
                *b = add2(*b, d);
            }
            Entity::Circle { center, .. } | Entity::Arc { center, .. } => *center = add2(*center, d),
            Entity::Text { pos, .. } => *pos = add2(*pos, d),
        }
        self
    }
}

/// Where one view ended up on the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlacedView {
    /// Which view.
    pub view: ViewKind,
    /// Sheet position of the view's model origin (view coordinates (0, 0)).
    pub origin: [f64; 2],
    /// The part's outline on the sheet.
    pub geometry: Rect,
    /// Everything the view draws, dimensions included.
    pub extent: Rect,
    /// The projection, in model units.
    pub projection: ViewProjection,
}

/// What to draw and how.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawingOptions {
    /// Sheet size.
    pub sheet: SheetSize,
    /// Sheet orientation.
    pub orientation: Orientation,
    /// First angle (ISO) or third angle (ANSI).
    pub projection: Projection,
    /// Views to draw; duplicates are ignored.
    pub views: Vec<ViewKind>,
    /// A fixed scale; `None` picks the largest standard scale that fits.
    pub scale: Option<Scale>,
    /// Drawing title.
    pub title: String,
    /// Part name or number.
    pub part_name: String,
    /// Who drew it.
    pub drawn_by: String,
    /// Date text; `None` prints today's date (UTC, YYYY-MM-DD).
    pub date: Option<String>,
    /// Overall width, height and depth dimensions.
    pub dimensions: bool,
    /// Diameters of circles seen face-on in the principal views.
    pub hole_diameters: bool,
    /// Which mesh edges are drawn.
    pub edges: EdgeOptions,
    /// The parts list (bill of materials) drawn on the title block; none when empty.
    #[serde(default)]
    pub parts_list: Vec<PartsRow>,
    /// One of the views drawn cut (SECTION A-A), its cutting plane shown on another view.
    #[serde(default)]
    pub section: Option<Section>,
    /// A principal view whose holes are tagged (A1…) and listed in a table on the title block,
    /// each at its position from the view's lower left corner, with its size.
    #[serde(default)]
    pub hole_table: Option<ViewKind>,
    /// An area of a principal view drawn again larger in a free part of the sheet.
    #[serde(default)]
    pub detail: Option<DetailSpec>,
    /// The unit its lengths are written in (the meshes are in mm whatever it is).
    #[serde(default)]
    pub units: LengthUnit,
}

/// A unit a drawing writes its lengths in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    #[default]
    Mm,
    Cm,
    M,
    In,
}

impl LengthUnit {
    /// What the title block calls it.
    pub fn name(self) -> &'static str {
        match self {
            LengthUnit::Mm => "mm",
            LengthUnit::Cm => "cm",
            LengthUnit::M => "m",
            LengthUnit::In => "in",
        }
    }

    /// `mm` millimetres written in this unit: two decimals in mm and cm, three in m and
    /// inches, without trailing zeros (40 mm reads "40", 1.5748 in reads "1.575").
    pub fn format(self, mm: f64) -> String {
        let (per, decimals) = match self {
            LengthUnit::Mm => (1.0, 2),
            LengthUnit::Cm => (10.0, 2),
            LengthUnit::M => (1000.0, 3),
            LengthUnit::In => (25.4, 3),
        };
        let step = 10f64.powi(decimals);
        let r = (mm / per * step).round() / step;
        if (r - r.round()).abs() < 1e-9 {
            format!("{}", r.round() as i64)
        } else {
            let s = format!("{r:.*}", decimals as usize);
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    }
}

/// A detail view: the area of `view` within `radius` of `center` (model mm in the view's
/// coordinates), drawn `factor` times the sheet's scale.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DetailSpec {
    /// The principal view it details.
    pub view: ViewKind,
    /// Its centre; `None`: the smallest circle the view shows, else the view's middle.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// Its radius; `None`: three times that circle's, else a quarter of the view's larger side.
    #[serde(default)]
    pub radius: Option<f64>,
    /// How many times the sheet's scale.
    pub factor: f64,
}

/// A row of the parts list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartsRow {
    /// Item number, as the balloons would read.
    pub item: String,
    /// Part name or number.
    pub part: String,
    /// What it is.
    #[serde(default)]
    pub description: String,
    /// How many.
    pub quantity: u32,
    /// The bodies (indices into those drawn) the row is: its balloon points at the first.
    #[serde(default)]
    pub bodies: Vec<usize>,
}

impl Default for DrawingOptions {
    fn default() -> Self {
        DrawingOptions {
            sheet: SheetSize::A3,
            orientation: Orientation::Landscape,
            projection: Projection::FirstAngle,
            views: vec![ViewKind::Front, ViewKind::Top, ViewKind::Right, ViewKind::Isometric],
            scale: None,
            title: "Drawing".into(),
            part_name: "Part".into(),
            drawn_by: "Trigon".into(),
            date: None,
            dimensions: true,
            hole_diameters: true,
            edges: EdgeOptions::default(),
            parts_list: Vec::new(),
            section: None,
            hole_table: None,
            detail: None,
            units: LengthUnit::Mm,
        }
    }
}

/// A finished drawing sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    /// Sheet width in millimetres.
    pub width: f64,
    /// Sheet height in millimetres.
    pub height: f64,
    /// Sheet size.
    pub sheet: SheetSize,
    /// Orientation.
    pub orientation: Orientation,
    /// Projection method.
    pub projection: Projection,
    /// The scale used.
    pub scale: Scale,
    /// The frame (drawing area border).
    pub frame: Rect,
    /// The title block.
    pub title_block: Rect,
    /// The parts list on the title block; empty when there is none.
    pub parts_list: Rect,
    /// The hole table on the parts list or the title block; empty when there is none.
    pub hole_table: Rect,
    /// The detail view (its circle and label); empty when there is none.
    pub detail: Rect,
    /// The views as placed.
    pub views: Vec<PlacedView>,
    /// Everything to draw.
    pub entities: Vec<Entity>,
}

impl Drawing {
    /// The sheet as SVG (millimetre units, viewBox in millimetres).
    pub fn to_svg(&self) -> String {
        crate::svg::write(self)
    }
    /// The sheet as a single-page PDF.
    pub fn to_pdf(&self) -> Vec<u8> {
        crate::pdf::write(self)
    }
    /// The sheet as DXF R12 ASCII (sheet millimetres).
    pub fn to_dxf(&self) -> String {
        crate::dxf::write(self)
    }
    /// Every text on the sheet.
    pub fn texts(&self) -> Vec<&str> {
        self.entities
            .iter()
            .filter_map(|e| match e {
                Entity::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

// Sheet layout (millimetres).
const FRAME_LEFT: f64 = 20.0;
const FRAME_OTHER: f64 = 10.0;
const TITLE_W: f64 = 180.0;
const TITLE_ROW: f64 = 12.0;
const PARTS_ROW: f64 = 7.0;
const HOLE_TAG: f64 = 2.5;
const AREA_MARGIN: f64 = 5.0;
const VIEW_GAP: f64 = 6.0;
// Dimensions (ISO 129-1 style).
const DIM_OFFSET: f64 = 10.0;
const EXT_GAP: f64 = 1.0;
const EXT_OVER: f64 = 2.0;
const ARROW: f64 = 3.0;
const ARROW_HALF_ANGLE: f64 = 15.0;
const DIM_TEXT: f64 = 3.5;
const TEXT_GAP: f64 = 1.0;
const LEADER: f64 = 8.0;
// Sections (ISO 128-50): hatching pitch, the cutting plane's overrun and arrows, the label.
const HATCH: f64 = 3.0;
const CUT_OVERRUN: f64 = 3.0;
const CUT_ARROW: f64 = 7.0;
const CUT_THICK: f64 = 4.0;
const SECTION_TEXT: f64 = 5.0;
const DETAIL_LETTER: &str = "A";
// Balloons (ISO 6433): radius, their clearance from the part, number height.
const BALLOON: f64 = 5.0;
const BALLOON_GAP: f64 = 8.0;
const BALLOON_TEXT: f64 = 3.5;

/// Makes a drawing of the bodies.
pub fn make_drawing(bodies: &[Mesh], opts: &DrawingOptions) -> Result<Drawing, DrawingError> {
    let model = Model::build(bodies, &opts.edges)?;
    let mut views: Vec<ViewKind> = Vec::new();
    for v in &opts.views {
        if !views.contains(v) {
            views.push(*v);
        }
    }
    if views.is_empty() {
        return Err(DrawingError::InvalidOption("no views asked for".into()));
    }
    if let Some(s) = opts.scale
        && (s.num == 0 || s.den == 0)
    {
        return Err(DrawingError::InvalidOption("scale parts must be positive".into()));
    }
    if let Some(s) = &opts.section
        && !views.contains(&s.view)
    {
        return Err(DrawingError::InvalidOption(format!("the section's view, {}, is not among the views", s.view.name())));
    }
    let projections: Vec<ViewProjection> = views
        .iter()
        .map(|&v| match &opts.section {
            Some(s) if s.view == v => section_view(bodies, s, &opts.edges),
            _ => Ok(project(&model, v)),
        })
        .collect::<Result<_, _>>()?;
    let cut_lines = cutting_planes(&views, bodies, opts.section.as_ref());
    // Balloons go on the isometric view, where every part shows, or the first view.
    let balloon_view = views.iter().position(|v| *v == ViewKind::Isometric).unwrap_or(0);
    let balloons = views.get(balloon_view).map(|v| balloon_anchors(bodies, &opts.parts_list, *v)).unwrap_or_default();
    let dims = assign_dimensions(&views);
    let arrangements = grid_cells(&views, opts.projection);

    let (width, height) = opts.sheet.size_mm(opts.orientation);
    let frame = Rect::new([FRAME_LEFT, FRAME_OTHER], [width - FRAME_OTHER, height - FRAME_OTHER]);
    let tb_w = TITLE_W.min(frame.width());
    let title_block = Rect::new([frame.max[0] - tb_w, frame.min[1]], [frame.max[0], frame.min[1] + 3.0 * TITLE_ROW]);
    let parts_list = if opts.parts_list.is_empty() {
        Rect::empty()
    } else {
        let rows = opts.parts_list.len() + 1;
        Rect::new([title_block.min[0], title_block.max[1]], [title_block.max[0], title_block.max[1] + rows as f64 * PARTS_ROW])
    };
    let below_table = if parts_list.is_empty() { title_block.max[1] } else { parts_list.max[1] };
    // The hole table's rows and the tags on its view, from that view's circles.
    let (hole_rows, hole_tags) = match opts.hole_table {
        Some(v) => {
            let Some(p) = views.iter().position(|x| *x == v).and_then(|i| projections.get(i)).filter(|_| v.is_principal()) else {
                return Err(DrawingError::InvalidOption(format!("the hole table's view, {}, is not a principal view on the sheet", v.name())));
            };
            hole_table_rows(p, opts.units)
        }
        None => (Vec::new(), Vec::new()),
    };
    let hole_table = if opts.hole_table.is_none() {
        Rect::empty()
    } else {
        Rect::new([title_block.min[0], below_table], [title_block.max[0], below_table + (hole_rows.len() + 1) as f64 * PARTS_ROW])
    };
    let above = if hole_table.is_empty() { below_table } else { hole_table.max[1] };
    // The detail's view, centre and radius (model mm).
    let detail = match opts.detail {
        Some(spec) => {
            let Some(i) = views.iter().position(|x| *x == spec.view).filter(|_| spec.view.is_principal()) else {
                return Err(DrawingError::InvalidOption(format!("the detail's view, {}, is not a principal view on the sheet", spec.view.name())));
            };
            if !(spec.factor > 1.0 && spec.factor <= 50.0) {
                return Err(DrawingError::InvalidOption("a detail is drawn more than 1 and at most 50 times larger".into()));
            }
            projections.get(i).map(|p| (i, spec, detail_area(p, &spec)))
        }
        None => None,
    };
    let area = Rect::new([frame.min[0] + AREA_MARGIN, above + AREA_MARGIN], [frame.max[0] - AREA_MARGIN, frame.max[1] - AREA_MARGIN]);
    let sheet_name = format!("{} {}", opts.sheet.name(), if opts.orientation == Orientation::Landscape { "landscape" } else { "portrait" });
    if area.is_empty() {
        return Err(DrawingError::DoesNotFit { sheet: sheet_name });
    }

    let candidates: Vec<Scale> = match opts.scale {
        Some(s) => vec![s],
        None => STANDARD_SCALES.to_vec(),
    };
    for scale in candidates {
        let k = scale.factor();
        let blocks: Vec<Block> = projections
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let here = if i == balloon_view { balloons.as_slice() } else { &[] };
                let tags = if opts.hole_table == Some(p.view) { Some(hole_tags.as_slice()) } else { None };
                let mut b = view_block(p, k, dims.get(i).map(Vec::as_slice).unwrap_or(&[]), cut_lines.get(i).cloned().flatten(), here, tags, opts);
                if let Some((v, _, (c, r))) = detail
                    && v == i
                {
                    // Where the detail is taken from: circled, lettered.
                    let letters = tags_clear(&[(DETAIL_LETTER.to_string(), c, r)], k, &b.entities, SECTION_TEXT);
                    let (c, r) = (scale2(c, k), r * k);
                    b.entities.push(Entity::Circle { layer: Layer::Dim, center: c, radius: r });
                    b.extent.union(&Rect::new([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]));
                    for letter in letters {
                        b.extent.union(&letter.bounds());
                        b.entities.push(letter);
                    }
                }
                b
            })
            .collect();
        let Some(origins) = arrangements.iter().find_map(|cells| layout(&blocks, cells, &area)) else { continue };
        // The detail itself, in the first free place on the sheet (else a smaller scale).
        let detail_drawn = match detail {
            Some((i, spec, (c, r))) => {
                let Some(p) = projections.get(i) else { continue };
                let block = detail_block(p, c, r, k * spec.factor, &detail_scale(scale, spec.factor));
                let taken: Vec<Rect> = blocks.iter().zip(&origins).map(|(b, o)| b.extent.translated(*o)).collect();
                let Some(at) = free_place(&block.extent, &taken, &area) else { continue };
                Some((block, at))
            }
            None => None,
        };
        let mut entities = Vec::new();
        entities.extend(frame_lines(&frame));
        let date = opts.date.clone().unwrap_or_else(today);
        entities.extend(title_block_entities(&title_block, opts, scale, &date));
        if !parts_list.is_empty() {
            entities.extend(parts_list_entities(&parts_list, &opts.parts_list));
        }
        if !hole_table.is_empty() {
            entities.extend(table_entities(&hole_table, &HOLE_COLUMNS, ["TAG", "X", "Y", "SIZE"], &hole_rows));
        }
        let mut detail_rect = Rect::empty();
        if let Some((block, at)) = detail_drawn {
            detail_rect = block.extent.translated(at);
            entities.extend(block.entities.into_iter().map(|e| e.translated(at)));
        }
        let mut placed = Vec::new();
        for ((block, origin), proj) in blocks.into_iter().zip(origins).zip(projections) {
            entities.extend(block.entities.into_iter().map(|e| e.translated(origin)));
            placed.push(PlacedView {
                view: proj.view,
                origin,
                geometry: block.geometry.translated(origin),
                extent: block.extent.translated(origin),
                projection: proj,
            });
        }
        return Ok(Drawing {
            width,
            height,
            sheet: opts.sheet,
            orientation: opts.orientation,
            projection: opts.projection,
            scale,
            frame,
            title_block,
            parts_list,
            hole_table,
            detail: detail_rect,
            views: placed,
            entities,
        });
    }
    Err(DrawingError::DoesNotFit { sheet: sheet_name })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DimDir {
    Horizontal,
    Vertical,
}

/// Overall width (X), height (Z) and depth (Y): each on the first view, in order of
/// preference, that shows it, along that view's screen axis.
fn assign_dimensions(views: &[ViewKind]) -> Vec<Vec<DimDir>> {
    use ViewKind::*;
    let mut out = vec![Vec::new(); views.len()];
    let prefs: [(usize, [ViewKind; 4]); 3] = [(0, [Front, Top, Back, Bottom]), (2, [Front, Right, Left, Back]), (1, [Top, Right, Left, Bottom])];
    for (axis, order) in prefs {
        let Some((i, v)) = order.iter().find_map(|v| views.iter().position(|x| x == v).map(|i| (i, *v))) else { continue };
        let (r, u, _) = v.basis();
        let dir = if r[axis].abs() > 0.5 {
            DimDir::Horizontal
        } else if u[axis].abs() > 0.5 {
            DimDir::Vertical
        } else {
            continue;
        };
        if let Some(slot) = out.get_mut(i)
            && !slot.contains(&dir)
        {
            slot.push(dir);
        }
    }
    out
}

/// Grid cell (column, row) of each view; row +1 is above the front view. The isometric view
/// may take any free cell, so there is one arrangement per free cell, the usual one (top right)
/// first; the drawing uses the first that fits at the largest scale.
fn grid_cells(views: &[ViewKind], projection: Projection) -> Vec<Vec<(i32, i32)>> {
    let third = projection == Projection::ThirdAngle;
    let cells: Vec<(i32, i32)> = views
        .iter()
        .map(|v| match v {
            ViewKind::Front => (0, 0),
            ViewKind::Back => (2, 0),
            ViewKind::Top => (0, if third { 1 } else { -1 }),
            ViewKind::Bottom => (0, if third { -1 } else { 1 }),
            ViewKind::Right => (if third { 1 } else { -1 }, 0),
            ViewKind::Left => (if third { -1 } else { 1 }, 0),
            ViewKind::Isometric => (i32::MAX, i32::MAX),
        })
        .collect();
    let taken: Vec<(i32, i32)> = cells.iter().copied().filter(|c| c.0 != i32::MAX).collect();
    let free: Vec<(i32, i32)> =
        [(1, 1), (1, -1), (-1, 1), (-1, -1), (1, 0), (-1, 0), (2, 1), (3, 0)].into_iter().filter(|c| !taken.contains(c)).collect();
    if !cells.iter().any(|c| c.0 == i32::MAX) || free.is_empty() {
        let fallback = cells.iter().map(|&c| if c.0 == i32::MAX { (3, 0) } else { c }).collect();
        return vec![fallback];
    }
    free.into_iter().map(|cell| cells.iter().map(|&c| if c.0 == i32::MAX { cell } else { c }).collect()).collect()
}

/// One view drawn at a scale, in coordinates relative to its model origin.
struct Block {
    entities: Vec<Entity>,
    geometry: Rect,
    extent: Rect,
}

/// Where a view shows the section's plane edge-on: pieces of a line `x = at` (`vertical`) or
/// `y = at` in the view's model coordinates, each over a stretch along the line (`lo` to `hi`,
/// open ends infinite), in order along it; and the direction the section is seen in. A full
/// section is one piece across; a half section's from the middle out across its cut half; an
/// offset section's steps from depth to depth.
#[derive(Clone, Debug)]
struct CutLine {
    vertical: bool,
    pieces: Vec<CutPiece>,
    sight: V2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CutPiece {
    lo: f64,
    hi: f64,
    at: f64,
}

/// For each view, the cutting plane it shows: on the first other principal view that sees
/// the plane edge-on (and, for a half or offset section, along the way the section's bands
/// run, so their ends and steps show).
fn cutting_planes(views: &[ViewKind], bodies: &[Mesh], section: Option<&Section>) -> Vec<Option<CutLine>> {
    let mut out = vec![None; views.len()];
    let Some(s) = section else { return out };
    let Ok(bands) = s.bands(bodies) else { return out };
    let (split, _, toward) = s.view.basis();
    let banded = bands.len() > 1;
    let found = views.iter().enumerate().find_map(|(i, v)| {
        if *v == s.view || !v.is_principal() {
            return None;
        }
        let (r, u, _) = v.basis();
        let sight = [-crate::geom::dot3(toward, r), -crate::geom::dot3(toward, u)];
        let (along_r, along_u) = (crate::geom::dot3(r, toward), crate::geom::dot3(u, toward));
        // The line runs along `line` at `x = depth * along` (vertical) or `y = …`.
        let (vertical, along, line) = if along_r.abs() > 0.5 {
            (true, along_r, u)
        } else if along_u.abs() > 0.5 {
            (false, along_u, r)
        } else {
            return None;
        };
        // The bands' boundaries along the line: the section's right axis is the line's
        // direction (d = 1) or its reverse (d = -1); across it, the bands do not show here.
        let d = crate::geom::dot3(line, split);
        if banded && d.abs() < 0.5 {
            return None;
        }
        let d = if d.abs() < 0.5 { 1.0 } else { d.signum() };
        let mut pieces: Vec<CutPiece> = bands
            .iter()
            .filter_map(|b| {
                let depth = b.depth?;
                let (lo, hi) = if d > 0.0 { (b.lo, b.hi) } else { (-b.hi, -b.lo) };
                Some(CutPiece { lo, hi, at: depth * along })
            })
            .collect();
        pieces.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        Some((i, CutLine { vertical, pieces, sight }))
    });
    if let Some((i, line)) = found
        && let Some(slot) = out.get_mut(i)
    {
        *slot = Some(line);
    }
    out
}

/// The cutting plane drawn on a view (sheet millimetres): a chain line along each piece across
/// the part (`geometry`), a short thick line where it steps from one depth to the next, and
/// outside all else on the view (`clear`, its dimensions too) a thick end at each open end with
/// an arrow looking the way the section is seen and its letter (ISO 128-40, 128-44).
fn cut_line_entities(line: &CutLine, geometry: &Rect, clear: &Rect, k: f64) -> Vec<Entity> {
    let axis = if line.vertical { 1 } else { 0 };
    let point = |t: f64, at: f64| if line.vertical { [at, t] } else { [t, at] };
    let mut v = Vec::new();
    for piece in &line.pieces {
        let at = piece.at * k;
        let lo = (piece.lo * k).max(geometry.min[axis] - CUT_OVERRUN);
        let hi = (piece.hi * k).min(geometry.max[axis] + CUT_OVERRUN);
        // Long dash, gap, dot, gap (ISO 128-20 type 04).
        let mut t = lo;
        while t < hi {
            for (len, gap) in [(10.0, 1.5), (0.5, 1.5)] {
                let t1 = (t + len).min(hi);
                if t1 > t {
                    v.push(Entity::Line { layer: Layer::Dim, a: point(t, at), b: point(t1, at) });
                }
                t = t1 + gap;
            }
        }
    }
    // Each step: a thick line across, from one depth to the next.
    for pair in line.pieces.windows(2) {
        let t = pair[0].hi * k;
        v.push(Entity::Line { layer: Layer::Visible, a: point(t, pair[0].at * k), b: point(t, pair[1].at * k) });
    }
    let sight = scale2(line.sight, 1.0 / len2(line.sight).max(1e-12));
    let (Some(first), Some(last)) = (line.pieces.first(), line.pieces.last()) else { return v };
    let ends = [(clear.min[axis] - 1.0, -1.0, first), (clear.max[axis] + 1.0, 1.0, last)];
    for (inner, outward, piece) in ends.into_iter().filter(|(_, outward, p)| if *outward < 0.0 { p.lo.is_infinite() } else { p.hi.is_infinite() }) {
        let at = piece.at * k;
        let outer = point(inner + outward * CUT_THICK, at);
        v.push(Entity::Line { layer: Layer::Visible, a: point(inner, at), b: outer });
        let tail = sub2(outer, scale2(sight, CUT_ARROW));
        v.push(Entity::Line { layer: Layer::Dim, a: tail, b: outer });
        v.extend(arrow(outer, sight));
        // Behind the arrow's tail, in line with it. The letter's middle is placed; its
        // baseline is half its height below.
        let middle = sub2(tail, scale2(sight, 1.5 + SECTION_TEXT / 2.0));
        let letter = [middle[0], middle[1] - SECTION_TEXT / 2.0];
        v.push(Entity::Text { layer: Layer::Dim, pos: letter, height: SECTION_TEXT, rotation_deg: 0.0, anchor: Anchor::Center, text: "A".into() });
    }
    v
}

/// Where each parts list row's balloon points, on `view` (model units): a point on its first
/// body near the corner nearest the viewer, a little in from it so the dot is on the part.
fn balloon_anchors(bodies: &[Mesh], rows: &[PartsRow], view: ViewKind) -> Vec<(String, V2)> {
    let (r, u, w) = view.basis();
    let flat = |p: [f64; 3]| [crate::geom::dot3(p, r), crate::geom::dot3(p, u)];
    rows.iter()
        .filter_map(|row| {
            let body = bodies.get(*row.bodies.first()?)?;
            let nearest = body.positions.iter().copied().max_by(|a, b| crate::geom::dot3(*a, w).total_cmp(&crate::geom::dot3(*b, w)))?;
            let mut bounds = Rect::empty();
            for p in &body.positions {
                bounds.include(flat(*p));
            }
            let middle = [(bounds.min[0] + bounds.max[0]) / 2.0, (bounds.min[1] + bounds.max[1]) / 2.0];
            let corner = flat(nearest);
            Some((row.item.clone(), add2(corner, scale2(sub2(middle, corner), 0.15))))
        })
        .collect()
}

/// Balloons around a view (sheet millimetres; `anchors` scaled already): each on a ring clear
/// of the part, in the direction of its anchor from the part's middle, spread so none
/// overlap, with a leader to a dot at its anchor.
fn balloon_entities(anchors: &[(String, V2)], geometry: &Rect) -> Vec<Entity> {
    let pad = BALLOON_GAP + BALLOON;
    let ring = Rect::new([geometry.min[0] - pad, geometry.min[1] - pad], [geometry.max[0] + pad, geometry.max[1] + pad]);
    let (w, h) = (ring.width(), ring.height());
    let perimeter = 2.0 * (w + h);
    let middle = [(ring.min[0] + ring.max[0]) / 2.0, (ring.min[1] + ring.max[1]) / 2.0];
    // Distance along the ring, counter-clockwise from its bottom left corner, of a point on it.
    let along = |p: V2| {
        if (p[1] - ring.min[1]).abs() < 1e-9 {
            p[0] - ring.min[0]
        } else if (p[0] - ring.max[0]).abs() < 1e-9 {
            w + p[1] - ring.min[1]
        } else if (p[1] - ring.max[1]).abs() < 1e-9 {
            w + h + ring.max[0] - p[0]
        } else {
            2.0 * w + h + ring.max[1] - p[1]
        }
    };
    let at = |s: f64| {
        let s = s.rem_euclid(perimeter);
        if s < w {
            [ring.min[0] + s, ring.min[1]]
        } else if s < w + h {
            [ring.max[0], ring.min[1] + s - w]
        } else if s < 2.0 * w + h {
            [ring.max[0] - (s - w - h), ring.max[1]]
        } else {
            [ring.min[0], ring.max[1] - (s - 2.0 * w - h)]
        }
    };
    let mut placed: Vec<(f64, &str, V2)> = anchors
        .iter()
        .map(|(item, tip)| {
            // Out from the middle through the anchor, to the ring.
            let d = sub2(*tip, middle);
            let d = if len2(d) < 1e-9 { [1.0, 1.0] } else { d };
            let t = [(w / 2.0) / d[0].abs().max(1e-12), (h / 2.0) / d[1].abs().max(1e-12)];
            let q = add2(middle, scale2(d, t[0].min(t[1])));
            let q = [q[0].clamp(ring.min[0], ring.max[0]), q[1].clamp(ring.min[1], ring.max[1])];
            (along(q), item.as_str(), *tip)
        })
        .collect();
    placed.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Apart by a diameter and a little along the ring, with room for a corner between.
    let gap = (2.0 * BALLOON + 2.0) * std::f64::consts::SQRT_2;
    for i in 1..placed.len() {
        let before = placed[i - 1].0;
        if let Some(p) = placed.get_mut(i) {
            p.0 = p.0.max(before + gap);
        }
    }
    let mut v = Vec::new();
    for (s, item, tip) in placed {
        let c = at(s);
        let toward = sub2(tip, c);
        let rim = add2(c, scale2(toward, BALLOON / len2(toward).max(1e-12)));
        v.push(Entity::Circle { layer: Layer::Dim, center: c, radius: BALLOON });
        v.push(Entity::Text {
            layer: Layer::Dim,
            pos: [c[0], c[1] - BALLOON_TEXT / 2.0],
            height: BALLOON_TEXT,
            rotation_deg: 0.0,
            anchor: Anchor::Center,
            text: fit(item, BALLOON_TEXT, 2.0 * BALLOON - 1.5),
        });
        v.push(Entity::Line { layer: Layer::Dim, a: rim, b: tip });
        v.push(Entity::Circle { layer: Layer::Dim, center: tip, radius: 0.6 });
    }
    v
}

/// `tags`: the view's holes tagged for the hole table (its diameters are not labelled then).
fn view_block(
    p: &ViewProjection,
    k: f64,
    dims: &[DimDir],
    cut_line: Option<CutLine>,
    balloons: &[(String, V2)],
    tags: Option<&[HoleTag]>,
    opts: &DrawingOptions,
) -> Block {
    let mut entities = Vec::new();
    for (segs, layer) in [(&p.hidden, Layer::Hidden), (&p.visible, Layer::Visible)] {
        for s in segs {
            entities.push(Entity::Line { layer, a: scale2(s.a, k), b: scale2(s.b, k) });
        }
    }
    for (circles, layer) in [(&p.hidden_circles, Layer::Hidden), (&p.visible_circles, Layer::Visible)] {
        for c in circles {
            entities.push(Entity::Circle { layer, center: scale2(c.center, k), radius: c.radius * k });
        }
    }
    let geometry = Rect::new(scale2(p.bounds.min, k), scale2(p.bounds.max, k));
    for s in hatch(&p.cut, HATCH / k) {
        entities.push(Entity::Line { layer: Layer::Dim, a: scale2(s.a, k), b: scale2(s.b, k) });
    }
    if opts.dimensions {
        for d in dims {
            match d {
                DimDir::Horizontal => {
                    entities.extend(dim_horizontal(geometry.min[0], geometry.max[0], geometry.min[1], &opts.units.format(p.bounds.width())))
                }
                DimDir::Vertical => {
                    entities.extend(dim_vertical(geometry.min[1], geometry.max[1], geometry.min[0], &opts.units.format(p.bounds.height())))
                }
            }
        }
    }
    if let Some(tags) = tags {
        let placed = hole_tags(tags, k, &entities);
        entities.extend(placed);
    }
    if opts.hole_diameters && p.view.is_principal() && tags.is_none() {
        // Holes of one size are labelled once, "12× ⌀3.5", on the one furthest up and right
        // (a label per hole piles up on a pattern).
        // Grouped by the size the label prints: a hole whose rim was fitted from two
        // tessellations comes out a hair different and still reads the same.
        let mut groups: Vec<(f64, Vec<V2>)> = Vec::new();
        for c in &p.visible_circles {
            let printed = opts.units.format(2.0 * c.radius);
            let same = |r: f64| opts.units.format(2.0 * r) == printed;
            match groups.iter_mut().find(|(r, _)| same(*r)) {
                Some((_, centres)) => {
                    if !centres.iter().any(|cc| (cc[0] - c.center[0]).abs() < 1e-9 && (cc[1] - c.center[1]).abs() < 1e-9) {
                        centres.push(c.center);
                    }
                }
                None => groups.push((c.radius, vec![c.center])),
            }
        }
        // Each label goes where its leader crosses no label or leader already placed and its
        // text overlaps none, nor the overall dimensions: tried on each hole of the group
        // (top right first), each diagonal (up and right first) and longer leaders in turn.
        let mut boxes: Vec<Rect> = entities.iter().filter(|e| matches!(e, Entity::Text { .. })).map(Entity::bounds).collect();
        let mut leaders: Vec<(V2, V2)> = Vec::new();
        // Text is better off the part's own lines too, where it can be.
        let lines: Vec<(V2, V2)> = entities
            .iter()
            .filter_map(|e| match e {
                Entity::Line { layer: Layer::Visible | Layer::Hidden, a, b } => Some((*a, *b)),
                _ => None,
            })
            .collect();
        let circles: Vec<(V2, f64)> = entities
            .iter()
            .filter_map(|e| match e {
                Entity::Circle { center, radius, .. } => Some((*center, *radius)),
                _ => None,
            })
            .collect();
        let on_the_part = |r: &Rect| {
            lines.iter().any(|l| r.crossed_by(*l))
                || circles.iter().any(|(c, radius)| {
                    // The circle's outline runs through the box: its centre is no further than
                    // the radius from the nearest point and no nearer than it from the furthest.
                    let near = [c[0].clamp(r.min[0], r.max[0]), c[1].clamp(r.min[1], r.max[1])];
                    let far = [
                        if c[0] < (r.min[0] + r.max[0]) / 2.0 { r.max[0] } else { r.min[0] },
                        if c[1] < (r.min[1] + r.max[1]) / 2.0 { r.max[1] } else { r.min[1] },
                    ];
                    len2(sub2(near, *c)) < *radius && len2(sub2(far, *c)) > *radius
                })
        };
        for (radius, centres) in &groups {
            let size = format!("{DIAMETER}{}", opts.units.format(2.0 * radius));
            let text = if centres.len() > 1 { format!("{}× {size}", centres.len()) } else { size };
            let mut holes = centres.clone();
            holes.sort_by(|a, b| (b[0] + b[1]).total_cmp(&(a[0] + a[1])));
            holes.truncate(4);
            let r = radius * k;
            let mut first = None;
            let mut chosen = None;
            'search: for off_the_part in [true, false] {
                for len in [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0].map(|m| m * LEADER) {
                    for dir in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]] {
                        for at in &holes {
                            let label = Label::new(scale2(*at, k), r, len, dir, &text);
                            let clear = !boxes.iter().any(|b| label.leader_crosses(b) || label.area.overlaps(b))
                                && !leaders.iter().any(|l| segments_meet(*l, label.leader) || label.area.crossed_by(*l))
                                && !(off_the_part && on_the_part(&label.area));
                            if clear {
                                chosen = Some(label);
                                break 'search;
                            }
                            first.get_or_insert(label);
                        }
                    }
                }
            }
            let Some(label) = chosen.or(first) else { continue };
            boxes.push(label.area);
            leaders.push(label.leader);
            entities.extend(label.entities);
        }
    }
    let mut extent = geometry;
    for e in &entities {
        extent.union(&e.bounds());
    }
    let anchors: Vec<(String, V2)> = balloons.iter().map(|(item, a)| (item.clone(), scale2(*a, k))).collect();
    for e in balloon_entities(&anchors, &geometry) {
        extent.union(&e.bounds());
        entities.push(e);
    }
    if let Some(line) = &cut_line {
        for e in cut_line_entities(line, &geometry, &extent, k) {
            extent.union(&e.bounds());
            entities.push(e);
        }
    }
    if !p.cut.is_empty() {
        let label = Entity::Text {
            layer: Layer::Dim,
            pos: [(geometry.min[0] + geometry.max[0]) / 2.0, extent.min[1] - 3.0 - SECTION_TEXT],
            height: SECTION_TEXT,
            rotation_deg: 0.0,
            anchor: Anchor::Center,
            text: "SECTION A-A".into(),
        };
        extent.union(&label.bounds());
        entities.push(label);
    }
    Block { entities, geometry, extent }
}

/// Places the blocks on the grid, columns and rows aligned, centred in `area`; `None` when
/// they do not fit.
fn layout(blocks: &[Block], cells: &[(i32, i32)], area: &Rect) -> Option<Vec<V2>> {
    let mut cols: BTreeMap<i32, (f64, f64)> = BTreeMap::new();
    let mut rows: BTreeMap<i32, (f64, f64)> = BTreeMap::new();
    for (b, &(c, r)) in blocks.iter().zip(cells) {
        let e = cols.entry(c).or_insert((f64::INFINITY, f64::NEG_INFINITY));
        *e = (e.0.min(b.extent.min[0]), e.1.max(b.extent.max[0]));
        let e = rows.entry(r).or_insert((f64::INFINITY, f64::NEG_INFINITY));
        *e = (e.0.min(b.extent.min[1]), e.1.max(b.extent.max[1]));
    }
    let mut col_x: BTreeMap<i32, f64> = BTreeMap::new();
    let mut cursor = 0.0;
    for (&c, &(lo, hi)) in &cols {
        let x = cursor - lo;
        col_x.insert(c, x);
        cursor = x + hi + VIEW_GAP;
    }
    let total_w = cursor - VIEW_GAP;
    let mut row_y: BTreeMap<i32, f64> = BTreeMap::new();
    let mut cursor = 0.0;
    for (&r, &(lo, hi)) in rows.iter().rev() {
        let y = cursor - hi;
        row_y.insert(r, y);
        cursor = y + lo - VIEW_GAP;
    }
    let total_h = -(cursor + VIEW_GAP);
    if !(total_w <= area.width() && total_h <= area.height()) {
        return None;
    }
    let dx = area.min[0] + (area.width() - total_w) / 2.0;
    let dy = area.max[1] - (area.height() - total_h) / 2.0;
    cells.iter().map(|(c, r)| Some([col_x.get(c)? + dx, row_y.get(r)? + dy])).collect()
}

/// An open arrowhead with its tip at `tip`, pointing along unit `dir`.
fn arrow(tip: V2, dir: V2) -> [Entity; 2] {
    let back = scale2(dir, -ARROW);
    [
        Entity::Line { layer: Layer::Dim, a: tip, b: add2(tip, rot2(back, ARROW_HALF_ANGLE)) },
        Entity::Line { layer: Layer::Dim, a: tip, b: add2(tip, rot2(back, -ARROW_HALF_ANGLE)) },
    ]
}

fn dim_text(pos: V2, rotation_deg: f64, anchor: Anchor, text: &str) -> Entity {
    Entity::Text { layer: Layer::Dim, pos, height: DIM_TEXT, rotation_deg, anchor, text: text.to_string() }
}

/// A horizontal dimension from x0 to x1, below the geometry whose lower edge is `y_edge`.
fn dim_horizontal(x0: f64, x1: f64, y_edge: f64, text: &str) -> Vec<Entity> {
    let yd = y_edge - DIM_OFFSET;
    let mut v = vec![
        Entity::Line { layer: Layer::Dim, a: [x0, y_edge - EXT_GAP], b: [x0, yd - EXT_OVER] },
        Entity::Line { layer: Layer::Dim, a: [x1, y_edge - EXT_GAP], b: [x1, yd - EXT_OVER] },
        Entity::Line { layer: Layer::Dim, a: [x0, yd], b: [x1, yd] },
    ];
    v.extend(arrow([x0, yd], [-1.0, 0.0]));
    v.extend(arrow([x1, yd], [1.0, 0.0]));
    v.push(dim_text([(x0 + x1) / 2.0, yd + TEXT_GAP], 0.0, Anchor::Center, text));
    v
}

/// A vertical dimension from y0 to y1, left of the geometry whose left edge is `x_edge`; the
/// text reads from the right (rotated 90°), as ISO 129-1 asks.
fn dim_vertical(y0: f64, y1: f64, x_edge: f64, text: &str) -> Vec<Entity> {
    let xd = x_edge - DIM_OFFSET;
    let mut v = vec![
        Entity::Line { layer: Layer::Dim, a: [x_edge - EXT_GAP, y0], b: [xd - EXT_OVER, y0] },
        Entity::Line { layer: Layer::Dim, a: [x_edge - EXT_GAP, y1], b: [xd - EXT_OVER, y1] },
        Entity::Line { layer: Layer::Dim, a: [xd, y0], b: [xd, y1] },
    ];
    v.extend(arrow([xd, y0], [0.0, -1.0]));
    v.extend(arrow([xd, y1], [0.0, 1.0]));
    v.push(dim_text([xd - TEXT_GAP, (y0 + y1) / 2.0], 90.0, Anchor::Center, text));
    v
}

/// A diameter by leader: an arrow onto the circle along the diagonal `dir` (signs of x and y),
/// a leader `leader` long out, a shoulder toward the same side and the text on it.
struct Label {
    entities: Vec<Entity>,
    /// From the circle to the shoulder.
    leader: (V2, V2),
    /// The shoulder and the text.
    area: Rect,
}

impl Label {
    fn new(center: V2, radius: f64, leader: f64, dir: [f64; 2], text: &str) -> Label {
        let d = scale2(dir, std::f64::consts::FRAC_1_SQRT_2);
        let p = add2(center, scale2(d, radius));
        let q = add2(p, scale2(d, leader));
        let shoulder = text_width(text, DIM_TEXT) + 2.0;
        let end = [q[0] + dir[0] * shoulder, q[1]];
        let (pos, anchor) = if dir[0] > 0.0 { ([q[0] + 1.0, q[1] + TEXT_GAP], Anchor::Left) } else { ([q[0] - 1.0, q[1] + TEXT_GAP], Anchor::Right) };
        let words = dim_text(pos, 0.0, anchor, text);
        let mut area = words.bounds();
        area.include(q);
        area.include(end);
        let mut entities = vec![Entity::Line { layer: Layer::Dim, a: p, b: q }, Entity::Line { layer: Layer::Dim, a: q, b: end }];
        entities.extend(arrow(p, scale2(d, -1.0)));
        entities.push(words);
        Label { entities, leader: (p, q), area }
    }

    fn leader_crosses(&self, r: &Rect) -> bool {
        r.crossed_by(self.leader)
    }
}

impl Rect {
    /// Does segment a→b pass through the inside?
    fn crossed_by(&self, (a, b): (V2, V2)) -> bool {
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for k in 0..2 {
            let d = b[k] - a[k];
            if d.abs() < 1e-12 {
                if a[k] <= self.min[k] || a[k] >= self.max[k] {
                    return false;
                }
                continue;
            }
            let (t0, t1) = ((self.min[k] - a[k]) / d, (self.max[k] - a[k]) / d);
            lo = lo.max(t0.min(t1));
            hi = hi.min(t0.max(t1));
        }
        lo < hi
    }
}

/// Do two segments cross or overlap along one line?
fn segments_meet((a, b): (V2, V2), (c, d): (V2, V2)) -> bool {
    let side = |p: V2, q: V2, x: V2| cross2(sub2(q, p), sub2(x, p));
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    let eps = 1e-9 * (1.0 + len2(sub2(b, a)) * len2(sub2(d, c)));
    if d1.abs() <= eps && d2.abs() <= eps {
        // Collinear: do their spans along the line overlap?
        let u = sub2(b, a);
        let (t0, t1) = (dot2(sub2(c, a), u), dot2(sub2(d, a), u));
        return t0.max(t1) > 0.0 && t0.min(t1) < dot2(u, u);
    }
    (d1 > eps && d2 < -eps || d1 < -eps && d2 > eps) && (d3 > eps && d4 < -eps || d3 < -eps && d4 > eps)
}

/// A length for a dimension: whole millimetres without decimals, otherwise up to two.
pub(crate) fn format_mm(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        let s = format!("{r:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn rect_lines(r: &Rect, layer: Layer) -> [Entity; 4] {
    let [x0, y0] = r.min;
    let [x1, y1] = r.max;
    [
        Entity::Line { layer, a: [x0, y0], b: [x1, y0] },
        Entity::Line { layer, a: [x1, y0], b: [x1, y1] },
        Entity::Line { layer, a: [x1, y1], b: [x0, y1] },
        Entity::Line { layer, a: [x0, y1], b: [x0, y0] },
    ]
}

fn frame_lines(frame: &Rect) -> Vec<Entity> {
    rect_lines(frame, Layer::Border).to_vec()
}

fn title_block_entities(tb: &Rect, opts: &DrawingOptions, scale: Scale, date: &str) -> Vec<Entity> {
    let mut v: Vec<Entity> = rect_lines(tb, Layer::Border).to_vec();
    let f = tb.width() / TITLE_W;
    let top = tb.max[1];
    let sheet = opts.sheet.name().to_string();
    let scale_text = scale.to_string();
    // (row from the top, x from, x to, label, value, value height); x in a 180 mm block.
    let cells: [(usize, f64, f64, &str, &str, f64); 11] = [
        (0, 0.0, 120.0, "TITLE", &opts.title, 5.0),
        (0, 120.0, 180.0, "PART", &opts.part_name, 3.5),
        (1, 0.0, 50.0, "DRAWN BY", &opts.drawn_by, 3.5),
        (1, 50.0, 90.0, "DATE", date, 3.5),
        (1, 90.0, 120.0, "SCALE", &scale_text, 3.5),
        (1, 120.0, 150.0, "UNITS", opts.units.name(), 3.5),
        (1, 150.0, 180.0, "SHEET SIZE", &sheet, 3.5),
        (2, 0.0, 40.0, "PROJECTION", "", 3.5),
        (2, 40.0, 90.0, "METHOD", opts.projection.label(), 3.5),
        (2, 90.0, 130.0, "SHEET", "1 / 1", 3.5),
        (2, 130.0, 180.0, "SOFTWARE", "Trigon", 3.5),
    ];
    for row in 1..3 {
        let y = top - row as f64 * TITLE_ROW;
        v.push(Entity::Line { layer: Layer::Border, a: [tb.min[0], y], b: [tb.max[0], y] });
    }
    for (row, x0, x1, label, value, h) in cells {
        let (cx0, cx1) = (tb.min[0] + x0 * f, tb.min[0] + x1 * f);
        let (cy1, cy0) = (top - row as f64 * TITLE_ROW, top - (row + 1) as f64 * TITLE_ROW);
        if x0 > 0.0 {
            v.push(Entity::Line { layer: Layer::Border, a: [cx0, cy0], b: [cx0, cy1] });
        }
        let room = cx1 - cx0 - 3.0;
        v.push(Entity::Text {
            layer: Layer::Border,
            pos: [cx0 + 1.5, cy1 - 3.5],
            height: 2.0,
            rotation_deg: 0.0,
            anchor: Anchor::Left,
            text: fit(label, 2.0, room),
        });
        if !value.is_empty() {
            v.push(Entity::Text {
                layer: Layer::Border,
                pos: [cx0 + 1.5, cy0 + 2.5],
                height: h,
                rotation_deg: 0.0,
                anchor: Anchor::Left,
                text: fit(value, h, room),
            });
        }
        if label == "PROJECTION" {
            v.extend(projection_symbol([(cx0 + cx1) / 2.0, cy0 + 4.0], opts.projection));
        }
    }
    v
}

/// The parts list in `r`: the header row on the bottom, item 1 above it and on upwards (ISO
/// 7573), with the title block's columns scaled as it is.
fn parts_list_entities(r: &Rect, rows: &[PartsRow]) -> Vec<Entity> {
    let cells: Vec<[String; 4]> = rows.iter().map(|p| [p.item.clone(), p.part.clone(), p.description.clone(), p.quantity.to_string()]).collect();
    table_entities(r, &PARTS_COLUMNS, ["ITEM", "PART", "DESCRIPTION", "QTY"], &cells)
}

/// Columns (x from, x to) in a 180 mm table: a parts list's item, part, description, quantity.
const PARTS_COLUMNS: [(f64, f64); 4] = [(0.0, 15.0), (15.0, 75.0), (75.0, 160.0), (160.0, 180.0)];
/// A hole table's tag, x, y, size.
const HOLE_COLUMNS: [(f64, f64); 4] = [(0.0, 25.0), (25.0, 75.0), (75.0, 125.0), (125.0, 180.0)];

/// A table in `r` of four columns (x in a 180 mm table, scaled to `r`): the header row on the
/// bottom, the rows above it in order.
fn table_entities(r: &Rect, columns: &[(f64, f64); 4], header: [&str; 4], rows: &[[String; 4]]) -> Vec<Entity> {
    let mut v: Vec<Entity> = rect_lines(r, Layer::Border).to_vec();
    let f = r.width() / TITLE_W;
    for &(x0, _) in &columns[1..] {
        v.push(Entity::Line { layer: Layer::Border, a: [r.min[0] + x0 * f, r.min[1]], b: [r.min[0] + x0 * f, r.max[1]] });
    }
    let lines = std::iter::once(header.map(String::from)).chain(rows.iter().cloned());
    for (i, cells) in lines.enumerate() {
        let y0 = r.min[1] + i as f64 * PARTS_ROW;
        if i > 0 {
            v.push(Entity::Line { layer: Layer::Border, a: [r.min[0], y0], b: [r.max[0], y0] });
        }
        let h = if i == 0 { 2.0 } else { 2.5 };
        for ((x0, x1), text) in columns.iter().zip(cells) {
            if text.is_empty() {
                continue;
            }
            let (cx0, cx1) = (r.min[0] + x0 * f, r.min[0] + x1 * f);
            v.push(Entity::Text {
                layer: Layer::Border,
                pos: [cx0 + 1.5, y0 + (PARTS_ROW - h) / 2.0],
                height: h,
                rotation_deg: 0.0,
                anchor: Anchor::Left,
                text: fit(&text, h, cx1 - cx0 - 3.0),
            });
        }
    }
    v
}

/// The detail's centre and radius on its view (model mm): as given, else around the smallest
/// circle the view shows (three times its radius), else the view's middle (a quarter of its larger
/// side).
fn detail_area(p: &ViewProjection, spec: &DetailSpec) -> (V2, f64) {
    let smallest = p.visible_circles.iter().chain(&p.hidden_circles).min_by(|a, b| a.radius.total_cmp(&b.radius));
    let middle = [(p.bounds.min[0] + p.bounds.max[0]) / 2.0, (p.bounds.min[1] + p.bounds.max[1]) / 2.0];
    let center = spec.center.or(smallest.map(|c| c.center)).unwrap_or(middle);
    let radius = spec.radius.or(smallest.map(|c| c.radius * 3.0)).unwrap_or(p.bounds.width().max(p.bounds.height()) / 4.0);
    (center, radius.max(1e-6))
}

/// The detail's scale: the sheet's times `factor`, as a ratio.
fn detail_scale(sheet: Scale, factor: f64) -> String {
    let num = f64::from(sheet.num) * factor;
    if (num - num.round()).abs() < 1e-9 {
        let (mut a, mut b) = (num.round() as u64, u64::from(sheet.den));
        let (mut x, mut y) = (a, b);
        while y != 0 {
            (x, y) = (y, x % y);
        }
        if x > 1 {
            a /= x;
            b /= x;
        }
        format!("{a}:{b}")
    } else {
        format!("{}:{}", format_mm(num), sheet.den)
    }
}

/// The detail drawn at `k` sheet mm per model mm, centred on the origin: the view's lines and
/// whole circles within `r` of `c`, its boundary circle, and its label below.
fn detail_block(p: &ViewProjection, c: V2, r: f64, k: f64, scale: &str) -> Block {
    let mut entities = Vec::new();
    let to = |q: V2| scale2(sub2(q, c), k);
    for (segs, layer) in [(&p.hidden, Layer::Hidden), (&p.visible, Layer::Visible)] {
        for s in segs {
            if let Some((a, b)) = clip_to_circle(s.a, s.b, c, r) {
                entities.push(Entity::Line { layer, a: to(a), b: to(b) });
            }
        }
    }
    for (circles, layer) in [(&p.hidden_circles, Layer::Hidden), (&p.visible_circles, Layer::Visible)] {
        for ci in circles.iter().filter(|ci| len2(sub2(ci.center, c)) + ci.radius <= r * (1.0 + 1e-9)) {
            entities.push(Entity::Circle { layer, center: to(ci.center), radius: ci.radius * k });
        }
    }
    let outer = r * k;
    entities.push(Entity::Circle { layer: Layer::Dim, center: [0.0, 0.0], radius: outer });
    let geometry = Rect::new([-outer, -outer], [outer, outer]);
    let label = Entity::Text {
        layer: Layer::Dim,
        pos: [0.0, -outer - 3.0 - SECTION_TEXT],
        height: SECTION_TEXT,
        rotation_deg: 0.0,
        anchor: Anchor::Center,
        text: format!("DETAIL {DETAIL_LETTER} ({scale})"),
    };
    let mut extent = geometry;
    extent.union(&label.bounds());
    entities.push(label);
    Block { entities, geometry, extent }
}

/// The part of a–b within `r` of `c`, if any.
fn clip_to_circle(a: V2, b: V2, c: V2, r: f64) -> Option<(V2, V2)> {
    let d = sub2(b, a);
    let f = sub2(a, c);
    let (qa, qb, qc) = (dot2(d, d), 2.0 * dot2(f, d), dot2(f, f) - r * r);
    if qa < 1e-18 {
        return None;
    }
    let disc = qb * qb - 4.0 * qa * qc;
    if disc <= 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let (t0, t1) = (((-qb - s) / (2.0 * qa)).max(0.0), ((-qb + s) / (2.0 * qa)).min(1.0));
    (t1 - t0 > 1e-9).then(|| (add2(a, scale2(d, t0)), add2(a, scale2(d, t1))))
}

/// Where a block with extent `e` (relative to its origin) fits in `area` clear of `taken`:
/// tried on a 5 mm grid from the top right.
fn free_place(e: &Rect, taken: &[Rect], area: &Rect) -> Option<V2> {
    let step = 5.0;
    let (w, h) = (e.width(), e.height());
    let nx = ((area.width() - w) / step).floor().max(-1.0) as i64;
    let ny = ((area.height() - h) / step).floor().max(-1.0) as i64;
    for iy in 0..=ny {
        for ix in 0..=nx {
            let min = [area.max[0] - w - ix as f64 * step, area.max[1] - h - iy as f64 * step];
            let at = sub2(min, e.min);
            let r = e.translated(at);
            let clear = Rect::new([r.min[0] - VIEW_GAP, r.min[1] - VIEW_GAP], [r.max[0] + VIEW_GAP, r.max[1] + VIEW_GAP]);
            if area.contains(&r) && !taken.iter().any(|t| t.overlaps(&clear)) {
                return Some(at);
            }
        }
    }
    None
}

/// A hole's tag in the hole table, its centre and radius on its view (model units).
type HoleTag = (String, V2, f64);

/// Each hole's tag beside it (sheet millimetres): on the first diagonal, nearest first, where
/// it crosses none of the view's lines and circles nor another tag (else up and right).
fn hole_tags(tags: &[HoleTag], k: f64, view: &[Entity]) -> Vec<Entity> {
    tags_clear(tags, k, view, HOLE_TAG)
}

/// Each tag beside its circle (sheet millimetres) at `height`: on the first diagonal, nearest
/// first, where it crosses none of the view's lines and circles nor overlaps its text or
/// another tag (else up and right).
fn tags_clear(tags: &[HoleTag], k: f64, view: &[Entity], height: f64) -> Vec<Entity> {
    let lines: Vec<(V2, V2)> = view
        .iter()
        .filter_map(|e| match e {
            Entity::Line { layer: Layer::Visible | Layer::Hidden, a, b } => Some((*a, *b)),
            _ => None,
        })
        .collect();
    let circles: Vec<(V2, f64)> = view
        .iter()
        .filter_map(|e| match e {
            Entity::Circle { center, radius, .. } => Some((*center, *radius)),
            _ => None,
        })
        .collect();
    let blocked = |r: &Rect, taken: &[Rect]| {
        taken.iter().any(|t| t.overlaps(r))
            || lines.iter().any(|l| r.crossed_by(*l))
            || circles.iter().any(|(c, radius)| {
                let near = [c[0].clamp(r.min[0], r.max[0]), c[1].clamp(r.min[1], r.max[1])];
                let far = [
                    if c[0] < (r.min[0] + r.max[0]) / 2.0 { r.max[0] } else { r.min[0] },
                    if c[1] < (r.min[1] + r.max[1]) / 2.0 { r.max[1] } else { r.min[1] },
                ];
                len2(sub2(near, *c)) < *radius && len2(sub2(far, *c)) > *radius
            })
    };
    let mut out: Vec<Entity> = Vec::new();
    let mut taken: Vec<Rect> = view.iter().filter(|e| matches!(e, Entity::Text { .. })).map(Entity::bounds).collect();
    for (tag, c, r) in tags {
        let centre = scale2(*c, k);
        let text = |dir: V2, d: f64| {
            let anchor = if dir[0] > 0.0 { Anchor::Left } else { Anchor::Right };
            // Below the hole the text hangs down from its corner; above it stands on it.
            let pos = add2(centre, [dir[0] * d, dir[1] * d - if dir[1] < 0.0 { height } else { 0.0 }]);
            Entity::Text { layer: Layer::Dim, pos, height, rotation_deg: 0.0, anchor, text: tag.clone() }
        };
        let start = r * k * 0.75 + 0.8;
        let chosen = (0..12)
            .flat_map(|i| [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].map(|dir| text(dir, start + i as f64 * 1.5)))
            .find(|e| !blocked(&e.bounds(), &taken))
            .unwrap_or_else(|| text([1.0, 1.0], start));
        taken.push(chosen.bounds());
        out.push(chosen);
    }
    out
}

/// A view's holes for the hole table: the rows (tag, x, y, size) and each hole's tag, centre
/// and radius on the view (model units). Tagged A1, A2… from the top left, row by row;
/// positions from the view's lower left corner.
fn hole_table_rows(p: &ViewProjection, units: LengthUnit) -> (Vec<[String; 4]>, Vec<HoleTag>) {
    let mut circles = p.visible_circles.clone();
    let tol = p.bounds.width().max(p.bounds.height()) * 1e-6;
    circles.sort_by(
        |a, b| {
            if (a.center[1] - b.center[1]).abs() > tol { b.center[1].total_cmp(&a.center[1]) } else { a.center[0].total_cmp(&b.center[0]) }
        },
    );
    circles.dedup_by(|a, b| len2(sub2(a.center, b.center)) < tol && (a.radius - b.radius).abs() < tol);
    let origin = p.bounds.min;
    let mut rows = Vec::new();
    let mut tags = Vec::new();
    for (i, c) in circles.iter().enumerate() {
        let tag = format!("A{}", i + 1);
        rows.push([
            tag.clone(),
            units.format(c.center[0] - origin[0]),
            units.format(c.center[1] - origin[1]),
            format!("{DIAMETER}{}", units.format(2.0 * c.radius)),
        ]);
        tags.push((tag, c.center, c.radius));
    }
    (rows, tags)
}

/// The projection-method symbol of ISO 5456-2 (a truncated cone: its side view and its end
/// view seen from the small end), centred on `c`.
fn projection_symbol(c: V2, projection: Projection) -> Vec<Entity> {
    let (big, small, len, gap) = (5.0, 2.5, 5.0, 3.0);
    let total = len + gap + big;
    let x0 = c[0] - total / 2.0;
    let (left_h, right_h) = match projection {
        // Viewed from the left, drawn on the right: small end on the left.
        Projection::FirstAngle => (small / 2.0, big / 2.0),
        // Viewed from the right, drawn on the right: small end on the right.
        Projection::ThirdAngle => (big / 2.0, small / 2.0),
    };
    let l = Layer::Border;
    let ends = [[x0, c[1] - left_h], [x0, c[1] + left_h], [x0 + len, c[1] + right_h], [x0 + len, c[1] - right_h]];
    let mut v: Vec<Entity> = (0..4).map(|i| Entity::Line { layer: l, a: ends[i], b: ends[(i + 1) % 4] }).collect();
    let cc = [x0 + len + gap + big / 2.0, c[1]];
    v.push(Entity::Circle { layer: l, center: cc, radius: big / 2.0 });
    v.push(Entity::Circle { layer: l, center: cc, radius: small / 2.0 });
    v
}

/// Today's date (UTC) as YYYY-MM-DD.
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_format_like_dimensions() -> Result<(), String> {
        for (v, s) in [(40.0, "40"), (12.5, "12.5"), (0.333333, "0.33"), (9.999999, "10"), (1.10, "1.1")] {
            if format_mm(v) != s {
                return Err(format!("{v} -> {} (want {s})", format_mm(v)));
            }
        }
        Ok(())
    }

    #[test]
    fn today_is_a_plausible_date() -> Result<(), String> {
        let t = today();
        let ok = t.len() == 10 && t.as_bytes().get(4) == Some(&b'-') && t.as_bytes().get(7) == Some(&b'-') && t.starts_with("20");
        if !ok {
            return Err(format!("today() = {t}"));
        }
        Ok(())
    }
}
