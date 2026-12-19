//! Trigon's own document and looks.
//!
//! A `.trigon` file is a SolidCraft design (its bytes, untouched) together with Trigon's studio:
//! the materials, which part of the model each one is on, and the scenes (lighting, camera,
//! exposure, background) the design is rendered in. SolidCraft models; Trigon decides how the
//! model looks.
//!
//! The file is a small header, the studio as JSON, then the design:
//!
//! ```text
//! "TRIGON\0"      7 bytes
//! format          u16 little-endian (FORMAT)
//! studio length   u32 little-endian, then that many bytes of UTF-8 JSON
//! design length   u64 little-endian, then the .solidcraft bytes
//! ```

use serde::{Deserialize, Serialize};

pub mod animation;
pub mod material;
pub mod scene;

pub use animation::{Animation, Pose};
pub use material::{Material, Procedural};
pub use scene::{Background, Camera, CustomEnvironment, DepthOfField, Lighting, Scene};

const MAGIC: &[u8; 7] = b"TRIGON\0";
/// The format this Trigon writes, and the newest it reads.
pub const FORMAT: u16 = 1;
/// The studio's JSON is small (materials and scenes): more is a damaged file.
const MAX_STUDIO_BYTES: u32 = 16 << 20;
/// The largest design a document carries.
const MAX_DESIGN_BYTES: u64 = 2 << 30;

/// Why a document couldn't be read or written.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is cut short or its parts don't add up.
    Damaged(String),
    /// Written by a newer Trigon (its format number).
    Newer(u16),
    /// A material, assignment or scene that can't be (a name used twice, a value out of range).
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Damaged(why) => write!(f, "the Trigon document is damaged: {why}"),
            Error::Newer(v) => write!(f, "this document was made by a newer Trigon (format {v}); update Trigon to open it"),
            Error::Invalid(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Which part of the model a material is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Target {
    /// A whole body, by its name in the design.
    Body { body: String },
    /// One face of a body (its index in the body), over the body's material.
    Face { body: String, face: u32 },
}

/// A material on a part of the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    pub target: Target,
    /// The material's id.
    pub material: String,
}

/// Trigon's looks for a design: materials, where they are, and the scenes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Studio {
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
    #[serde(default)]
    pub scenes: Vec<Scene>,
    /// The scene shown and rendered (its name); the first when unset.
    #[serde(default)]
    pub active_scene: Option<String>,
    /// The units the design is shown in: `mm`, `cm`, `m` or `in` (mm when unset). Only how
    /// lengths are shown and typed; the design itself is always in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
}

/// The units a design can be shown in.
pub const UNITS: [&str; 4] = ["mm", "cm", "m", "in"];

impl Studio {
    /// Every material valid and named once, every assignment's material present, scene names
    /// unique.
    pub fn check(&self) -> Result<()> {
        let mut ids = std::collections::BTreeSet::new();
        for m in &self.materials {
            m.check()?;
            if !ids.insert(m.id.as_str()) {
                return Err(Error::Invalid(format!("two materials are called `{}`", m.id)));
            }
        }
        for a in &self.assignments {
            if !ids.contains(a.material.as_str()) {
                return Err(Error::Invalid(format!("an assignment uses the missing material `{}`", a.material)));
            }
        }
        if let Some(u) = &self.units
            && !UNITS.contains(&u.as_str())
        {
            return Err(Error::Invalid(format!("no unit `{u}`: it is mm, cm, m or in")));
        }
        let mut names = std::collections::BTreeSet::new();
        for s in &self.scenes {
            s.check()?;
            if !names.insert(s.name.as_str()) {
                return Err(Error::Invalid(format!("two scenes are called `{}`", s.name)));
            }
        }
        Ok(())
    }

    /// The material on a face: the face's own, else its body's (the last assignment of each
    /// wins), else, for a placed copy of a part, the part's face's, else the part's, else none.
    pub fn material_for(&self, body: &str, face: u32) -> Option<&Material> {
        let pick = |want: &dyn Fn(&Target) -> bool| self.assignments.iter().rev().find(|a| want(&a.target)).map(|a| a.material.as_str());
        let on = |body: &str| {
            pick(&|t| matches!(t, Target::Face { body: b, face: f } if b == body && *f == face))
                .or_else(|| pick(&|t| matches!(t, Target::Body { body: b } if b == body)))
        };
        let id = on(body).or_else(|| part_of_copy(body).and_then(on))?;
        self.materials.iter().find(|m| m.id == id)
    }

    /// Put a material on a part, in place of what was there.
    pub fn assign(&mut self, target: Target, material: &str) {
        self.assignments.retain(|a| a.target != target);
        self.assignments.push(Assignment { target, material: material.to_owned() });
    }

    /// Take a part back to the design's own look: a body loses its material and its faces'
    /// materials; a face loses its own.
    pub fn unassign(&mut self, target: &Target) {
        self.assignments.retain(|a| match (target, &a.target) {
            (Target::Body { body }, Target::Body { body: b } | Target::Face { body: b, .. }) => b != body,
            _ => a.target != *target,
        });
    }

    /// Make `material` one of the document's (by id; one already there is kept as it is), and
    /// return its id.
    pub fn adopt(&mut self, material: &Material) -> String {
        if !self.materials.iter().any(|m| m.id == material.id) {
            self.materials.push(material.clone());
        }
        material.id.clone()
    }

    /// The scene shown and rendered (the first when the active one is unset or gone), made (the
    /// default studio scene) if there is none.
    pub fn scene_mut(&mut self) -> &mut Scene {
        let named = self.active_scene.as_ref().and_then(|name| self.scenes.iter().position(|s| &s.name == name));
        let at = match named {
            Some(i) => i,
            // No active scene, or one that is gone: the first, as `scene` shows.
            None => {
                self.active_scene = None;
                if self.scenes.is_empty() {
                    self.scenes.push(Scene::default());
                }
                0
            }
        };
        &mut self.scenes[at]
    }

    /// The scene shown and rendered (the first when the active one is unset or gone).
    pub fn scene(&self) -> Option<&Scene> {
        match &self.active_scene {
            Some(name) => self.scenes.iter().find(|s| &s.name == name).or(self.scenes.first()),
            None => self.scenes.first(),
        }
    }
}

/// What a `.trigon` file holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    /// The SolidCraft design, byte for byte.
    pub design: Vec<u8>,
    pub studio: Studio,
}

/// The JSON part of the file: the studio with its format number.
#[derive(Serialize, Deserialize)]
struct Header {
    format: u16,
    #[serde(flatten)]
    studio: Studio,
}

impl Document {
    /// A design with no looks yet.
    pub fn new(design: Vec<u8>) -> Self {
        Document { design, studio: Studio::default() }
    }

    /// Whether `bytes` are a Trigon document (else, for instance, a plain SolidCraft design).
    pub fn is_trigon(bytes: &[u8]) -> bool {
        bytes.starts_with(MAGIC)
    }

    /// A `.trigon` file, or a plain design file opened as a document with no looks yet.
    pub fn open(bytes: &[u8]) -> Result<Self> {
        if Self::is_trigon(bytes) { Self::from_bytes(bytes) } else { Ok(Self::new(bytes.to_vec())) }
    }

    /// Read a `.trigon` file.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or_else(|| Error::Damaged("not a Trigon document".into()))?;
        let mut take = |n: usize, what: &str| -> Result<&[u8]> {
            if rest.len() < n {
                return Err(Error::Damaged(format!("it ends inside its {what}")));
            }
            let (head, tail) = rest.split_at(n);
            rest = tail;
            Ok(head)
        };
        let format = u16::from_le_bytes(take(2, "format")?.try_into().map_err(|_| Error::Damaged("format".into()))?);
        if format > FORMAT {
            return Err(Error::Newer(format));
        }
        let studio_len = u32::from_le_bytes(take(4, "studio length")?.try_into().map_err(|_| Error::Damaged("studio length".into()))?);
        if studio_len > MAX_STUDIO_BYTES {
            return Err(Error::Damaged("its studio is implausibly large".into()));
        }
        let json = take(studio_len as usize, "studio")?;
        let header: Header = serde_json::from_slice(json).map_err(|e| Error::Damaged(format!("its studio: {e}")))?;
        let design_len = u64::from_le_bytes(take(8, "design length")?.try_into().map_err(|_| Error::Damaged("design length".into()))?);
        if design_len > MAX_DESIGN_BYTES {
            return Err(Error::Damaged("its design is implausibly large".into()));
        }
        let design = take(usize::try_from(design_len).map_err(|_| Error::Damaged("design length".into()))?, "design")?.to_vec();
        if !rest.is_empty() {
            return Err(Error::Damaged("it has bytes after its design".into()));
        }
        header.studio.check()?;
        Ok(Document { design, studio: header.studio })
    }

    /// The `.trigon` file's bytes. A studio that doesn't check out isn't written.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.studio.check()?;
        let json = serde_json::to_vec(&Header { format: FORMAT, studio: self.studio.clone() }).map_err(|e| Error::Invalid(e.to_string()))?;
        let studio_len =
            u32::try_from(json.len()).ok().filter(|n| *n <= MAX_STUDIO_BYTES).ok_or_else(|| Error::Invalid("the studio is too large".into()))?;
        let design_len = u64::try_from(self.design.len())
            .ok()
            .filter(|n| *n <= MAX_DESIGN_BYTES)
            .ok_or_else(|| Error::Invalid("the design is too large".into()))?;
        let mut out = Vec::with_capacity(MAGIC.len() + 14 + json.len() + self.design.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT.to_le_bytes());
        out.extend_from_slice(&studio_len.to_le_bytes());
        out.extend_from_slice(&json);
        out.extend_from_slice(&design_len.to_le_bytes());
        out.extend_from_slice(&self.design);
        Ok(out)
    }
}

/// The part a placed copy is of: the design names the bodies of a part's second and later
/// placements `NAME (Occ:2)`, or `NAME (Sub:1/Occ:2)` deeper down (the occurrence path, each step
/// a name, `:` and a number), and a material put on the part by its name is meant for every copy.
/// `None` for any other name, brackets or not.
fn part_of_copy(body: &str) -> Option<&str> {
    let (part, path) = body.strip_suffix(')')?.rsplit_once(" (")?;
    let step = |s: &str| s.rsplit_once(':').is_some_and(|(name, n)| !name.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (!part.is_empty() && path.split('/').all(step)).then_some(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part placed more than once is one part: the copies the design names `NAME (Occ:2)` or
    /// `NAME (Sub:1/Occ:2)` wear what `NAME` wears, unless a copy is given its own.
    #[test]
    fn every_copy_of_a_part_wears_the_parts_material() {
        let lib = material::library();
        let mut s = Studio::default();
        let gold = s.adopt(&lib[9]);
        let red = s.adopt(&lib[11]);
        s.assign(Target::Body { body: "Plate".into() }, &gold);
        s.assign(Target::Face { body: "Plate".into(), face: 2 }, &red);
        let id = |body: &str, face: u32| s.material_for(body, face).map(|m| m.id.clone());
        assert_eq!(id("Plate (shin_r:1/shin_l.plate:2)", 0), Some(gold.clone()), "a nested copy");
        assert_eq!(id("Plate (Leg:2)", 0), Some(gold.clone()), "a copy one level down");
        assert_eq!(id("Plate (Leg:2)", 2), Some(red.clone()), "the part's face material too");
        s.assign(Target::Body { body: "Plate (Leg:2)".into() }, &red);
        assert_eq!(s.material_for("Plate (Leg:2)", 0).map(|m| m.id.clone()), Some(red.clone()), "a copy's own wins");
        assert_eq!(s.material_for("Plate (Leg:3)", 0).map(|m| m.id.clone()), Some(gold.clone()), "and stays its own");
        s.assign(Target::Body { body: "Lamp".into() }, &gold);
        assert_eq!(s.material_for("Lamp (big)", 0), None, "a name with brackets is not a copy");
        assert_eq!(s.material_for("Lamp (Leg:2) extra", 0), None);
        assert_eq!(s.material_for("Other (Leg:2)", 0), None, "a copy of a part with no material");
    }

    /// Clearing a body clears its faces too; clearing a face leaves its body's material.
    #[test]
    fn unassign_takes_a_part_back_to_the_designs_look() {
        let lib = material::library();
        let mut s = Studio::default();
        let gold = s.adopt(&lib[9]);
        let red = s.adopt(&lib[11]);
        assert_eq!(s.adopt(&lib[9]), gold);
        assert_eq!(s.materials.len(), 2, "adopting twice keeps one");
        let face = Target::Face { body: "A".into(), face: 3 };
        s.assign(Target::Body { body: "A".into() }, &gold);
        s.assign(face.clone(), &red);
        s.assign(Target::Body { body: "B".into() }, &red);
        s.unassign(&face);
        assert_eq!(s.material_for("A", 3).map(|m| m.id.as_str()), Some(gold.as_str()));
        s.assign(face, &red);
        s.unassign(&Target::Body { body: "A".into() });
        assert_eq!(s.material_for("A", 3), None, "the body and its faces are clear");
        assert_eq!(s.material_for("B", 0).map(|m| m.id.as_str()), Some(red.as_str()), "other bodies keep theirs");
    }

    /// Changing the lighting of a document with no scene makes the default one; a named
    /// active scene is the one changed.
    #[test]
    fn scene_mut_makes_or_finds_the_active_scene() {
        let mut s = Studio::default();
        s.scene_mut().lighting.preset = "sunset".into();
        assert_eq!(s.scenes.len(), 1);
        assert_eq!(s.scene().map(|x| x.lighting.preset.as_str()), Some("sunset"));
        s.scenes.push(Scene { name: "Night".into(), ..Scene::default() });
        s.active_scene = Some("Night".into());
        s.scene_mut().lighting.preset = "dark".into();
        assert_eq!(s.scenes[0].lighting.preset, "sunset");
        assert_eq!(s.scene().map(|x| x.lighting.preset.as_str()), Some("dark"));
        s.active_scene = Some("Gone".into());
        assert_eq!(s.scene().map(|x| x.name.as_str()), Some("Studio"), "a scene that is gone shows the first");
        s.scene_mut();
        assert_eq!(s.check(), Ok(()), "a missing active scene falls back without a clash");
    }

    fn studio() -> Studio {
        let mut s = Studio {
            materials: vec![material::library()[0].clone(), material::library()[1].clone()],
            scenes: vec![Scene::default()],
            ..Default::default()
        };
        let (a, b) = (s.materials[0].id.clone(), s.materials[1].id.clone());
        s.assign(Target::Body { body: "Body1".into() }, &a);
        s.assign(Target::Face { body: "Body1".into(), face: 3 }, &b);
        s
    }

    /// A document written and read back is the same document, its design byte for byte.
    #[test]
    fn a_document_round_trips_with_its_design_untouched() {
        let design: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let doc = Document { design: design.clone(), studio: studio() };
        let bytes = doc.to_bytes().unwrap_or_default();
        assert!(Document::is_trigon(&bytes));
        assert_eq!(Document::from_bytes(&bytes), Ok(doc));
        assert_eq!(Document::open(&bytes).map(|d| d.design), Ok(design));
    }

    /// A plain SolidCraft design opens as a document with no looks yet.
    #[test]
    fn a_plain_design_opens_with_no_looks() {
        let design = b"PK\x03\x04 a solidcraft design".to_vec();
        assert_eq!(Document::open(&design), Ok(Document::new(design)));
    }

    /// A newer format is refused by name, and a damaged file is an error, never a panic.
    #[test]
    fn newer_and_damaged_files_are_errors() {
        let bytes = Document { design: vec![1, 2, 3], studio: studio() }.to_bytes().unwrap_or_default();
        let mut newer = bytes.clone();
        newer[7..9].copy_from_slice(&(FORMAT + 1).to_le_bytes());
        assert_eq!(Document::from_bytes(&newer), Err(Error::Newer(FORMAT + 1)));
        for cut in [0, 5, 8, 12, 40, bytes.len() - 1] {
            assert!(matches!(Document::from_bytes(&bytes[..cut]), Err(Error::Damaged(_))), "cut at {cut}");
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(matches!(Document::from_bytes(&extra), Err(Error::Damaged(_))));
        let mut huge = bytes.clone();
        huge[9..13].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(Document::from_bytes(&huge), Err(Error::Damaged(_))));
        let mut bad_json = bytes;
        bad_json[13] = b'!';
        assert!(matches!(Document::from_bytes(&bad_json), Err(Error::Damaged(_))));
    }

    /// A face's own material shows over its body's; other faces show the body's; an unassigned
    /// body has none.
    #[test]
    fn a_faces_material_wins_over_its_bodys() {
        let s = studio();
        assert_eq!(s.material_for("Body1", 3).map(|m| m.id.as_str()), Some(s.materials[1].id.as_str()));
        assert_eq!(s.material_for("Body1", 0).map(|m| m.id.as_str()), Some(s.materials[0].id.as_str()));
        assert!(s.material_for("Body2", 0).is_none());
        let mut s = s;
        let first = s.materials[0].id.clone();
        s.assign(Target::Face { body: "Body1".into(), face: 3 }, &first);
        assert_eq!(s.assignments.len(), 2, "reassigning replaces");
        assert_eq!(s.material_for("Body1", 3).map(|m| m.id.as_str()), Some(first.as_str()));
    }

    /// A studio that doesn't check out is neither written nor read.
    #[test]
    fn an_invalid_studio_is_refused_both_ways() {
        let mut s = studio();
        s.assignments.push(Assignment { target: Target::Body { body: "Body2".into() }, material: "missing".into() });
        assert!(matches!(Document { design: vec![], studio: s }.to_bytes(), Err(Error::Invalid(_))));
        let mut s = studio();
        s.materials.push(s.materials[0].clone());
        assert!(matches!(s.check(), Err(Error::Invalid(_))));
        let mut s = studio();
        s.materials[0].roughness = f32::NAN;
        assert!(s.check().is_err());
    }
}
