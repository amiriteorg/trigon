//! Acceptance tests: views and hidden lines, holes, scale and layout, dimensions, the three
//! file formats, and hostile input.

use trigon_drawing::{
    DetailSpec, DrawingError, DrawingOptions, EdgeOptions, Entity, LengthUnit, Mesh, Orientation, PartsRow, Projection, Rect, STANDARD_SCALES, Scale,
    Section, Segment2, SheetSize, Step, ViewKind, make_drawing, project_view, section_view,
};

/// A test's way to take a value or fail with why (the workspace lints forbid unwrap()).
trait Got<T> {
    fn got(self) -> Result<T, String>;
}
impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
    fn got(self) -> Result<T, String> {
        self.map_err(|e| e.to_string())
    }
}
impl<T> Got<T> for Option<T> {
    fn got(self) -> Result<T, String> {
        self.ok_or_else(|| "nothing there".to_string())
    }
}

fn check(ok: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if ok { Ok(()) } else { Err(why()) }
}

// ---------------------------------------------------------------- meshes

/// Adds a quad (corners counter-clockwise seen from outside) as two triangles with their own
/// vertices, as CAD tessellators emit faces.
fn quad(m: &mut Mesh, p: [[f64; 3]; 4], face: u32) {
    let base = m.positions.len() as u32;
    m.positions.extend_from_slice(&p);
    m.triangles.push([base, base + 1, base + 2]);
    m.triangles.push([base, base + 2, base + 3]);
    m.tri_face.extend([face, face]);
}

fn cuboid(lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let ([x0, y0, z0], [x1, y1, z1]) = (lo, hi);
    let mut m = Mesh::default();
    quad(&mut m, [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], 0); // bottom
    quad(&mut m, [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], 1); // top
    quad(&mut m, [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], 2); // front (−Y)
    quad(&mut m, [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], 3); // back
    quad(&mut m, [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], 4); // left (−X)
    quad(&mut m, [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], 5); // right
    m
}

fn cube(s: f64) -> Mesh {
    cuboid([0.0; 3], [s; 3])
}

/// A `w` × `d` × `h` block centred on the Z axis (z from 0 to h) with a through-hole of
/// radius `r` along Z, faceted with `n` segments. Faces: top 0, bottom 1, sides 2–5,
/// hole 6. The ring of angles also holds the four corner directions so the top and bottom
/// faces triangulate as quads between the hole and the outline.
/// A half section: only the right half is cut. Its cut face spans the hole's wall (x = 4; the
/// hole fills the middle) to the right side; the left half is drawn whole, its outline visible;
/// the cutting plane on the top view runs from the middle across the right half, with one
/// arrow and letter.
#[test]
fn a_half_section_cuts_the_right_half() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    let half = Section { view: ViewKind::Front, offset: 0.0, half: true, steps: Vec::new() };
    let v = section_view(&part, &half, &EdgeOptions::default()).got()?;
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let mut cut = Rect::empty();
    for s in &v.cut {
        cut.include(s.a);
        cut.include(s.b);
    }
    check(close(cut.min[0], 4.0) && close(cut.max[0], 20.0) && close(cut.height(), 10.0), || format!("half cut face {cut:?}"))?;
    let vertical = |x: f64| v.visible.iter().any(|s| close(s.a[0], x) && close(s.b[0], x) && close((s.a[1] - s.b[1]).abs(), 10.0));
    check(vertical(4.0), || format!("the far wall is not drawn: {:?}", v.visible))?;
    check(vertical(-20.0) && vertical(20.0), || "the outline's sides are missing".into())?;
    // The left half's top edge is a visible line from -20 to 0 at least.
    let top_left = v
        .visible
        .iter()
        .any(|s| close(s.a[1], s.b[1]) && s.a[0].min(s.b[0]) < -19.9 && s.a[0].max(s.b[0]) > -0.1 && close(s.a[1].max(v.bounds.max[1]), s.a[1]));
    check(top_left, || format!("the uncut half's top edge: {:?}", v.visible))?;
    let opts = DrawingOptions { section: Some(half), ..DrawingOptions::default() };
    let d = make_drawing(&part, &opts).got()?;
    check_layout(&d)?;
    let texts = d.texts();
    check(texts.contains(&"SECTION A-A"), || format!("no label: {texts:?}"))?;
    check(texts.iter().filter(|t| **t == "A").count() == 1, || format!("a half section's cutting plane has one letter: {texts:?}"))
}

fn block_with_hole(w: f64, d: f64, h: f64, r: f64, n: usize) -> Mesh {
    let (hx, hy) = (w / 2.0, d / 2.0);
    let tau = std::f64::consts::TAU;
    let mut angles: Vec<f64> = (0..n).map(|k| k as f64 * tau / n as f64).collect();
    for (x, y) in [(hx, hy), (-hx, hy), (-hx, -hy), (hx, -hy)] {
        angles.push(f64::atan2(y, x).rem_euclid(tau));
    }
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let mut m = Mesh::default();
    // Per ring index: inner bottom, inner top, outer bottom, outer top.
    let mut ring = Vec::new();
    for &a in &angles {
        let (s, c) = a.sin_cos();
        let t = (hx / c.abs()).min(hy / s.abs());
        let base = m.positions.len() as u32;
        m.positions.extend([[r * c, r * s, 0.0], [r * c, r * s, h], [t * c, t * s, 0.0], [t * c, t * s, h]]);
        ring.push(base);
    }
    let count = ring.len();
    for i in 0..count {
        let (a, b) = (ring[i], ring[(i + 1) % count]);
        let (ib_a, it_a, ob_a, ot_a) = (a, a + 1, a + 2, a + 3);
        let (ib_b, it_b, ob_b, ot_b) = (b, b + 1, b + 2, b + 3);
        // Top (+Z) and bottom (−Z).
        m.triangles.extend([[it_a, ot_a, ot_b], [it_a, ot_b, it_b]]);
        m.tri_face.extend([0, 0]);
        m.triangles.extend([[ib_a, ob_b, ob_a], [ib_a, ib_b, ob_b]]);
        m.tri_face.extend([1, 1]);
        // Outer wall, on the side its midpoint is on.
        let (pa, pb) = (m.positions[ob_a as usize], m.positions[ob_b as usize]);
        let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
        let side = if (mid[0] - hx).abs() < 1e-9 {
            2
        } else if (mid[0] + hx).abs() < 1e-9 {
            3
        } else if (mid[1] - hy).abs() < 1e-9 {
            4
        } else {
            5
        };
        m.triangles.extend([[ob_a, ob_b, ot_b], [ob_a, ot_b, ot_a]]);
        m.tri_face.extend([side, side]);
        // Hole wall: its outward normal points at the axis.
        m.triangles.extend([[ib_b, ib_a, it_a], [ib_b, it_a, it_b]]);
        m.tri_face.extend([6, 6]);
    }
    m
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn seg_is(s: &Segment2, p: [f64; 2], q: [f64; 2]) -> bool {
    let same = |u: [f64; 2], v: [f64; 2]| near(u[0], v[0]) && near(u[1], v[1]);
    (same(s.a, p) && same(s.b, q)) || (same(s.a, q) && same(s.b, p))
}

// ---------------------------------------------------------------- 1. cube

#[test]
fn cube_front_view_is_four_visible_lines_forming_its_square() -> Result<(), String> {
    let v = project_view(&[cube(10.0)], ViewKind::Front, &EdgeOptions::default()).got()?;
    check(v.visible.len() == 4 && v.hidden.is_empty(), || format!("{} visible, {} hidden: {v:?}", v.visible.len(), v.hidden.len()))?;
    // Front view: screen x = X, screen y = Z.
    let sides = [([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0, 10.0]), ([10.0, 10.0], [0.0, 10.0]), ([0.0, 10.0], [0.0, 0.0])];
    for (p, q) in sides {
        check(v.visible.iter().any(|s| seg_is(s, p, q)), || format!("no side {p:?}-{q:?} in {:?}", v.visible))?;
    }
    check(v.visible_circles.is_empty() && v.hidden_circles.is_empty(), || "a cube has no circles".into())
}

#[test]
fn cube_isometric_view_has_nine_visible_and_three_hidden_edges() -> Result<(), String> {
    let v = project_view(&[cube(10.0)], ViewKind::Isometric, &EdgeOptions::default()).got()?;
    check(v.visible.len() == 9 && v.hidden.len() == 3, || format!("{} visible, {} hidden", v.visible.len(), v.hidden.len()))?;
    // The hidden edges are the three that meet at the far corner (0, 10, 0): each is a full
    // edge, as long as the projected 10 mm edge (10·√(2/3)).
    let edge = 10.0 * (2.0f64 / 3.0).sqrt();
    check(v.hidden.iter().all(|s| (s.length() - edge).abs() < 1e-6), || format!("hidden lengths {:?}", v.hidden))
}

#[test]
fn every_principal_view_of_a_cube_is_a_square() -> Result<(), String> {
    for view in [ViewKind::Front, ViewKind::Back, ViewKind::Top, ViewKind::Bottom, ViewKind::Left, ViewKind::Right] {
        let v = project_view(&[cube(10.0)], view, &EdgeOptions::default()).got()?;
        check(v.visible.len() == 4 && v.hidden.is_empty(), || format!("{view:?}: {} visible, {} hidden", v.visible.len(), v.hidden.len()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 2. block with a hole

#[test]
fn hole_is_a_circle_along_its_axis_and_two_hidden_lines_from_the_side() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    let o = EdgeOptions::default();

    let top = project_view(&part, ViewKind::Top, &o).got()?;
    check(top.visible_circles.len() == 1, || format!("top view circles: {:?}", top.visible_circles))?;
    let c = top.visible_circles[0];
    check(near(c.radius, 4.0) && c.center[0].abs() < 1e-6 && c.center[1].abs() < 1e-6, || format!("circle {c:?}"))?;
    // Only the outline (4 lines, the collinear pieces of each side merged), nothing hidden:
    // no tessellation edges of the top face or the hole wall.
    check(top.visible.len() == 4, || format!("top view visible lines: {:?}", top.visible))?;
    check(top.hidden.is_empty() && top.hidden_circles.is_empty(), || format!("top view hidden: {:?}", top.hidden))?;

    for (view, half_width) in [(ViewKind::Front, 20.0), (ViewKind::Right, 12.5)] {
        let v = project_view(&part, view, &o).got()?;
        check(v.visible.len() == 4, || format!("{view:?} visible: {:?}", v.visible))?;
        check(v.hidden.len() == 2, || format!("{view:?} hidden: {:?}", v.hidden))?;
        for x in [-4.0, 4.0] {
            check(v.hidden.iter().any(|s| seg_is(s, [x, 0.0], [x, 10.0])), || format!("{view:?}: no hidden line at {x}: {:?}", v.hidden))?;
        }
        check(near(v.bounds.width(), 2.0 * half_width) && near(v.bounds.height(), 10.0), || format!("{view:?} bounds {:?}", v.bounds))?;
        check(v.visible_circles.is_empty(), || format!("{view:?} shows a circle"))?;
    }
    Ok(())
}

/// Cut through the hole's axis and seen from the front, the block is two hatched pieces
/// either side of the hole, the hole's far wall shows as two visible lines, and nothing is
/// hidden.
#[test]
fn a_section_through_the_hole_shows_its_far_wall() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    let v = section_view(&part, &Section { view: ViewKind::Front, offset: 0.0, half: false, steps: Vec::new() }, &EdgeOptions::default()).got()?;
    check(v.hidden.is_empty() && v.hidden_circles.is_empty(), || format!("a section shows hidden lines: {:?}", v.hidden))?;
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let vertical = |x: f64| v.visible.iter().any(|s| close(s.a[0], x) && close(s.b[0], x) && close((s.a[1] - s.b[1]).abs(), 10.0));
    check(vertical(-4.0) && vertical(4.0), || format!("the far wall is not drawn: {:?}", v.visible))?;
    // The cut face: the block's section, 40 by 10, less the hole.
    let mut cut = Rect::empty();
    for s in &v.cut {
        cut.include(s.a);
        cut.include(s.b);
    }
    check(close(cut.width(), 40.0) && close(cut.height(), 10.0), || format!("cut face {cut:?}"))?;
    let crosses_hole = v.cut.iter().any(|s| s.a[0].abs() < 3.9 && s.b[0].abs() < 3.9);
    check(!crosses_hole, || "the cut face spans the hole".into())?;
    // Seen from the side, the same part's front half is cut away: depth 12.5, not 25.
    let side = section_view(&part, &Section { view: ViewKind::Right, offset: 0.0, half: false, steps: Vec::new() }, &EdgeOptions::default()).got()?;
    check(close(side.bounds.width(), 25.0) && !side.cut.is_empty(), || format!("right section bounds {:?}", side.bounds))?;
    // A plane off the part, or a section of the isometric view, is refused.
    let off = section_view(&part, &Section { view: ViewKind::Front, offset: 50.0, half: false, steps: Vec::new() }, &EdgeOptions::default());
    check(matches!(off, Err(DrawingError::InvalidOption(_))), || format!("a plane off the part: {off:?}"))?;
    let iso = section_view(&part, &Section { view: ViewKind::Isometric, offset: 0.0, half: false, steps: Vec::new() }, &EdgeOptions::default());
    check(matches!(iso, Err(DrawingError::InvalidOption(_))), || format!("an isometric section: {iso:?}"))
}

/// `m` moved by `d`.
fn moved(mut m: Mesh, d: [f64; 3]) -> Mesh {
    for p in &mut m.positions {
        for k in 0..3 {
            p[k] += d[k];
        }
    }
    m
}

/// An offset (stepped) section (ISO 128-44): two blocks side by side, staggered in depth, each
/// with a hole, so no one plane passes through both holes. The plane runs through hole A
/// (y = -8) on the left and steps to hole B (y = +8) on the right: both holes show cut, their
/// far walls visible, the cut face never across either. Inside one part, a step draws no
/// line. A plane that does not step through B leaves B uncut. On the sheet, the cutting
/// plane on the top view jogs between its two depths.
#[test]
fn an_offset_section_steps_through_both_holes() -> Result<(), String> {
    let part =
        [moved(block_with_hole(30.0, 30.0, 10.0, 4.0, 32), [-15.0, -8.0, 0.0]), moved(block_with_hole(30.0, 30.0, 10.0, 4.0, 32), [15.0, 8.0, 0.0])];
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    // The front view looks along +Y; toward the viewer is -Y, so y = -8 is 8 toward the viewer.
    let stepped = Section { view: ViewKind::Front, offset: 8.0, half: false, steps: vec![Step { at: 0.0, offset: -8.0 }] };
    let v = section_view(&part, &stepped, &EdgeOptions::default()).got()?;
    let vertical = |x: f64| v.visible.iter().any(|s| close(s.a[0], x) && close(s.b[0], x) && close((s.a[1] - s.b[1]).abs(), 10.0));
    check([-19.0, -11.0, 11.0, 19.0].into_iter().all(vertical), || format!("both holes' far walls: {:?}", v.visible))?;
    for hole in [-15.0, 15.0] {
        let across = v.cut.iter().any(|s| (s.a[0] - hole).abs() < 3.9 && (s.b[0] - hole).abs() < 3.9);
        check(!across, || format!("the cut face spans the hole at x = {hole}"))?;
    }
    let mut cut = Rect::empty();
    for s in &v.cut {
        cut.include(s.a);
        cut.include(s.b);
    }
    check(close(cut.width(), 60.0) && close(cut.height(), 10.0), || format!("stepped cut face {cut:?}"))?;
    // Inside one part, where the plane steps from one depth to another, both sides are cut:
    // the step, seen edge-on, draws no line (one block, stepped at x = 10, clear of its hole).
    let block = [block_with_hole(60.0, 30.0, 10.0, 4.0, 32)];
    let one = Section { view: ViewKind::Front, offset: 0.0, half: false, steps: vec![Step { at: 10.0, offset: 5.0 }] };
    let b = section_view(&block, &one, &EdgeOptions::default()).got()?;
    let at_step = b.cut.iter().filter(|s| (s.a[0] - 10.0).abs() < 0.01 && (s.b[0] - 10.0).abs() < 0.01).count();
    check(at_step == 0, || format!("{at_step} lines where the plane steps inside the block"))?;
    // One plane, through hole A only: block B stays uncut.
    let flat = section_view(&part, &Section { steps: Vec::new(), ..stepped.clone() }, &EdgeOptions::default()).got()?;
    check(flat.cut.iter().all(|s| s.a[0] < 0.01 && s.b[0] < 0.01), || "a flat plane at y = -8 cuts block B".into())?;
    // On the sheet: labelled, laid out clean, and the cutting plane on the top view jogs at
    // x = 0 from y = -8 to y = +8 (a line along y there, in sheet millimetres).
    let opts = DrawingOptions { section: Some(stepped), ..DrawingOptions::default() };
    let d = make_drawing(&part, &opts).got()?;
    check_layout(&d)?;
    check(d.texts().contains(&"SECTION A-A"), || "no label".into())?;
    let top = d.views.iter().find(|v| v.view == ViewKind::Top).got()?;
    let k = d.scale.factor();
    let jog = d.entities.iter().any(|e| match e {
        Entity::Line { a, b, .. } => close(a[0], b[0]) && close((a[0] - top.origin[0]) / k, 0.0) && ((a[1] - b[1]).abs() / k - 16.0).abs() < 1e-3,
        _ => false,
    });
    check(jog, || "no jog in the cutting plane on the top view".into())
}

/// On the sheet, the cut view is hatched (none across the hole), labelled SECTION A-A, and the
/// cutting plane is drawn on the top view with its two letters.
#[test]
fn a_drawing_with_a_section_hatches_and_labels_it() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    let opts =
        DrawingOptions { section: Some(Section { view: ViewKind::Front, offset: 0.0, half: false, steps: Vec::new() }), ..DrawingOptions::default() };
    let d = make_drawing(&part, &opts).got()?;
    check_layout(&d)?;
    let front = d.views.iter().find(|v| v.view == ViewKind::Front).got()?;
    let k = d.scale.factor();
    let hatch: Vec<([f64; 2], [f64; 2])> = d
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Line { layer: trigon_drawing::Layer::Dim, a, b } => Some((*a, *b)),
            _ => None,
        })
        .filter(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (dx.abs() - dy.abs()).abs() < 1e-6
                && dx.abs() > 1e-6
                && front.geometry.contains(&Rect::new([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]))
        })
        .collect();
    check(hatch.len() >= 6, || format!("{} hatch lines", hatch.len()))?;
    // Model x of a sheet point in the front view (its origin is the model's).
    let in_hole = hatch.iter().any(|(a, b)| (((a[0] + b[0]) / 2.0 - front.origin[0]) / k).abs() < 3.9);
    check(!in_hole, || "hatching across the hole".into())?;
    let texts = d.texts();
    check(texts.contains(&"SECTION A-A"), || format!("no label: {texts:?}"))?;
    check(texts.iter().filter(|t| **t == "A").count() == 2, || format!("cutting plane letters: {texts:?}"))?;
    // Cut either way, no line runs through any text and no other text overlaps a letter (the
    // views' dimensions are where the cutting plane's ends would be).
    for view in [ViewKind::Front, ViewKind::Right] {
        let opts = DrawingOptions { section: Some(Section { view, offset: 0.0, half: false, steps: Vec::new() }), ..DrawingOptions::default() };
        let d = make_drawing(&part, &opts).got()?;
        check_layout(&d)?;
        for e in &d.entities {
            let Entity::Text { text, .. } = e else { continue };
            let r = e.bounds();
            // A dimension's own line runs along the foot of its text: only a line through the
            // text, not one touching its box, counts.
            let inner = Rect::new([r.min[0] + 0.25, r.min[1] + 0.25], [r.max[0] - 0.25, r.max[1] - 0.25]);
            let crossed = d.entities.iter().find(|l| matches!(l, Entity::Line { a, b, .. } if crosses(*a, *b, &inner)));
            check(crossed.is_none(), || format!("{view:?}: {crossed:?} runs through {text:?} at {r:?}"))?;
            if text != "A" {
                continue;
            }
            let overlapped = d.entities.iter().any(|t| matches!(t, Entity::Text { text: o, .. } if o != "A" && t.bounds().overlaps(&r)));
            check(!overlapped, || format!("{view:?}: text overlaps the letter at {r:?}"))?;
        }
    }
    let plain = make_drawing(&part, &DrawingOptions::default()).got()?;
    check(!plain.texts().contains(&"SECTION A-A"), || "a section nobody asked for".into())
}

#[test]
fn hole_isometric_view_draws_no_wall_facets() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    let v = project_view(&part, ViewKind::Isometric, &EdgeOptions::default()).got()?;
    // Seen from (1, −1, 1), model Z projects to screen-vertical and a vertical model line
    // through (x, y) lands at screen x = (x + y)/√2: the block's corners at ±5.30 and ±22.98,
    // the hole's silhouettes at ±4 and its wall facet edges strictly between.
    let z_len = 10.0 * (2.0f64 / 3.0).sqrt();
    let vertical: Vec<(&Segment2, bool)> =
        v.visible.iter().map(|s| (s, true)).chain(v.hidden.iter().map(|s| (s, false))).filter(|(s, _)| (s.a[0] - s.b[0]).abs() < 1e-6).collect();
    let outline: Vec<_> = vertical.iter().filter(|(s, _)| s.a[0].abs() > 5.0).collect();
    check(outline.len() == 4 && outline.iter().all(|(s, _)| near(s.length(), z_len)), || format!("outline verticals: {outline:?}"))?;
    check(outline.iter().filter(|(_, vis)| !vis).count() == 1, || "want exactly one hidden corner edge".into())?;
    let facets: Vec<_> = vertical.iter().filter(|(s, _)| s.a[0].abs() < 4.0 - 1e-6).collect();
    check(facets.is_empty(), || format!("hole wall facet edges drawn: {facets:?}"))?;
    let silhouette_len: f64 = vertical.iter().filter(|(s, _)| near(s.a[0].abs(), 4.0)).map(|(s, _)| s.length()).sum();
    check(silhouette_len > 0.0 && silhouette_len <= 2.0 * z_len + 1e-6, || format!("silhouettes total {silhouette_len}"))
}

// ---------------------------------------------------------------- 3. scale and layout

fn check_layout(d: &trigon_drawing::Drawing) -> Result<(), String> {
    check(STANDARD_SCALES.contains(&d.scale), || format!("scale {} is not standard", d.scale))?;
    let sheet = Rect::new([0.0, 0.0], [d.width, d.height]);
    check(sheet.contains(&d.frame) && d.frame.contains(&d.title_block), || "frame or title block off the sheet".into())?;
    for (i, v) in d.views.iter().enumerate() {
        check(d.frame.contains(&v.extent), || format!("{:?} extent {:?} leaves the frame {:?}", v.view, v.extent, d.frame))?;
        check(!v.extent.overlaps(&d.title_block), || format!("{:?} overlaps the title block", v.view))?;
        check(d.parts_list.is_empty() || !v.extent.overlaps(&d.parts_list), || format!("{:?} overlaps the parts list", v.view))?;
        check(d.hole_table.is_empty() || !v.extent.overlaps(&d.hole_table), || format!("{:?} overlaps the hole table", v.view))?;
        check(d.detail.is_empty() || !v.extent.overlaps(&d.detail), || format!("{:?} overlaps the detail view", v.view))?;
        check(v.extent.contains(&v.geometry), || format!("{:?} geometry outside its extent", v.view))?;
        for w in d.views.iter().skip(i + 1) {
            check(!v.extent.overlaps(&w.extent), || format!("{:?} overlaps {:?}", v.view, w.view))?;
        }
    }
    // Every entity is on the sheet, inside the frame (the frame's own lines are on it).
    for e in &d.entities {
        let b = e.bounds();
        check(d.frame.contains(&Rect::new([b.min[0] + 1e-9, b.min[1] + 1e-9], [b.max[0] - 1e-9, b.max[1] - 1e-9])) || b.is_empty(), || {
            format!("entity outside the frame: {e:?}")
        })?;
    }
    Ok(())
}

fn next_larger(s: Scale) -> Option<Scale> {
    let i = STANDARD_SCALES.iter().position(|x| *x == s)?;
    i.checked_sub(1).and_then(|j| STANDARD_SCALES.get(j).copied())
}

#[test]
fn scale_is_the_largest_standard_ratio_that_fits() -> Result<(), String> {
    let cases = [
        (block_with_hole(40.0, 25.0, 10.0, 4.0, 32), SheetSize::A4, Orientation::Landscape, Projection::FirstAngle),
        (block_with_hole(40.0, 25.0, 10.0, 4.0, 32), SheetSize::A3, Orientation::Landscape, Projection::ThirdAngle),
        (cuboid([0.0; 3], [900.0, 300.0, 450.0]), SheetSize::A4, Orientation::Portrait, Projection::FirstAngle),
        (cuboid([0.0; 3], [2.0, 1.0, 1.5]), SheetSize::AnsiB, Orientation::Landscape, Projection::ThirdAngle),
        (cube(5000.0), SheetSize::A0, Orientation::Landscape, Projection::FirstAngle),
    ];
    for (part, sheet, orientation, projection) in cases {
        let opts = DrawingOptions { sheet, orientation, projection, date: Some("2026-12-12".into()), ..DrawingOptions::default() };
        let d = make_drawing(std::slice::from_ref(&part), &opts).got()?;
        check_layout(&d).map_err(|e| format!("{} {:?}: {e}", sheet.name(), orientation))?;
        // The next larger standard scale must not fit.
        if let Some(bigger) = next_larger(d.scale) {
            let r = make_drawing(&[part], &DrawingOptions { scale: Some(bigger), ..opts.clone() });
            check(matches!(r, Err(DrawingError::DoesNotFit { .. })), || format!("{} also fits at {bigger}, chose {}", sheet.name(), d.scale))?;
        }
    }
    Ok(())
}

/// The isometric view takes whichever free cell lets the drawing be largest: a 100×70×58 part
/// fits A3 at 1:1 with it beside the top view, but not with it in a row of its own above.
#[test]
fn the_isometric_view_goes_where_the_scale_is_largest() -> Result<(), String> {
    let part = cuboid([0.0; 3], [100.0, 70.0, 58.0]);
    for projection in [Projection::FirstAngle, Projection::ThirdAngle] {
        let opts = DrawingOptions { sheet: SheetSize::A3, projection, date: Some("2026-12-12".into()), ..DrawingOptions::default() };
        let d = make_drawing(std::slice::from_ref(&part), &opts).got()?;
        check_layout(&d)?;
        check(d.scale == Scale { num: 1, den: 1 }, || format!("{projection:?}: drawn at {}", d.scale))?;
    }
    Ok(())
}

#[test]
fn views_are_aligned_in_projection_order() -> Result<(), String> {
    let part = [block_with_hole(40.0, 25.0, 10.0, 4.0, 32)];
    for projection in [Projection::FirstAngle, Projection::ThirdAngle] {
        let d = make_drawing(&part, &DrawingOptions { projection, ..DrawingOptions::default() }).got()?;
        let find = |k: ViewKind| d.views.iter().find(|v| v.view == k).got();
        let (front, top, right) = (find(ViewKind::Front)?, find(ViewKind::Top)?, find(ViewKind::Right)?);
        // Front and top share X; front and right share Z.
        check(near(front.origin[0], top.origin[0]) && near(front.origin[1], right.origin[1]), || "views not aligned".into())?;
        let top_above = top.geometry.min[1] > front.geometry.max[1];
        let right_right = right.geometry.min[0] > front.geometry.max[0];
        let want = projection == Projection::ThirdAngle;
        check(top_above == want && right_right == want, || format!("{projection:?}: top above {top_above}, right on the right {right_right}"))?;
    }
    Ok(())
}

// ---------------------------------------------------------------- 4. dimensions

/// A drawing in inches writes its lengths in inches (the meshes stay in mm), says so in the
/// title block, and lists its holes in inches.
#[test]
fn a_drawing_in_inches_writes_inches() -> Result<(), String> {
    let opts = DrawingOptions { units: LengthUnit::In, hole_table: Some(ViewKind::Top), ..DrawingOptions::default() };
    let d = make_drawing(&[block_with_hole(50.8, 25.4, 12.7, 3.175, 32)], &opts).got()?;
    let texts = d.texts();
    for want in ["2", "1", "0.5", "in", "TAG"] {
        check(texts.contains(&want), || format!("no {want:?} in {texts:?}"))?;
    }
    check(texts.iter().any(|t| t.ends_with("0.25")), || format!("no hole of 0.25 in in {texts:?}"))?;
    check(!texts.contains(&"50.8") && !texts.contains(&"mm"), || format!("millimetres still written: {texts:?}"))?;
    // A metric drawing is as it was.
    let texts = make_drawing(&[block_with_hole(50.8, 25.4, 12.7, 3.175, 32)], &DrawingOptions::default()).got()?.texts().join("|");
    check(texts.contains("50.8") && texts.contains("|mm|"), || format!("mm drawing changed: {texts}"))?;
    Ok(())
}

#[test]
fn overall_dimensions_read_the_true_sizes() -> Result<(), String> {
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &DrawingOptions::default()).got()?;
    let dims: Vec<&str> = d
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Text { layer: trigon_drawing::Layer::Dim, text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for want in ["40", "25", "10", "⌀8"] {
        check(dims.contains(&want), || format!("no dimension {want:?} in {dims:?}"))?;
    }
    check(dims.len() == 4, || format!("expected exactly 4 dimension texts, got {dims:?}"))?;
    // A plain box with a non-integer size.
    let d = make_drawing(&[cuboid([0.0; 3], [12.5, 7.25, 3.0])], &DrawingOptions::default()).got()?;
    let texts = d.texts();
    for want in ["12.5", "7.25", "3"] {
        check(texts.contains(&want), || format!("no {want:?} in {texts:?}"))?;
    }
    Ok(())
}

#[test]
fn title_block_holds_the_fields() -> Result<(), String> {
    let opts = DrawingOptions {
        title: "Bracket & <base>".into(),
        part_name: "TRG-001".into(),
        drawn_by: "A. Drafter".into(),
        date: Some("2026-12-12".into()),
        sheet: SheetSize::A3,
        ..DrawingOptions::default()
    };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    let texts = d.texts();
    let scale = d.scale.to_string();
    for want in ["Bracket & <base>", "TRG-001", "A. Drafter", "2026-12-12", scale.as_str(), "mm", "A3", "FIRST ANGLE"] {
        check(texts.contains(&want), || format!("title block lacks {want:?}: {texts:?}"))?;
    }
    // The projection symbol (two circles) sits inside the title block.
    let symbol_circles = d
        .entities
        .iter()
        .filter(|e| matches!(e, Entity::Circle { layer: trigon_drawing::Layer::Border, .. }) && d.title_block.contains(&e.bounds()))
        .count();
    check(symbol_circles == 2, || format!("{symbol_circles} symbol circles"))
}

#[test]
fn parts_list_sits_on_the_title_block_with_its_rows() -> Result<(), String> {
    let parts = vec![
        PartsRow { item: "1".into(), part: "Base".into(), description: "Plate".into(), quantity: 1, ..PartsRow::default() },
        PartsRow { item: "2".into(), part: "Pin".into(), description: String::new(), quantity: 4, ..PartsRow::default() },
    ];
    let opts = DrawingOptions { parts_list: parts, ..DrawingOptions::default() };
    let d = make_drawing(&[cube(40.0), cuboid([60.0, 0.0, 0.0], [70.0, 10.0, 30.0])], &opts).got()?;
    check_layout(&d)?;
    // On the title block, as wide, two rows and a header tall.
    let (p, t) = (&d.parts_list, &d.title_block);
    check(near(p.min[1], t.max[1]) && near(p.min[0], t.min[0]) && near(p.max[0], t.max[0]), || format!("parts list {p:?} not on {t:?}"))?;
    check(near(p.height(), 3.0 * 7.0), || format!("parts list {} mm tall", p.height()))?;
    let texts = d.texts();
    for want in ["ITEM", "PART", "DESCRIPTION", "QTY", "1", "Base", "Plate", "2", "Pin", "4"] {
        check(texts.contains(&want), || format!("parts list lacks {want:?}: {texts:?}"))?;
    }
    // Item 1 is nearest the header, the header nearest the title block (ISO 7573).
    let y = |text: &str| {
        d.entities.iter().find_map(|e| match e {
            Entity::Text { text: t, pos, .. } if t == text && d.parts_list.contains(&e.bounds()) => Some(pos[1]),
            _ => None,
        })
    };
    let (header, base, pin) = (y("ITEM").got()?, y("Base").got()?, y("Pin").got()?);
    check(header < base && base < pin, || format!("rows out of order: header {header}, Base {base}, Pin {pin}"))?;
    // Without parts there is no list, and the views keep the room.
    let plain = make_drawing(&[cube(40.0)], &DrawingOptions::default()).got()?;
    check(plain.parts_list.is_empty() && !plain.texts().contains(&"QTY"), || "a parts list nobody asked for".into())
}

/// Each listed part gets a balloon on the isometric view: its item number in a circle off the
/// part, a leader to a point on it; balloons clear of each other and of the part.
#[test]
fn balloons_point_at_their_parts() -> Result<(), String> {
    let bodies = [cube(40.0), cuboid([60.0, 0.0, 0.0], [70.0, 10.0, 30.0]), cuboid([0.0, 60.0, 0.0], [10.0, 70.0, 10.0])];
    let row = |item: &str, part: &str, body: usize| PartsRow {
        item: item.into(),
        part: part.into(),
        bodies: vec![body],
        quantity: 1,
        ..PartsRow::default()
    };
    let opts = DrawingOptions { parts_list: vec![row("1", "Base", 0), row("2", "Post", 1), row("3", "Foot", 2)], ..DrawingOptions::default() };
    let d = make_drawing(&bodies, &opts).got()?;
    check_layout(&d)?;
    let iso = d.views.iter().find(|v| v.view == ViewKind::Isometric).got()?;
    let balloons: Vec<([f64; 2], f64)> = d
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Circle { layer: trigon_drawing::Layer::Dim, center, radius } if *radius > 3.0 => Some((*center, *radius)),
            _ => None,
        })
        .collect();
    check(balloons.len() == 3, || format!("{} balloons", balloons.len()))?;
    for (i, (c, r)) in balloons.iter().enumerate() {
        // Off the part, and clear of each other.
        let around = Rect::new([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]);
        check(!around.overlaps(&iso.geometry), || format!("balloon at {c:?} is on the part"))?;
        for (o, _) in balloons.iter().skip(i + 1) {
            check(((c[0] - o[0]).powi(2) + (c[1] - o[1]).powi(2)).sqrt() > 2.0 * r, || "balloons overlap".into())?;
        }
        // Its number is in it.
        let number = d.entities.iter().find_map(|e| match e {
            Entity::Text { text, .. } if around.contains(&e.bounds()) => Some(text.clone()),
            _ => None,
        });
        check(number.is_some(), || format!("balloon at {c:?} has no number"))?;
        // A leader from its rim to a dot on the part.
        let leader = d.entities.iter().find_map(|e| match e {
            Entity::Line { layer: trigon_drawing::Layer::Dim, a, b } if ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt() - r < 1e-6 => Some(*b),
            _ => None,
        });
        let tip = leader.got().map_err(|_| format!("balloon at {c:?} has no leader"))?;
        check(iso.geometry.contains(&Rect::new(tip, tip)), || format!("leader of the balloon at {c:?} ends off the part, at {tip:?}"))?;
    }
    let mut numbers: Vec<String> = balloons
        .iter()
        .filter_map(|(c, r)| {
            let around = Rect::new([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]);
            d.entities.iter().find_map(|e| match e {
                Entity::Text { text, .. } if around.contains(&e.bounds()) => Some(text.clone()),
                _ => None,
            })
        })
        .collect();
    numbers.sort();
    check(numbers == ["1", "2", "3"], || format!("balloon numbers {numbers:?}"))?;
    // A list that names no bodies has no balloons.
    let plain = DrawingOptions {
        parts_list: vec![PartsRow { item: "1".into(), part: "Base".into(), quantity: 1, ..PartsRow::default() }],
        ..DrawingOptions::default()
    };
    let d = make_drawing(&bodies, &plain).got()?;
    let any = d.entities.iter().any(|e| matches!(e, Entity::Circle { layer: trigon_drawing::Layer::Dim, radius, .. } if *radius > 3.0));
    check(!any, || "balloons with no bodies to point at".into())
}

/// A hole table for the top view: each hole tagged on the view (A1…) and listed with its
/// position from the view's lower left corner and its size; the view's own diameter labels
/// give way to the tags.
#[test]
fn a_hole_table_lists_the_holes() -> Result<(), String> {
    let opts = DrawingOptions { hole_table: Some(ViewKind::Top), ..DrawingOptions::default() };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    check_layout(&d)?;
    let t = &d.hole_table;
    check(!t.is_empty() && near(t.min[1], d.title_block.max[1]) && near(t.max[0], d.title_block.max[0]), || format!("hole table {t:?}"))?;
    let in_table = |text: &str| d.entities.iter().any(|e| matches!(e, Entity::Text { text: x, .. } if x == text) && t.contains(&e.bounds()));
    for want in ["TAG", "X", "Y", "SIZE", "A1", "20", "12.5", "\u{2300}8"] {
        check(in_table(want), || format!("the table lacks {want:?}: {:?}", d.texts()))?;
    }
    let tags = d.texts().iter().filter(|x| **x == "A1").count();
    check(tags == 2, || format!("A1 in the table and on the view: {tags}"))?;
    let sizes = d.texts().iter().filter(|x| **x == "\u{2300}8").count();
    check(sizes == 1, || format!("the size only in the table: {sizes}"))?;
    // A bore through a boss standing on the plate: the tag is clear of the boss's outline.
    let plate = block_with_hole(40.0, 25.0, 10.0, 1.5, 32);
    let mut boss = block_with_hole(6.0, 6.0, 6.0, 1.5, 32);
    for p in &mut boss.positions {
        p[2] += 10.0;
    }
    let d = make_drawing(&[plate, boss], &opts).got()?;
    let tag = d
        .entities
        .iter()
        .find(|e| matches!(e, Entity::Text { text, .. } if text == "A1") && !d.hole_table.contains(&e.bounds()))
        .map(Entity::bounds)
        .got()?;
    let crossing = d.entities.iter().find(|e| match e {
        Entity::Line { layer: trigon_drawing::Layer::Visible | trigon_drawing::Layer::Hidden, a, b } => crosses(*a, *b, &tag),
        Entity::Circle { center, radius, .. } => {
            let near = [center[0].clamp(tag.min[0], tag.max[0]), center[1].clamp(tag.min[1], tag.max[1])];
            let far = [
                if center[0] < (tag.min[0] + tag.max[0]) / 2.0 { tag.max[0] } else { tag.min[0] },
                if center[1] < (tag.min[1] + tag.max[1]) / 2.0 { tag.max[1] } else { tag.min[1] },
            ];
            (near[0] - center[0]).hypot(near[1] - center[1]) < *radius && (far[0] - center[0]).hypot(far[1] - center[1]) > *radius
        }
        _ => false,
    });
    check(crossing.is_none(), || format!("the tag at {tag:?} sits on {crossing:?}"))?;
    // With a parts list too, the hole table sits on it.
    let both = DrawingOptions {
        hole_table: Some(ViewKind::Top),
        parts_list: vec![PartsRow { item: "1".into(), part: "Block".into(), quantity: 1, ..PartsRow::default() }],
        ..DrawingOptions::default()
    };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &both).got()?;
    check_layout(&d)?;
    check(near(d.hole_table.min[1], d.parts_list.max[1]), || format!("hole table {:?} on parts list {:?}", d.hole_table, d.parts_list))
}

/// A detail view: the top view's hole (its smallest circle, by default) circled and lettered
/// on the view, and drawn again twice as large in a free part of the sheet, with its label.
#[test]
fn a_detail_view_magnifies_the_hole() -> Result<(), String> {
    let opts =
        DrawingOptions { detail: Some(DetailSpec { view: ViewKind::Top, center: None, radius: None, factor: 2.0 }), ..DrawingOptions::default() };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    check_layout(&d)?;
    check(!d.detail.is_empty() && d.frame.contains(&d.detail), || format!("detail {:?}", d.detail))?;
    let k = d.scale.factor();
    let circles: Vec<(f64, [f64; 2])> = d
        .entities
        .iter()
        .filter_map(|e| match e {
            Entity::Circle { radius, center, .. } => Some((*radius, *center)),
            _ => None,
        })
        .collect();
    // The hole, twice its size on the sheet, inside the detail.
    let hole = circles.iter().find(|(r, c)| (r - 4.0 * k * 2.0).abs() < 1e-6 && d.detail.contains(&Rect::new(*c, *c)));
    check(hole.is_some(), || format!("no doubled hole in the detail: {circles:?}"))?;
    let texts = d.texts();
    // Twice the sheet's scale, as a ratio in lowest terms.
    let (num, den) = (d.scale.num * 2, d.scale.den);
    let gcd = (1..=num.min(den)).rev().find(|g| num % g == 0 && den % g == 0).unwrap_or(1);
    let label = format!("DETAIL A ({}:{})", num / gcd, den / gcd);
    check(texts.contains(&label.as_str()), || format!("no {label}: {texts:?}"))?;
    check(texts.iter().filter(|t| **t == "A").count() == 1, || format!("the letter on the top view: {texts:?}"))?;
    // The letter is clear of the view's other text (the hole's diameter label).
    let letter = d.entities.iter().find(|e| matches!(e, Entity::Text { text, .. } if text == "A")).map(Entity::bounds).got()?;
    let clash = d.entities.iter().find(|e| matches!(e, Entity::Text { text, .. } if text != "A") && e.bounds().overlaps(&letter));
    check(clash.is_none(), || format!("the letter at {letter:?} sits on {clash:?}"))?;
    // Without one, no detail.
    let plain = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &DrawingOptions::default()).got()?;
    check(plain.detail.is_empty(), || "a detail nobody asked for".into())
}

// ---------------------------------------------------------------- 5. file formats

/// A minimal XML well-formedness check: one root element, properly nested tags, quoted
/// attributes without duplicates, known entity references, no stray `<`.
fn xml_well_formed(s: &str) -> Result<(), String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut stack: Vec<String> = Vec::new();
    let mut roots = 0;
    let entity_ok = |rest: &str| -> bool {
        let Some(end) = rest.find(';') else { return false };
        let name = &rest[1..end];
        matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
            || (name.starts_with("#x") && u32::from_str_radix(&name[2..], 16).is_ok())
            || (name.starts_with('#') && name[1..].parse::<u32>().is_ok())
    };
    let is_name = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.');
    while i < b.len() {
        if b[i] == b'<' {
            if s[i..].starts_with("<?") {
                let end = s[i..].find("?>").got()?;
                i += end + 2;
                continue;
            }
            if s[i..].starts_with("<!--") {
                let end = s[i..].find("-->").got()?;
                i += end + 3;
                continue;
            }
            let closing = b.get(i + 1) == Some(&b'/');
            let mut j = i + if closing { 2 } else { 1 };
            let start = j;
            while j < b.len() && is_name(b[j]) {
                j += 1;
            }
            let name = s[start..j].to_string();
            if name.is_empty() {
                return Err(format!("empty tag name at {i}"));
            }
            if closing {
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) != Some(&b'>') {
                    return Err(format!("bad end tag at {i}"));
                }
                if stack.pop().as_deref() != Some(name.as_str()) {
                    return Err(format!("mismatched </{name}> at {i}"));
                }
                i = j + 1;
                continue;
            }
            let mut attrs: Vec<String> = Vec::new();
            loop {
                let ws = j;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                match b.get(j) {
                    Some(b'>') => {
                        if stack.is_empty() {
                            roots += 1;
                        }
                        stack.push(name.clone());
                        j += 1;
                        break;
                    }
                    Some(b'/') if b.get(j + 1) == Some(&b'>') => {
                        if stack.is_empty() {
                            roots += 1;
                        }
                        j += 2;
                        break;
                    }
                    Some(_) => {
                        if ws == j {
                            return Err(format!("no space before attribute in <{name}> at {j}"));
                        }
                        let a0 = j;
                        while j < b.len() && is_name(b[j]) {
                            j += 1;
                        }
                        let an = s[a0..j].to_string();
                        if an.is_empty() || b.get(j) != Some(&b'=') {
                            return Err(format!("bad attribute in <{name}> at {j}"));
                        }
                        if attrs.contains(&an) {
                            return Err(format!("duplicate attribute {an}"));
                        }
                        attrs.push(an);
                        let q = *b.get(j + 1).got()?;
                        if q != b'"' && q != b'\'' {
                            return Err(format!("unquoted attribute at {j}"));
                        }
                        let v0 = j + 2;
                        let v_end = v0 + s[v0..].find(q as char).got()?;
                        let value = &s[v0..v_end];
                        if value.contains('<') {
                            return Err("'<' in attribute value".into());
                        }
                        for (k, _) in value.match_indices('&') {
                            if !entity_ok(&value[k..]) {
                                return Err("bad entity in attribute".into());
                            }
                        }
                        j = v_end + 1;
                    }
                    None => return Err("unterminated tag".into()),
                }
            }
            i = j;
        } else {
            if stack.is_empty() && !b[i].is_ascii_whitespace() {
                return Err(format!("text outside the root at {i}"));
            }
            if b[i] == b'&' && !entity_ok(&s[i..]) {
                return Err(format!("bad entity at {i}"));
            }
            i += 1;
        }
    }
    check(stack.is_empty() && roots == 1, || format!("unclosed {stack:?} or {roots} roots"))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// Checks that the PDF's xref table points at each "N 0 obj" and that stream lengths are right.
fn pdf_structure(pdf: &[u8]) -> Result<usize, String> {
    check(pdf.starts_with(b"%PDF-1."), || "no %PDF header".into())?;
    check(pdf.ends_with(b"%%EOF\n"), || "no %%EOF".into())?;
    let sx = rfind(pdf, b"startxref\n").got()? + "startxref\n".len();
    let line_end = sx + find(&pdf[sx..], b"\n").got()?;
    let xref_at: usize = std::str::from_utf8(&pdf[sx..line_end]).got()?.trim().parse().got()?;
    check(pdf[xref_at..].starts_with(b"xref\n"), || format!("startxref {xref_at} does not point at xref"))?;
    let mut lines = std::str::from_utf8(&pdf[xref_at..]).got()?.split('\n');
    lines.next();
    let header: Vec<usize> = lines.next().got()?.split(' ').map(|t| t.parse::<usize>()).collect::<Result<_, _>>().got()?;
    let (first, count) = (*header.first().got()?, *header.get(1).got()?);
    check(first == 0, || "xref does not start at 0".into())?;
    // Entries are fixed 20-byte records.
    let entries_at = xref_at + "xref\n".len() + format!("0 {count}\n").len();
    for i in 0..count {
        let rec = pdf.get(entries_at + 20 * i..entries_at + 20 * (i + 1)).got()?;
        let rec = std::str::from_utf8(rec).got()?;
        check(rec.ends_with(" \n") && rec.len() == 20, || format!("xref record {i} is not 20 bytes: {rec:?}"))?;
        if i == 0 {
            check(rec.starts_with("0000000000 65535 f"), || "bad free entry".into())?;
            continue;
        }
        let off: usize = rec[0..10].parse().got()?;
        let want = format!("{i} 0 obj");
        check(pdf[off..].starts_with(want.as_bytes()), || format!("xref entry {i} -> {off} is not '{want}'"))?;
    }
    // Stream length.
    let l = find(pdf, b"/Length ").got()? + "/Length ".len();
    let l_end = l + find(&pdf[l..], b" ").got()?;
    let length: usize = std::str::from_utf8(&pdf[l..l_end]).got()?.parse().got()?;
    let s0 = find(pdf, b"stream\n").got()? + "stream\n".len();
    check(pdf[s0 + length..].starts_with(b"\nendstream"), || "stream /Length is wrong".into())?;
    Ok(count - 1)
}

/// Checks group codes and values, balanced SECTION/ENDSEC and TABLE/ENDTAB, entity types and
/// layer names, and the final EOF.
fn dxf_structure(dxf: &str) -> Result<(usize, usize), String> {
    let lines: Vec<&str> = dxf.lines().collect();
    check(lines.len().is_multiple_of(2), || "odd number of lines".into())?;
    let mut in_section = false;
    let mut in_table = false;
    let mut sections = 0;
    let mut entities = 0;
    let mut section_name = String::new();
    let mut pairs = lines.chunks(2).peekable();
    let mut last = ("", "");
    while let Some(pair) = pairs.next() {
        let (code, value) = (*pair.first().got()?, *pair.get(1).got()?);
        let c: i32 = code.trim().parse().map_err(|_| format!("group code {code:?} is not an integer"))?;
        let real = (10..=59).contains(&c) || (140..=147).contains(&c) || (210..=239).contains(&c);
        let int = (60..=79).contains(&c) || (90..=99).contains(&c) || (170..=175).contains(&c) || (280..=289).contains(&c);
        let string = (0..=9).contains(&c) || (100..=102).contains(&c) || c == 999 || (1000..=1009).contains(&c);
        check(real || int || string, || format!("group code {c} is not one this writer should emit"))?;
        if real {
            value.trim().parse::<f64>().map_err(|_| format!("code {c}: {value:?} is not a real"))?;
        }
        if int {
            value.trim().parse::<i64>().map_err(|_| format!("code {c}: {value:?} is not an integer"))?;
        }
        if c == 0 {
            match value {
                "SECTION" => {
                    check(!in_section, || "nested SECTION".into())?;
                    in_section = true;
                    sections += 1;
                    let name = pairs.peek().got()?;
                    check(name.first() == Some(&"  2"), || "SECTION without a name".into())?;
                    section_name = name.get(1).got()?.to_string();
                }
                "ENDSEC" => {
                    check(in_section && !in_table, || "ENDSEC without SECTION".into())?;
                    in_section = false;
                }
                "TABLE" => {
                    check(in_section && !in_table, || "TABLE outside TABLES".into())?;
                    in_table = true;
                }
                "ENDTAB" => {
                    check(in_table, || "ENDTAB without TABLE".into())?;
                    in_table = false;
                }
                "EOF" => check(!in_section && pairs.peek().is_none(), || "EOF inside a section or not last".into())?,
                other if section_name == "ENTITIES" => {
                    check(matches!(other, "LINE" | "ARC" | "CIRCLE" | "TEXT"), || format!("entity {other}"))?;
                    entities += 1;
                }
                _ => {}
            }
        }
        if c == 8 {
            check(matches!(value, "VISIBLE" | "HIDDEN" | "DIM" | "BORDER"), || format!("layer {value}"))?;
        }
        last = (code, value);
    }
    check(last == ("  0", "EOF"), || "does not end with 0 EOF".into())?;
    check(!in_section, || "unclosed SECTION".into())?;
    Ok((sections, entities))
}

#[test]
fn svg_is_well_formed_xml() -> Result<(), String> {
    let opts = DrawingOptions { title: "A & B <\"quoted\"> 'x'".into(), ..DrawingOptions::default() };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    let svg = d.to_svg();
    xml_well_formed(&svg)?;
    check(svg.contains(r#"viewBox="0 0 420 297""#) && svg.contains(r#"width="420mm""#), || "no mm page size / viewBox".into())?;
    for layer in ["VISIBLE", "HIDDEN", "DIM", "BORDER"] {
        check(svg.contains(&format!(r#"<g id="{layer}""#)), || format!("no group {layer}"))?;
    }
    check(svg.contains("stroke-dasharray"), || "hidden lines are not dashed".into())?;
    check(svg.contains(">40</text>") && svg.contains(">⌀8</text>"), || "dimension texts missing".into())?;
    // The checker itself rejects broken XML.
    for bad in ["<a><b></a></b>", "<a x=1/>", "<a>&nope;</a>", "<a/><b/>", "<a>"] {
        check(xml_well_formed(bad).is_err(), || format!("checker accepted {bad}"))?;
    }
    Ok(())
}

#[test]
fn pdf_xref_offsets_point_at_objects() -> Result<(), String> {
    let opts = DrawingOptions { title: "Back\\slash (paren) ⌀ é".into(), ..DrawingOptions::default() };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    let pdf = d.to_pdf();
    let objects = pdf_structure(&pdf)?;
    check(objects == 5, || format!("{objects} objects"))?;
    check(find(&pdf, b"/BaseFont /Helvetica").is_some() && find(&pdf, b"/MediaBox [0 0 1190.5512 841.8898]").is_some(), || {
        "no Helvetica or wrong A3 MediaBox".into()
    })?;
    check(find(&pdf, b"(40) Tj").is_some() && find(&pdf, b"(\xD88) Tj").is_some(), || "dimension texts missing".into())?;
    check(find(&pdf, b"(Back\\\\slash \\(paren\\) \xD8 ?) Tj").is_some(), || "title not escaped".into())
}

#[test]
fn dxf_sections_balance_and_group_codes_are_valid() -> Result<(), String> {
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &DrawingOptions::default()).got()?;
    let dxf = d.to_dxf();
    let (sections, entities) = dxf_structure(&dxf)?;
    check(sections == 3, || format!("{sections} sections"))?;
    check(entities == d.entities.len(), || format!("{entities} DXF entities for {} drawing entities", d.entities.len()))?;
    check(dxf.contains("AC1009") && dxf.contains("%%c8"), || "not R12, or no diameter text".into())?;
    // Hidden lines are on the HIDDEN layer, whose line type is DASHED.
    check(dxf.contains("  8\nHIDDEN\n") && dxf.contains("  2\nHIDDEN\n 70\n0\n 62\n5\n  6\nDASHED\n"), || "no dashed HIDDEN layer".into())?;
    // An arc survives every writer.
    let mut d2 = d.clone();
    d2.entities.push(Entity::Arc { layer: trigon_drawing::Layer::Dim, center: [50.0, 50.0], radius: 10.0, start_deg: 30.0, end_deg: 250.0 });
    dxf_structure(&d2.to_dxf())?;
    xml_well_formed(&d2.to_svg())?;
    pdf_structure(&d2.to_pdf())?;
    Ok(())
}

// ---------------------------------------------------------------- 6. hostile input

#[test]
fn hostile_input_is_an_error_not_a_panic() -> Result<(), String> {
    let o = DrawingOptions::default();
    let mut nan = cube(10.0);
    nan.positions[3][1] = f64::NAN;
    let mut inf = cube(10.0);
    inf.positions[0][2] = f64::INFINITY;
    let mut degenerate = cube(10.0);
    degenerate.positions.extend([[0.0, 0.0, 0.0], [5.0, 5.0, 5.0], [10.0, 10.0, 10.0]]);
    degenerate.triangles.push([24, 25, 26]);
    degenerate.tri_face.push(9);
    let mut index = cube(10.0);
    index.triangles[2] = [0, 1, u32::MAX];
    let mut faces = cube(10.0);
    faces.tri_face.clear();
    let mut normals = cube(10.0);
    normals.normals = Some(vec![[f64::NAN, 0.0, 0.0]; 24]);
    let cases: Vec<(&str, Vec<Mesh>)> = vec![
        ("no bodies", vec![]),
        ("empty mesh", vec![Mesh::default()]),
        ("one empty body among good ones", vec![cube(1.0), Mesh::default()]),
        ("NaN", vec![nan]),
        ("infinity", vec![inf]),
        ("degenerate triangle", vec![degenerate]),
        ("index out of range", vec![index]),
        ("no tri_face", vec![faces]),
        ("NaN normals", vec![normals]),
    ];
    for (name, bodies) in &cases {
        check(make_drawing(bodies, &o).is_err(), || format!("{name}: make_drawing accepted it"))?;
        check(project_view(bodies, ViewKind::Front, &o.edges).is_err(), || format!("{name}: project_view accepted it"))?;
    }
    // Bad options.
    let part = [cube(10.0)];
    let bad_opts = [
        DrawingOptions { views: vec![], ..o.clone() },
        DrawingOptions { scale: Some(Scale { num: 1, den: 0 }), ..o.clone() },
        DrawingOptions { scale: Some(Scale { num: 50, den: 1 }), sheet: SheetSize::A4, ..o.clone() },
        DrawingOptions { edges: EdgeOptions { crease_angle_deg: f64::NAN, ..EdgeOptions::default() }, ..o.clone() },
    ];
    for (i, opts) in bad_opts.iter().enumerate() {
        check(make_drawing(&part, opts).is_err(), || format!("bad options #{i} accepted"))?;
    }
    // Pseudo-random garbage: must come back (Ok or Err), never panic.
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let specials = [0.0, -0.0, 1e-300, 1e300, f64::NAN, f64::INFINITY, 1.0, -1.0, 1e-9, 1e11];
    let mut errors = 0;
    for _ in 0..300 {
        let nv = (next() % 12) as usize;
        let nt = (next() % 12) as usize;
        let positions = (0..nv)
            .map(|_| {
                [0, 1, 2].map(|_| {
                    let r = next();
                    if r % 7 == 0 { specials[(r >> 8) as usize % specials.len()] } else { ((r >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 100.0 }
                })
            })
            .collect();
        let triangles = (0..nt).map(|_| [0, 1, 2].map(|_| (next() % (nv as u64 + 2)) as u32)).collect();
        let tri_face = (0..nt).map(|_| (next() % 3) as u32).collect();
        let m = Mesh { positions, normals: None, triangles, tri_face };
        match make_drawing(&[m], &o) {
            Ok(d) => {
                let _ = (d.to_svg(), d.to_pdf(), d.to_dxf());
            }
            Err(_) => errors += 1,
        }
    }
    check(errors > 0, || "garbage never produced an error".into())
}

// ---------------------------------------------------------------- example files

#[test]
fn writes_block_with_hole_example_files() -> Result<(), String> {
    let dir =
        std::env::var_os("TRIGON_DRAWING_OUT").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("trigon-drawing-example"));
    std::fs::create_dir_all(&dir).got()?;
    let opts = DrawingOptions {
        title: "Block with through-hole".into(),
        part_name: "BLOCK-40x25x10".into(),
        drawn_by: "trigon-drawing".into(),
        ..DrawingOptions::default()
    };
    let d = make_drawing(&[block_with_hole(40.0, 25.0, 10.0, 4.0, 32)], &opts).got()?;
    let files: [(&str, Vec<u8>); 3] =
        [("block-with-hole.svg", d.to_svg().into_bytes()), ("block-with-hole.pdf", d.to_pdf()), ("block-with-hole.dxf", d.to_dxf().into_bytes())];
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).got()?;
        let size = std::fs::metadata(&path).got()?.len();
        println!("wrote {} ({size} bytes, scale {})", path.display(), d.scale);
        check(size as usize == bytes.len() && size > 0, || "short write".into())?;
    }
    Ok(())
}

/// Holes of one size are labelled once with their count (a label per hole piled up on a
/// pattern of holes), and different sizes each get their own.
#[test]
fn equal_holes_share_one_diameter_label() -> Result<(), String> {
    let mut bodies = Vec::new();
    for i in 0..4 {
        let mut b = block_with_hole(20.0, 20.0, 5.0, 3.0, 32);
        for p in &mut b.positions {
            p[0] += 25.0 * f64::from(i);
        }
        bodies.push(b);
    }
    let mut odd = block_with_hole(20.0, 20.0, 5.0, 5.0, 32);
    for p in &mut odd.positions {
        p[1] += 30.0;
    }
    bodies.push(odd);
    let d = make_drawing(&bodies, &DrawingOptions::default()).got()?;
    let labels: Vec<&str> = d.texts().into_iter().filter(|t| t.contains('⌀')).collect();
    check(labels.contains(&"4× ⌀6") && labels.contains(&"⌀10"), || format!("{labels:?}"))?;
    check(labels.len() == 2, || format!("one label per size, got {labels:?}"))?;
    // In the view showing them, no two labels' text boxes overlap.
    let boxes: Vec<trigon_drawing::Rect> =
        d.entities.iter().filter(|e| matches!(e, Entity::Text { text, .. } if text.contains('⌀'))).map(|e| e.bounds()).collect();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let apart = a.max[0] <= b.min[0] || b.max[0] <= a.min[0] || a.max[1] <= b.min[1] || b.max[1] <= a.min[1];
            check(apart, || format!("labels overlap: {a:?} {b:?}"))?;
        }
    }
    Ok(())
}

/// Does segment a→b pass through the inside of `r`?
fn crosses(a: [f64; 2], b: [f64; 2], r: &Rect) -> bool {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let d = [b[0] - a[0], b[1] - a[1]];
    for k in 0..2 {
        let (min, max) = (r.min[k] + 0.01, r.max[k] - 0.01);
        if d[k].abs() < 1e-12 {
            if a[k] <= min || a[k] >= max {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((min - a[k]) / d[k], (max - a[k]) / d[k]);
        lo = lo.max(t0.min(t1));
        hi = hi.min(t0.max(t1));
    }
    lo < hi
}

/// A hole's leader never runs through another hole's label, nor another leader, whichever
/// hole is labelled first: here the holes are concentric (a collar over a plate's bore, as a
/// speaker's grille sits in its tower), so leaders all at 45° would lie on one line.
#[test]
fn hole_leaders_do_not_cross_labels() -> Result<(), String> {
    for swap in [false, true] {
        let big = block_with_hole(40.0, 40.0, 5.0, 10.0, 32);
        let mut small = block_with_hole(14.0, 14.0, 5.0, 3.0, 32);
        for p in &mut small.positions {
            p[2] += 5.0;
        }
        let bodies = if swap { vec![small, big] } else { vec![big, small] };
        let d = make_drawing(&bodies, &DrawingOptions::default()).got()?;
        let labels: Vec<Rect> =
            d.entities.iter().filter(|e| matches!(e, Entity::Text { text, .. } if text.contains('⌀'))).map(|e| e.bounds()).collect();
        check(labels.len() >= 2, || format!("two hole labels, got {}", labels.len()))?;
        // Leaders: diagonal dimension lines longer than an arrowhead.
        let leaders: Vec<([f64; 2], [f64; 2])> = d
            .entities
            .iter()
            .filter_map(|e| match e {
                Entity::Line { layer: trigon_drawing::Layer::Dim, a, b }
                    if (a[0] - b[0]).abs() > 1e-6 && (a[1] - b[1]).abs() > 1e-6 && (a[0] - b[0]).hypot(a[1] - b[1]) > 3.5 =>
                {
                    Some((*a, *b))
                }
                _ => None,
            })
            .collect();
        check(leaders.len() >= 2, || format!("two leaders, got {leaders:?}"))?;
        for (i, (a, b)) in leaders.iter().enumerate() {
            for r in &labels {
                check(!crosses(*a, *b, r), || format!("swap {swap}: leader {a:?}→{b:?} runs through label {r:?}"))?;
            }
            for (c, e) in &leaders[i + 1..] {
                // Leaders meet only if they share a line or cross; both are refused.
                let box_ce = Rect::new([c[0].min(e[0]), c[1].min(e[1])], [c[0].max(e[0]), c[1].max(e[1])]);
                let overlap = crosses(*a, *b, &box_ce) && {
                    let side = |p: [f64; 2]| (e[0] - c[0]) * (p[1] - c[1]) - (e[1] - c[1]) * (p[0] - c[0]);
                    side(*a) * side(*b) <= 1e-9
                };
                check(!overlap, || format!("swap {swap}: leaders {a:?}→{b:?} and {c:?}→{e:?} meet"))?;
            }
        }
    }
    Ok(())
}
