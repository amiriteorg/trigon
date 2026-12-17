//! Precision B-rep CAD builder and Feetech STS3215 / STS3250 servo hardware library.
//!
//! Used by [`crate::robots`] to construct genuinely buildable, 3D-printable robotic assemblies
//! (such as SO-101 and MicroDuck / Open Duck Mini v2) with true sketch-extruded contours,
//! lofted organic shells, open-back 3D-printable servo cradles (`45.6 × 25.1 mm` pocket +
//! `14 mm` rear cable-exit channel in one sketch extrude), `4×M3` (`Ø14 mm` BCD) horn bolt
//! circles, `Ø10.2 mm` rear idle bearing bores for double-shear U-clevises, stadium lightening
//! truss windows, and machined 12-fin CNC aluminum heatsinks on STS3250 actuators.

use serde_json::{Value, json};
use solidcraft_engine::Session;

use crate::urdf::{self, Frame, IDENTITY};

// ============================================================================
// Feetech STS3215 / STS3250 Exact Mechanical & Actuator Specifications
// ============================================================================

/// Feetech serial bus smart servo hardware variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ServoModel {
    /// Feetech STS3215 (12V, PA+GF charcoal case, 30 kg·cm / 2.94 N·m stall, 45 RPM, 55 g).
    #[default]
    Sts3215,
    /// Feetech STS3250 (12V, CNC anodized aluminum ribbed case, 50 kg·cm / 4.90 N·m stall, 75 RPM, 74.5 g).
    Sts3250,
}

/// Shared Feetech STS32xx mechanical envelope (mm).
///
/// Local servo coordinate convention:
/// - Output spline axis is local `+Z` at `(0, 0)`.
/// - Top housing face (horn side) lies at `Z = 0`; body extends down to `Z = -35.0`.
/// - Front nose face lies at `X = +10.11`; rear body face lies at `X = -35.09` (`45.2 mm` long).
/// - Case width spans `Y ∈ [-12.35, +12.35]` (`24.7 mm` wide).
/// - Metal round horn (`Ø19.95 mm`) spans `Z ∈ [+0.3, +4.5]` with `4×M3` holes on `Ø14.0 mm` BCD.
/// - Coaxial rear idle bearing flange sits at `Z ∈ [-36.8, -35.0]` (`Ø18.8 mm`) with `Ø10.0 mm` hub to `Z = -39.4`.
pub mod sts {
    pub const CASE_LEN: f64 = 45.2;
    pub const CASE_WID: f64 = 24.7;
    pub const CASE_HGT: f64 = 35.0;
    pub const SHAFT_FROM_NOSE: f64 = 10.11;
    pub const CASE_X_MAX: f64 = SHAFT_FROM_NOSE;
    pub const CASE_X_MIN: f64 = SHAFT_FROM_NOSE - CASE_LEN; // -35.09
    pub const CASE_X_MID: f64 = (CASE_X_MIN + CASE_X_MAX) * 0.5; // -12.49

    pub const HORN_RADIUS: f64 = 9.975; // Ø19.95 mm
    pub const HORN_Z_BOT: f64 = 0.3;
    pub const HORN_Z_TOP: f64 = 4.5;
    pub const HORN_BCD_RADIUS: f64 = 7.0; // Ø14.0 mm bolt circle
    pub const SPLINE_RADIUS: f64 = 2.95; // 25T Ø5.9 mm

    pub const IDLE_FLANGE_RADIUS: f64 = 9.4; // Ø18.8 mm rear bearing washer
    pub const IDLE_FLANGE_Z_BOT: f64 = -CASE_HGT - 1.8; // -36.8 mm
    pub const IDLE_PIN_RADIUS: f64 = 5.0; // Ø10.0 mm rear idle bearing hub

    /// 3D-printable servo pocket dimensions (`+0.2 mm` per-side clearance).
    pub const POCKET_LEN: f64 = 45.6;
    pub const POCKET_WID: f64 = 25.1;
    /// Clearances for standard M2 / M3 / idle-hub hardware.
    pub const M2_CLEARANCE_R: f64 = 1.1;
    pub const M3_CLEARANCE_R: f64 = 1.6;
    pub const SPLINE_SCREW_CLEARANCE_R: f64 = 3.1;
    pub const IDLE_BORE_R: f64 = 5.1;

    /// Half-height for centering the `35.0 mm` housing around a joint plane.
    pub const HALF_HGT: f64 = CASE_HGT * 0.5; // 17.5 mm
    /// Horn mounting face offset from centered servo plane (`17.5 + 4.5 = 22.0 mm`).
    pub const CENTERED_HORN_Z: f64 = HALF_HGT + HORN_Z_TOP;
    /// Rear idle bearing shoulder offset from centered servo plane (`-(17.5 + 1.8) = -19.3 mm`).
    pub const CENTERED_IDLE_Z: f64 = -(HALF_HGT + 1.8);
    /// Inner clear span between front horn face and rear idle shoulder (`41.3 mm`).
    pub const INNER_CLEVIS_SPAN: f64 = CENTERED_HORN_Z - CENTERED_IDLE_Z;
}

impl ServoModel {
    /// Parse a user/CLI/MCP servo identifier (`"sts3215"` or `"sts3250"`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "" | "sts3215" | "3215" | "sts3215c018" => Ok(Self::Sts3215),
            "sts3250" | "3250" => Ok(Self::Sts3250),
            other => Err(format!("unknown servo `{other}`; supported servos: sts3215, sts3250")),
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Sts3215 => "sts3215",
            Self::Sts3250 => "sts3250",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Sts3215 => "Feetech STS3215 (12V · 30 kg·cm)",
            Self::Sts3250 => "Feetech STS3250 (12V · 50 kg·cm)",
        }
    }

    /// 12V stall torque (N·m).
    pub const fn stall_torque_nm(self) -> f64 {
        match self {
            Self::Sts3215 => 2.94,
            Self::Sts3250 => 4.90,
        }
    }

    /// 12V no-load speed (rad/s).
    pub const fn max_velocity_rad_s(self) -> f64 {
        match self {
            Self::Sts3215 => 4.71,
            Self::Sts3250 => 7.85,
        }
    }

    /// Viscous damping for dynamics simulation (N·m·s/rad).
    pub const fn damping(self) -> f64 {
        match self {
            Self::Sts3215 => 0.12,
            Self::Sts3250 => 0.15,
        }
    }

    /// Individual actuator mass (grams).
    pub const fn mass_g(self) -> f64 {
        match self {
            Self::Sts3215 => 55.0,
            Self::Sts3250 => 74.5,
        }
    }

    /// Recommended 3D-printed bracket cheek & cradle wall thickness (mm).
    pub const fn bracket_wall(self) -> f64 {
        match self {
            Self::Sts3215 => 3.6,
            Self::Sts3250 => 4.4,
        }
    }

    /// Actuator `(effort_nm, velocity_rad_s, damping)` scaled by an optional load factor.
    pub fn dynamics(self, effort_scale: f64, damping_scale: f64) -> (f64, f64, f64) {
        (self.stall_torque_nm() * effort_scale, self.max_velocity_rad_s(), self.damping() * damping_scale)
    }
}

// ============================================================================
// Frame Math Helpers
// ============================================================================

pub fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 { [0.0, 0.0, 1.0] } else { [v[0] / n, v[1] / n, v[2] / n] }
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Construct a right-handed rigid `Frame` from `origin` (mm), desired local `+X` direction,
/// and desired local `+Z` direction (orthogonalized cleanly).
pub fn frame_from_xz(origin: [f64; 3], x_hint: [f64; 3], z_dir: [f64; 3]) -> Frame {
    let z = normalize3(z_dir);
    let proj = dot3(x_hint, z);
    let x_raw = [x_hint[0] - proj * z[0], x_hint[1] - proj * z[1], x_hint[2] - proj * z[2]];
    let x_len = (x_raw[0] * x_raw[0] + x_raw[1] * x_raw[1] + x_raw[2] * x_raw[2]).sqrt();
    let x = if x_len > 1e-9 {
        [x_raw[0] / x_len, x_raw[1] / x_len, x_raw[2] / x_len]
    } else {
        let fallback = if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        normalize3(cross3(fallback, z))
    };
    let y = normalize3(cross3(z, x));
    [[x[0], y[0], z[0], origin[0]], [x[1], y[1], z[1], origin[1]], [x[2], y[2], z[2], origin[2]], [0.0, 0.0, 0.0, 1.0]]
}

/// Frame placing a Feetech STS3215/STS3250 **centered along its shaft axis** around `pivot`:
/// - Case spans `[-17.5, +17.5]` along `shaft_z`
/// - Horn mounting face lies at `pivot + 22.0 * shaft_z`
/// - Rear idle bearing shoulder lies at `pivot - 19.3 * shaft_z`
/// - Nose (`+10.11 mm`) points along `nose_x`, bulk body (`-35.09 mm`) extends along `-nose_x`.
pub fn centered_servo_frame(pivot: [f64; 3], nose_x: [f64; 3], shaft_z: [f64; 3]) -> Frame {
    let z = normalize3(shaft_z);
    let top_origin = [pivot[0] + sts::HALF_HGT * z[0], pivot[1] + sts::HALF_HGT * z[1], pivot[2] + sts::HALF_HGT * z[2]];
    frame_from_xz(top_origin, nose_x, z)
}

/// Frame placing a Feetech STS3215/STS3250 so its **horn outer mounting face** lands exactly at
/// `horn_face_origin`, with output shaft pointing along `shaft_z` and nose along `nose_x`.
pub fn horn_flush_servo_frame(horn_face_origin: [f64; 3], nose_x: [f64; 3], shaft_z: [f64; 3]) -> Frame {
    let z = normalize3(shaft_z);
    let top_origin =
        [horn_face_origin[0] - sts::HORN_Z_TOP * z[0], horn_face_origin[1] - sts::HORN_Z_TOP * z[1], horn_face_origin[2] - sts::HORN_Z_TOP * z[2]];
    frame_from_xz(top_origin, nose_x, z)
}

// ============================================================================
// B-Rep CAD Primitives & Part Appearance
// ============================================================================

/// Circular through-hole in a 2D sketch plane (mm).
#[derive(Clone, Copy, Debug)]
pub struct Hole2D {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
}

/// Stadium / pill lightening slot in a 2D sketch plane (mm).
#[derive(Clone, Copy, Debug)]
pub struct Slot2D {
    pub p0: [f64; 2],
    pub p1: [f64; 2],
    pub width: f64,
}

/// Horizontal elliptical cross-section for organic B-rep lofting (mm).
#[derive(Clone, Copy, Debug)]
pub struct EllipseSection {
    pub z: f64,
    pub cx: f64,
    pub cy: f64,
    pub rx: f64,
    pub ry: f64,
}

/// Surface finish / material specification for a CAD part.
#[derive(Clone, Debug)]
pub struct PartFinish {
    pub material_id: Option<String>,
    pub color: Option<[f32; 4]>,
}

impl PartFinish {
    pub fn mat(id: &str) -> Self {
        Self { material_id: Some(id.to_string()), color: None }
    }

    pub fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { material_id: None, color: Some([r, g, b, 1.0]) }
    }

    pub fn rgba(c: [f32; 4]) -> Self {
        Self { material_id: None, color: Some(c) }
    }
}

/// Single-material B-rep solid geometry (mm) built in local coordinates and placed by `Frame`.
#[derive(Clone, Debug)]
pub enum CadGeometry {
    Box([f64; 3]),
    Cylinder {
        radius: f64,
        length: f64,
    },
    Cone {
        radius: f64,
        top_radius: f64,
        height: f64,
    },
    Torus {
        major: f64,
        minor: f64,
    },
    Sphere {
        radius: f64,
    },
    Mesh {
        file: String,
        scale: [f64; 3],
    },
    /// Rounded-corner plate centered at `(0, 0, 0)` with optional holes, slots, and draft taper.
    RoundedPlate {
        x: f64,
        y: f64,
        z: f64,
        radius: f64,
        taper_deg: f64,
        holes: Vec<Hole2D>,
        slots: Vec<Slot2D>,
    },
    /// Open-back 3D-printable servo C-cradle (or closed pocket collar) drawn in ONE 2D sketch and
    /// extruded cleanly with ZERO 3D boolean cut overhead.
    ServoPocketCradle {
        pocket_x: f64,
        pocket_y: f64,
        wall: f64,
        depth: f64,
        /// Opening width along the `-X` rear wall for serial-bus cable routing (`0.0` = closed collar).
        rear_slot_y: f64,
    },
    /// CNC-machined ribbed aluminum motor heatsink sleeve (STS3250 signature) drawn in ONE 2D
    /// sketch with cooling fins along both flanks and extruded cleanly in a single operation.
    RibbedHeatsink {
        x: f64,
        y: f64,
        z: f64,
        fin_depth: f64,
        fins_per_side: usize,
    },
    /// Circular flange / horn / turret plate centered at `(0, 0, 0)` with real through-holes & slots.
    Disc {
        radius: f64,
        thickness: f64,
        holes: Vec<Hole2D>,
        slots: Vec<Slot2D>,
    },
    /// True tangent-sided tapered link arm running from `(0, 0)` (`r_a`) to `(c2c, 0)` (`r_b`) along `+X`,
    /// centered in `Z ∈ [-thickness/2, +thickness/2]`, with real bolt circles & truss lightening slots.
    TaperedArm {
        c2c: f64,
        r_a: f64,
        r_b: f64,
        thickness: f64,
        holes: Vec<Hole2D>,
        slots: Vec<Slot2D>,
    },
    /// Organic B-rep loft across ordered horizontal elliptical cross-sections (XY sketches at `z`),
    /// with an optional carved internal rectangular cavity `([cx, cy, cz], [sx, sy, sz])` for real
    /// hollow 3D-printable enclosures (e.g., MicroDuck's head shell housing internal gimbal servos).
    LoftEllipses {
        sections: Vec<EllipseSection>,
        cavity_box: Option<([f64; 3], [f64; 3])>,
    },
}

impl From<urdf::Geometry> for CadGeometry {
    fn from(g: urdf::Geometry) -> Self {
        match g {
            urdf::Geometry::Box(s) => Self::Box(s),
            urdf::Geometry::Cylinder { radius, length } => Self::Cylinder { radius, length },
            urdf::Geometry::Sphere { radius } => Self::Sphere { radius },
            urdf::Geometry::Mesh { file, scale } => Self::Mesh { file, scale },
        }
    }
}

/// One placed single-material CAD solid belonging to a robot link.
#[derive(Clone, Debug)]
pub struct CadPart {
    pub geometry: CadGeometry,
    pub origin: Frame,
    pub finish: PartFinish,
}

impl CadPart {
    pub fn new(geometry: CadGeometry, origin: Frame, finish: PartFinish) -> Self {
        Self { geometry, origin, finish }
    }

    /// Uniformly scale this part's local placement and geometry by `s`.
    pub fn scale(&mut self, s: f64) {
        for i in 0..3 {
            self.origin[i][3] *= s;
        }
        match &mut self.geometry {
            CadGeometry::Box(sz) => {
                sz[0] *= s;
                sz[1] *= s;
                sz[2] *= s;
            }
            CadGeometry::Cylinder { radius, length } => {
                *radius *= s;
                *length *= s;
            }
            CadGeometry::Cone { radius, top_radius, height } => {
                *radius *= s;
                *top_radius *= s;
                *height *= s;
            }
            CadGeometry::Torus { major, minor } => {
                *major *= s;
                *minor *= s;
            }
            CadGeometry::Sphere { radius } => *radius *= s,
            CadGeometry::Mesh { scale, .. } => {
                scale[0] *= s;
                scale[1] *= s;
                scale[2] *= s;
            }
            CadGeometry::RoundedPlate { x, y, z, radius, holes, slots, .. } => {
                *x *= s;
                *y *= s;
                *z *= s;
                *radius *= s;
                for h in holes {
                    h.cx *= s;
                    h.cy *= s;
                    h.r *= s;
                }
                for sl in slots {
                    sl.p0[0] *= s;
                    sl.p0[1] *= s;
                    sl.p1[0] *= s;
                    sl.p1[1] *= s;
                    sl.width *= s;
                }
            }
            CadGeometry::ServoPocketCradle { pocket_x, pocket_y, wall, depth, rear_slot_y } => {
                *pocket_x *= s;
                *pocket_y *= s;
                *wall *= s;
                *depth *= s;
                *rear_slot_y *= s;
            }
            CadGeometry::RibbedHeatsink { x, y, z, fin_depth, .. } => {
                *x *= s;
                *y *= s;
                *z *= s;
                *fin_depth *= s;
            }
            CadGeometry::Disc { radius, thickness, holes, slots } => {
                *radius *= s;
                *thickness *= s;
                for h in holes {
                    h.cx *= s;
                    h.cy *= s;
                    h.r *= s;
                }
                for sl in slots {
                    sl.p0[0] *= s;
                    sl.p0[1] *= s;
                    sl.p1[0] *= s;
                    sl.p1[1] *= s;
                    sl.width *= s;
                }
            }
            CadGeometry::TaperedArm { c2c, r_a, r_b, thickness, holes, slots } => {
                *c2c *= s;
                *r_a *= s;
                *r_b *= s;
                *thickness *= s;
                for h in holes {
                    h.cx *= s;
                    h.cy *= s;
                    h.r *= s;
                }
                for sl in slots {
                    sl.p0[0] *= s;
                    sl.p0[1] *= s;
                    sl.p1[0] *= s;
                    sl.p1[1] *= s;
                    sl.width *= s;
                }
            }
            CadGeometry::LoftEllipses { sections, cavity_box } => {
                for sec in sections {
                    sec.z *= s;
                    sec.cx *= s;
                    sec.cy *= s;
                    sec.rx *= s;
                    sec.ry *= s;
                }
                if let Some((c, sz)) = cavity_box {
                    for k in 0..3 {
                        c[k] *= s;
                        sz[k] *= s;
                    }
                }
            }
        }
    }
}

// ============================================================================
// Standard Hardware Hole Patterns
// ============================================================================

/// Standard Feetech round metal horn hole pattern (`4×M3` on `Ø14.0 mm` BCD + optional spline screw bore).
pub fn horn_bolt_holes(cx: f64, cy: f64, include_center: bool) -> Vec<Hole2D> {
    let mut holes = Vec::with_capacity(5);
    if include_center {
        holes.push(Hole2D { cx, cy, r: sts::SPLINE_SCREW_CLEARANCE_R });
    }
    let r = sts::HORN_BCD_RADIUS;
    for angle_deg in [0.0_f64, 90.0, 180.0, 270.0] {
        let a = angle_deg.to_radians();
        holes.push(Hole2D { cx: cx + r * a.cos(), cy: cy + r * a.sin(), r: sts::M3_CLEARANCE_R });
    }
    holes
}

/// Circular bolt pattern around `(cx, cy)`.
pub fn bolt_circle(cx: f64, cy: f64, bcd_radius: f64, count: usize, hole_r: f64, start_deg: f64) -> Vec<Hole2D> {
    (0..count)
        .map(|i| {
            let a = (start_deg + 360.0 * (i as f64) / (count.max(1) as f64)).to_radians();
            Hole2D { cx: cx + bcd_radius * a.cos(), cy: cy + bcd_radius * a.sin(), r: hole_r }
        })
        .collect()
}

// ============================================================================
// Mechanical Assembly Builders (Servos, Open-Back Cradles, Double-Shear Brackets)
// ============================================================================

/// Build a detailed, fast multi-material **Feetech STS3215** or **STS3250** serial bus servo
/// assembly in local coordinates (output shaft along `+Z` at `(0, 0)`, top face at `Z = 0`, horn
/// outer mounting face at `Z = +4.5`, rear idle bearing shoulder at `Z = -36.8`).
///
/// Compact body budget (5 bodies for STS3215, 6 bodies for STS3250) so even 14-servo bipeds build
/// smoothly while retaining every recognizable mechanical feature:
/// - **STS3215**: PA+GF charcoal rounded housing, stepped upper gearbox nose, anodized crimson CNC
///   round metal horn (`4×M3` on `Ø14 mm` BCD), 25T stainless spline, coaxial rear idle bearing hub,
///   and rear 3-pin Molex serial bus header.
/// - **STS3250**: CNC anodized black aluminum top/bottom end caps, CNC space-grey aluminum 12-fin
///   ribbed motor heatsink mid-section, gold anodized CNC round metal horn (`4×M3` on `Ø14 mm` BCD),
///   25T stainless spline, coaxial rear idle bearing hub, and rear Molex header.
pub fn servo_unit(model: ServoModel, frame: Frame) -> Vec<CadPart> {
    let mut parts = Vec::with_capacity(7);
    let place = |xyz: [f64; 3]| urdf::mul(&frame, &urdf::origin_from_xyz_rpy(xyz, [0.0; 3]));

    match model {
        ServoModel::Sts3215 => {
            // PA+GF charcoal main body (`Z ∈ [-35.0, -5.0]`) + dark stepped gearbox cap (`Z ∈ [-5.0, 0.0]`)
            parts.push(CadPart::new(
                CadGeometry::RoundedPlate {
                    x: sts::CASE_LEN,
                    y: sts::CASE_WID,
                    z: 30.0,
                    radius: 2.4,
                    taper_deg: 0.0,
                    holes: Vec::new(),
                    slots: Vec::new(),
                },
                place([sts::CASE_X_MID, 0.0, -20.0]),
                PartFinish::rgb(0.15, 0.16, 0.19),
            ));
            parts.push(CadPart::new(
                CadGeometry::Box([23.5, sts::CASE_WID - 0.6, 5.0]),
                place([sts::CASE_X_MAX - 11.75, 0.0, -2.5]),
                PartFinish::rgb(0.10, 0.11, 0.13),
            ));
            // CNC anodized round metal horn (`Ø19.95 × 4.2 mm`) with real 4×M3 bolt holes!
            parts.push(CadPart::new(
                CadGeometry::Disc {
                    radius: sts::HORN_RADIUS,
                    thickness: sts::HORN_Z_TOP - sts::HORN_Z_BOT,
                    holes: horn_bolt_holes(0.0, 0.0, false),
                    slots: Vec::new(),
                },
                place([0.0, 0.0, (sts::HORN_Z_BOT + sts::HORN_Z_TOP) * 0.5]),
                PartFinish::mat("aluminium-anodised-red"),
            ));
        }
        ServoModel::Sts3250 => {
            // Full-height CNC black anodized chassis core (`Z ∈ [-35.0, 0.0]`, forms crisp black top/bottom caps)
            parts.push(CadPart::new(
                CadGeometry::RoundedPlate {
                    x: sts::CASE_LEN,
                    y: sts::CASE_WID,
                    z: sts::CASE_HGT,
                    radius: 2.4,
                    taper_deg: 0.0,
                    holes: Vec::new(),
                    slots: Vec::new(),
                },
                place([sts::CASE_X_MID, 0.0, -sts::HALF_HGT]),
                PartFinish::mat("aluminium-anodised-black"),
            ));
            // Signature CNC titanium/space-grey aluminum 12-fin ribbed heatsink mid-sleeve (`Z ∈ [-28.0, -7.0]`)
            parts.push(CadPart::new(
                CadGeometry::RibbedHeatsink { x: sts::CASE_LEN + 0.4, y: sts::CASE_WID + 0.4, z: 21.0, fin_depth: 1.0, fins_per_side: 6 },
                place([sts::CASE_X_MID, 0.0, -17.5]),
                PartFinish::mat("aluminium-anodised-grey"),
            ));
            // Gold-anodized CNC round metal horn (`Ø19.95 × 4.2 mm`) with real 4×M3 bolt holes!
            parts.push(CadPart::new(
                CadGeometry::Disc {
                    radius: sts::HORN_RADIUS,
                    thickness: sts::HORN_Z_TOP - sts::HORN_Z_BOT,
                    holes: horn_bolt_holes(0.0, 0.0, false),
                    slots: Vec::new(),
                },
                place([0.0, 0.0, (sts::HORN_Z_BOT + sts::HORN_Z_TOP) * 0.5]),
                PartFinish::mat("aluminium-anodised-gold"),
            ));
        }
    }

    // Center 25T stainless spline + M3 horn screw (`Z ∈ [0.0, +5.3]`).
    parts.push(CadPart::new(
        CadGeometry::Cylinder { radius: sts::SPLINE_RADIUS, length: 5.3 },
        place([0.0, 0.0, 2.65]),
        PartFinish::mat("steel-stainless"),
    ));
    // Rear coaxial idle bearing hub (stepped stainless cone/pin `Z ∈ [-39.4, -35.0]`).
    parts.push(CadPart::new(
        CadGeometry::Cylinder { radius: sts::IDLE_FLANGE_RADIUS, length: 1.8 },
        place([0.0, 0.0, -sts::CASE_HGT - 0.9]),
        PartFinish::mat("aluminium-brushed"),
    ));
    parts.push(CadPart::new(
        CadGeometry::Cylinder { radius: sts::IDLE_PIN_RADIUS, length: 2.6 },
        place([0.0, 0.0, -sts::CASE_HGT - 3.1]),
        PartFinish::mat("steel-stainless"),
    ));
    // Dual 3-pin Molex 5264 serial-bus connector header on rear face (`X = -35.09`).
    parts.push(CadPart::new(CadGeometry::Box([3.8, 14.0, 8.2]), place([sts::CASE_X_MIN - 1.1, 0.0, -28.5]), PartFinish::rgb(0.84, 0.85, 0.87)));

    parts
}

/// Build a genuinely 3D-printable **open-back servo C-cradle** (`45.6 × 25.1 mm` clearance pocket
/// + `14.0 mm` rear cable-exit channel) in the exact local coordinate frame of [`servo_unit`].
///
/// Drawn in ONE 2D sketch and extruded in ONE operation (zero slow 3D boolean cuts!), and kept
/// sleek (`depth` typically `15–22 mm`) so STS3250 aluminum heatsink fins stay visible and cooled!
pub fn servo_cradle(frame: Frame, wall: f64, depth: f64, z_center: f64, wire_notch: bool, finish: PartFinish) -> CadPart {
    let origin = urdf::mul(&frame, &urdf::origin_from_xyz_rpy([sts::CASE_X_MID, 0.0, z_center], [0.0; 3]));
    CadPart::new(
        CadGeometry::ServoPocketCradle {
            pocket_x: sts::POCKET_LEN,
            pocket_y: sts::POCKET_WID,
            wall,
            depth,
            rear_slot_y: if wire_notch { 14.5 } else { 0.0 },
        },
        origin,
        finish,
    )
}

/// Build a **double-shear U-clevis** straddling a servo's front metal horn (`Z = +4.5`, with real
/// `4×M3` bolt holes on `Ø14 mm` BCD + `Ø6.2 mm` center clearance bore) and rear coaxial idle
/// bearing hub (`Z = -36.8`, with `Ø10.2 mm` bearing bore), joined by a rounded backing web with
/// cable pass-through bore at `X = arm_len`.
///
/// Web outer face lies deterministically at `X = arm_len + r_end + 0.6` regardless of `wall`.
pub fn double_shear_clevis(servo_frame: Frame, wall: f64, arm_len: f64, r_pivot: f64, r_end: f64, finish: PartFinish) -> Vec<CadPart> {
    let z_front = sts::HORN_Z_TOP + wall * 0.5;
    let z_rear = sts::IDLE_FLANGE_Z_BOT - wall * 0.5;
    // Keep bridge web strictly flush/inset inside cheek thickness so zero outer-face Z-fighting occurs.
    let bridge_span = sts::INNER_CLEVIS_SPAN + 2.0 * wall - 0.4;
    let z_mid = (z_front + z_rear) * 0.5;
    let mut parts = Vec::with_capacity(3);

    // Front horn-side cheek (`4×M3` bolt circle + center spline screw clearance).
    parts.push(CadPart::new(
        CadGeometry::TaperedArm {
            c2c: arm_len,
            r_a: r_pivot,
            r_b: r_end,
            thickness: wall,
            holes: horn_bolt_holes(0.0, 0.0, true),
            slots: Vec::new(),
        },
        urdf::mul(&servo_frame, &urdf::origin_from_xyz_rpy([0.0, 0.0, z_front], [0.0; 3])),
        finish.clone(),
    ));

    // Rear idle-bearing cheek (`Ø10.2 mm` coaxial idle bearing bore).
    parts.push(CadPart::new(
        CadGeometry::TaperedArm {
            c2c: arm_len,
            r_a: r_pivot,
            r_b: r_end,
            thickness: wall,
            holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: sts::IDLE_BORE_R }],
            slots: Vec::new(),
        },
        urdf::mul(&servo_frame, &urdf::origin_from_xyz_rpy([0.0, 0.0, z_rear], [0.0; 3])),
        finish.clone(),
    ));

    // Rigid rounded backing web spanning between the front & rear cheeks at `X = arm_len`,
    // with a centered circular cable-routing & weight-relief bore.
    let web_frame = urdf::mul(&servo_frame, &frame_from_xz([arm_len + r_end - wall * 0.5, 0.0, z_mid], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]));
    parts.push(CadPart::new(
        CadGeometry::RoundedPlate {
            x: r_end * 1.92,
            y: bridge_span,
            z: wall + 1.2,
            radius: 3.0,
            taper_deg: 0.0,
            holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: (r_end * 0.46).clamp(3.0, 6.0) }],
            slots: Vec::new(),
        },
        web_frame,
        finish,
    ));

    parts
}

/// Build a **twin-cheek double-shear structural link boom** (upper arm, forearm, neck, thigh, shin)
/// straddling a servo's front horn (`4×M3` bolt circle) and rear idle hub (`Ø10.2 mm` bearing bore),
/// with contoured tapered outer profiles, stadium truss lightening windows, and brushed-aluminum
/// cylindrical tie-rod cross spacers.
#[allow(clippy::too_many_arguments)]
pub fn double_shear_boom(
    servo_frame: Frame,
    wall: f64,
    cheek_len: f64,
    r_a: f64,
    r_b: f64,
    truss_windows: usize,
    spacer_xs: &[f64],
    cheek_finish: PartFinish,
    spacer_finish: PartFinish,
) -> Vec<CadPart> {
    let z_front = sts::HORN_Z_TOP + wall * 0.5;
    let z_rear = sts::IDLE_FLANGE_Z_BOT - wall * 0.5;
    let clear_span = sts::HORN_Z_TOP - sts::IDLE_FLANGE_Z_BOT;
    let z_mid = (sts::HORN_Z_TOP + sts::IDLE_FLANGE_Z_BOT) * 0.5;

    let mut slots = Vec::new();
    let x_start = r_a + 5.5;
    let x_end = cheek_len - r_b - 5.5;
    if truss_windows > 0 && x_end - x_start >= 11.0 {
        let usable = x_end - x_start;
        let rib = 6.0;
        let seg = (usable - rib * ((truss_windows - 1) as f64)) / (truss_windows as f64);
        for i in 0..truss_windows {
            let sx0 = x_start + (i as f64) * (seg + rib);
            let sx1 = sx0 + seg;
            let xm = 0.5 * (sx0 + sx1);
            let t = (xm / cheek_len.max(1.0)).clamp(0.0, 1.0);
            let local_r = r_a + (r_b - r_a) * t;
            let slot_w = (local_r * 0.88).clamp(5.5, 14.5);
            let half_slot = slot_w * 0.5;
            if sx1 - sx0 > slot_w + 2.2 {
                slots.push(Slot2D { p0: [sx0 + half_slot, 0.0], p1: [sx1 - half_slot, 0.0], width: slot_w });
            }
        }
    }

    // Only drill M3 tie-rod spacer holes where the spacer falls outside every lightening slot
    // (avoiding even-odd inner islands in solid.extrude!).
    let mut front_holes = horn_bolt_holes(0.0, 0.0, true);
    let mut rear_holes = vec![Hole2D { cx: 0.0, cy: 0.0, r: sts::IDLE_BORE_R }];
    let hits_slot = |sx: f64| -> bool {
        slots.iter().any(|sl| {
            let lo = sl.p0[0].min(sl.p1[0]) - sl.width * 0.5 - sts::M3_CLEARANCE_R - 0.8;
            let hi = sl.p0[0].max(sl.p1[0]) + sl.width * 0.5 + sts::M3_CLEARANCE_R + 0.8;
            sx >= lo && sx <= hi
        })
    };
    let mut placed_spacers = Vec::new();
    for &sx in spacer_xs {
        if !hits_slot(sx) && sx > r_a + 2.0 && sx < cheek_len + r_b - 4.0 {
            front_holes.push(Hole2D { cx: sx, cy: 0.0, r: sts::M3_CLEARANCE_R });
            rear_holes.push(Hole2D { cx: sx, cy: 0.0, r: sts::M3_CLEARANCE_R });
            placed_spacers.push(sx);
        }
    }

    let mut parts = Vec::with_capacity(2 + placed_spacers.len());
    parts.push(CadPart::new(
        CadGeometry::TaperedArm { c2c: cheek_len, r_a, r_b, thickness: wall, holes: front_holes, slots: slots.clone() },
        urdf::mul(&servo_frame, &urdf::origin_from_xyz_rpy([0.0, 0.0, z_front], [0.0; 3])),
        cheek_finish.clone(),
    ));
    parts.push(CadPart::new(
        CadGeometry::TaperedArm { c2c: cheek_len, r_a, r_b, thickness: wall, holes: rear_holes, slots },
        urdf::mul(&servo_frame, &urdf::origin_from_xyz_rpy([0.0, 0.0, z_rear], [0.0; 3])),
        cheek_finish,
    ));
    for sx in placed_spacers {
        parts.push(CadPart::new(
            CadGeometry::Cylinder { radius: 3.4, length: clear_span + 0.4 },
            urdf::mul(&servo_frame, &urdf::origin_from_xyz_rpy([sx, 0.0, z_mid], [0.0; 3])),
            spacer_finish.clone(),
        ));
    }
    parts
}

// ============================================================================
// Engine Execution of B-Rep CAD Geometry
// ============================================================================

/// Draw inner circular holes and stadium slots inside the currently open sketch in `session`.
fn draw_inner_cutouts(session: &mut Session, holes: &[Hole2D], slots: &[Slot2D]) -> Result<(), String> {
    let run = |s: &mut Session, cmd: &str, params: Value| s.execute(cmd, &params).map_err(|e| format!("{cmd}: {e}"));
    for h in holes {
        if h.r > 0.1 {
            run(session, "sketch.circle.center", json!({ "center": [h.cx, h.cy], "radius": h.r }))?;
        }
    }
    for sl in slots {
        let dx = sl.p1[0] - sl.p0[0];
        let dy = sl.p1[1] - sl.p0[1];
        if (dx * dx + dy * dy).sqrt() > 0.2 && sl.width > 0.2 {
            run(session, "sketch.slot.center_to_center", json!({ "p0": sl.p0, "p1": sl.p1, "width": sl.width }))?;
        }
    }
    Ok(())
}

/// Instantiate a single [`CadGeometry`] solid in `session` at world transform `place`, returning
/// the created body name. All helper sketches are left finished (hidden in one batch at the end).
pub fn execute_cad_geometry(
    session: &mut Session,
    geometry: &CadGeometry,
    place: &Frame,
    link_name: &str,
    fresh: &mut impl FnMut(&str) -> String,
    sketch_counter: &mut usize,
) -> Result<String, String> {
    let run = |s: &mut Session, cmd: &str, params: Value| s.execute(cmd, &params).map_err(|e| format!("{cmd}: {e}"));
    let mut next_sketch = || {
        *sketch_counter += 1;
        format!("_rsk_{}", *sketch_counter)
    };

    let name = fresh(link_name);
    let extrude_one = |s: &mut Session, params: Value| -> Result<(), String> {
        let before = s.world_state().map(|w| w.bodies.len()).unwrap_or(0);
        s.execute("solid.extrude", &params).map_err(|e| format!("solid.extrude: {e}"))?;
        let after = s.world_state().map(|w| w.bodies.len()).unwrap_or(0);
        if after != before + 1 {
            return Err(format!(
                "solid.extrude for {name} produced {} bodies (expected 1; overlapping cutout/island?)",
                after.saturating_sub(before)
            ));
        }
        Ok(())
    };
    match geometry {
        CadGeometry::Box([x, y, z]) => {
            run(
                session,
                "solid.box",
                json!({ "length": x, "width": y, "height": z, "corner": [-x / 2.0, -y / 2.0, -z / 2.0], "operation": "new", "body_name": name }),
            )?;
        }
        CadGeometry::Cylinder { radius, length } => {
            run(
                session,
                "solid.cylinder",
                json!({ "radius": radius, "height": length, "base": [0.0, 0.0, -length / 2.0], "operation": "new", "body_name": name }),
            )?;
        }
        CadGeometry::Cone { radius, top_radius, height } => {
            run(
                session,
                "solid.cone",
                json!({
                    "radius": radius,
                    "top_radius": top_radius,
                    "height": height,
                    "base": [0.0, 0.0, -height / 2.0],
                    "operation": "new",
                    "body_name": name
                }),
            )?;
        }
        CadGeometry::Torus { major, minor } => {
            run(session, "solid.torus", json!({ "major": major, "minor": minor, "center": [0.0, 0.0, 0.0], "operation": "new", "body_name": name }))?;
        }
        CadGeometry::Sphere { radius } => {
            run(session, "solid.sphere", json!({ "radius": radius, "operation": "new", "body_name": name }))?;
        }
        CadGeometry::Mesh { .. } => {
            return Err("mesh geometry must be routed through URDF mesh importer".into());
        }
        CadGeometry::RoundedPlate { x, y, z, radius, taper_deg, holes, slots } => {
            let sk = next_sketch();
            let r = radius.min(x * 0.46).min(y * 0.46).max(0.2);
            let tapered = taper_deg.abs() > 1e-4;
            let z_off = if tapered { -z * 0.5 } else { 0.0 };
            run(session, "sketch.create", json!({ "plane": "XY", "offset": z_off, "name": sk }))?;
            run(session, "sketch.rectangle.rounded", json!({ "p0": [-x * 0.5, -y * 0.5], "p1": [x * 0.5, y * 0.5], "radius": r }))?;
            draw_inner_cutouts(session, holes, slots)?;
            run(session, "sketch.finish", json!({}))?;
            let mut ext = json!({
                "sketch": sk,
                "distance": z,
                "direction": if tapered { "positive" } else { "symmetric" },
                "operation": "new",
                "body_name": name
            });
            if tapered {
                ext["taper"] = json!(format!("{taper_deg} deg"));
            }
            extrude_one(session, ext)?;
        }
        CadGeometry::ServoPocketCradle { pocket_x, pocket_y, wall, depth, rear_slot_y } => {
            let sk = next_sketch();
            let hx = pocket_x * 0.5;
            let hy = pocket_y * 0.5;
            let ox = hx + wall;
            let oy = hy + wall;
            let ch = (wall * 0.65).clamp(1.2, 2.8);
            run(session, "sketch.create", json!({ "plane": "XY", "name": sk }))?;
            if *rear_slot_y > 1.0 && *rear_slot_y < pocket_y - 2.0 {
                // Single closed 2D C-clamp polygon with 45° outer chamfers & open `-X` cable channel!
                // Zero 3D boolean cuts, instant B-rep extrusion, authentic snap-in 3D-printed cradle.
                let sy = rear_slot_y * 0.5;
                let pts = vec![
                    [-ox, sy],
                    [-ox, oy - ch],
                    [-ox + ch, oy],
                    [ox - ch, oy],
                    [ox, oy - ch],
                    [ox, -oy + ch],
                    [ox - ch, -oy],
                    [-ox + ch, -oy],
                    [-ox, -oy + ch],
                    [-ox, -sy],
                    [-hx, -sy],
                    [-hx, -hy],
                    [hx, -hy],
                    [hx, hy],
                    [-hx, hy],
                    [-hx, sy],
                ];
                run(session, "sketch.line", json!({ "points": pts, "closed": true, "connect": true, "infer": false }))?;
            } else {
                // Closed collar (outer rounded rectangle + inner rounded servo pocket).
                run(session, "sketch.rectangle.rounded", json!({ "p0": [-ox, -oy], "p1": [ox, oy], "radius": 2.8 }))?;
                run(session, "sketch.rectangle.rounded", json!({ "p0": [-hx, -hy], "p1": [hx, hy], "radius": 1.6 }))?;
            }
            run(session, "sketch.finish", json!({}))?;
            extrude_one(session, json!({ "sketch": sk, "distance": depth, "direction": "symmetric", "operation": "new", "body_name": name }))?;
        }
        CadGeometry::RibbedHeatsink { x, y, z, fin_depth, fins_per_side } => {
            // Single closed 2D corrugated polygon producing real CNC machined heatsink fins along both
            // ±Y flanks of an STS3250 actuator in ONE fast sketch extrude!
            let sk = next_sketch();
            let hx = x * 0.5;
            let hy = y * 0.5;
            let d = fin_depth.max(0.4);
            let n = (*fins_per_side).clamp(2, 10);
            let margin = 4.2;
            let span = (x - 2.0 * margin).max(4.0);
            let pitch = span / (n as f64);
            let tooth = pitch * 0.45;
            let mut pts: Vec<[f64; 2]> = Vec::with_capacity(4 + n * 8);
            // Front-right corner (+hx, -hy) -> along +Y flank (+hx, +hy) -> ribbed top (+hy) -> back -> ribbed bottom (-hy)
            pts.push([hx, -hy]);
            pts.push([hx, hy]);
            for i in 0..n {
                let x_hi = hx - margin - (i as f64) * pitch;
                let x_lo = x_hi - tooth;
                pts.push([x_hi, hy]);
                pts.push([x_hi, hy + d]);
                pts.push([x_lo, hy + d]);
                pts.push([x_lo, hy]);
            }
            pts.push([-hx, hy]);
            pts.push([-hx, -hy]);
            for i in 0..n {
                let x_lo = -hx + margin + (i as f64) * pitch;
                let x_hi = x_lo + tooth;
                pts.push([x_lo, -hy]);
                pts.push([x_lo, -hy - d]);
                pts.push([x_hi, -hy - d]);
                pts.push([x_hi, -hy]);
            }
            run(session, "sketch.create", json!({ "plane": "XY", "name": sk }))?;
            run(session, "sketch.line", json!({ "points": pts, "closed": true, "connect": true, "infer": false }))?;
            run(session, "sketch.finish", json!({}))?;
            extrude_one(session, json!({ "sketch": sk, "distance": z, "direction": "symmetric", "operation": "new", "body_name": name }))?;
        }
        CadGeometry::Disc { radius, thickness, holes, slots } => {
            let sk = next_sketch();
            run(session, "sketch.create", json!({ "plane": "XY", "name": sk }))?;
            run(session, "sketch.circle.center", json!({ "center": [0.0, 0.0], "radius": radius }))?;
            draw_inner_cutouts(session, holes, slots)?;
            run(session, "sketch.finish", json!({}))?;
            extrude_one(session, json!({ "sketch": sk, "distance": thickness, "direction": "symmetric", "operation": "new", "body_name": name }))?;
        }
        CadGeometry::TaperedArm { c2c, r_a, r_b, thickness, holes, slots } => {
            let sk = next_sketch();
            run(session, "sketch.create", json!({ "plane": "XY", "name": sk }))?;
            let dr = (r_a - r_b).abs();
            if *c2c <= dr + 0.5 {
                run(session, "sketch.circle.center", json!({ "center": [0.0, 0.0], "radius": r_a.max(*r_b) }))?;
            } else if dr < 0.05 {
                run(session, "sketch.slot.center_to_center", json!({ "p0": [0.0, 0.0], "p1": [c2c, 0.0], "width": r_a * 2.0 }))?;
            } else {
                let sin_a = (r_a - r_b) / c2c;
                let cos_a = (1.0 - sin_a * sin_a).max(1e-9).sqrt();
                let a_top = [r_a * sin_a, r_a * cos_a];
                let a_bot = [r_a * sin_a, -r_a * cos_a];
                let b_bot = [c2c + r_b * sin_a, -r_b * cos_a];
                let b_top = [c2c + r_b * sin_a, r_b * cos_a];
                run(session, "sketch.arc.center_point", json!({ "center": [0.0, 0.0], "start": a_top, "end": a_bot }))?;
                run(session, "sketch.line", json!({ "points": [a_bot, b_bot], "connect": true, "infer": false }))?;
                run(session, "sketch.arc.center_point", json!({ "center": [c2c, 0.0], "start": b_bot, "end": b_top }))?;
                run(session, "sketch.line", json!({ "points": [b_top, a_top], "connect": true, "infer": false }))?;
            }
            draw_inner_cutouts(session, holes, slots)?;
            run(session, "sketch.finish", json!({}))?;
            extrude_one(session, json!({ "sketch": sk, "distance": thickness, "direction": "symmetric", "operation": "new", "body_name": name }))?;
        }
        CadGeometry::LoftEllipses { sections, cavity_box } => {
            if sections.len() < 2 {
                return Err("LoftEllipses requires at least 2 cross-sections".into());
            }
            let mut sketch_names = Vec::with_capacity(sections.len());
            for sec in sections {
                let sk = next_sketch();
                run(session, "sketch.create", json!({ "plane": "XY", "offset": sec.z, "name": sk }))?;
                let rx = sec.rx.max(0.5);
                let mut ry = sec.ry.max(0.5);
                if (rx - ry).abs() < 0.08 {
                    ry = (ry - 0.08).max(0.4);
                }
                if rx >= ry {
                    run(
                        session,
                        "sketch.ellipse",
                        json!({ "center": [sec.cx, sec.cy], "major": [sec.cx + rx, sec.cy], "minor_radius": ry, "axes": false }),
                    )?;
                } else {
                    run(
                        session,
                        "sketch.ellipse",
                        json!({ "center": [sec.cx, sec.cy], "major": [sec.cx, sec.cy + ry], "minor_radius": rx, "axes": false }),
                    )?;
                }
                run(session, "sketch.finish", json!({}))?;
                sketch_names.push(sk);
            }
            let loft_sections: Vec<Value> = sketch_names.iter().map(|s| json!({ "sketch": s })).collect();
            run(session, "solid.loft", json!({ "sections": loft_sections, "operation": "new", "body_name": name }))?;
            if let Some((center, sz)) = cavity_box {
                run(
                    session,
                    "solid.box",
                    json!({
                        "length": sz[0],
                        "width": sz[1],
                        "height": sz[2],
                        "center": center,
                        "operation": "cut",
                        "targets": [name]
                    }),
                )?;
            }
        }
    }

    if *place != IDENTITY {
        run(session, "solid.move", json!({ "bodies": [name.clone()], "matrix": urdf::rows(place) }))?;
    }
    Ok(name)
}
