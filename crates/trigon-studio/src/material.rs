//! Trigon's materials: one physically based model covering what product renders need, plastics
//! and rubber, metals, car paint (a clearcoat over a base), glass and clear plastics
//! (transmission with refraction) and lit parts (emission), with an optional procedural texture
//! that needs no UV layout (it is computed from the position on the part).
//!
//! Colours are linear RGB in 0..=1.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// A procedural texture: computed from the point on the surface (model space, mm), so CAD parts
/// need no UV unwrapping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Procedural {
    /// Fine parallel scratches along an axis, as brushed or turned metal: the highlight
    /// stretches across them.
    Brushed {
        /// The direction of the brushing, model space.
        axis: [f32; 3],
        /// How far the roughness spreads across the strokes (0..=1).
        strength: f32,
    },
    /// Fractal noise varying colour and roughness: bead-blasted, cast or textured plastic.
    Noise {
        /// The size of the grain, mm.
        scale: f32,
        /// How much the colour varies (0..=1).
        color: f32,
        /// How much the roughness varies (0..=1).
        roughness: f32,
    },
}

/// A material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Stable id within the document (assignments refer to it).
    pub id: String,
    /// The name people see.
    pub name: String,
    /// Diffuse colour of a dielectric, or the reflection colour of a metal.
    pub base_color: [f32; 3],
    /// 0: plastic, paint, glass; 1: metal.
    pub metallic: f32,
    /// 0: mirror-smooth; 1: fully rough.
    pub roughness: f32,
    /// Index of refraction: the strength of a dielectric's reflection, and of glass's bending.
    pub ior: f32,
    /// A clear lacquer layer over the base (car paint, varnished wood): 0 none, 1 full.
    #[serde(default)]
    pub clearcoat: f32,
    #[serde(default)]
    pub clearcoat_roughness: f32,
    /// Light passing through and refracting (glass, clear plastics): 0 opaque, 1 fully clear.
    #[serde(default)]
    pub transmission: f32,
    /// Light the surface gives off, linear RGB, in multiples of the environment's brightness.
    #[serde(default)]
    pub emission: [f32; 3],
    #[serde(default)]
    pub texture: Option<Procedural>,
}

fn unit(v: f32) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}

impl Material {
    /// Every value finite and in its range.
    pub fn check(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Invalid(format!("material `{}`: {what}", self.id)));
        if self.id.is_empty() || self.id.len() > 128 || self.name.len() > 256 {
            return bad("its id must be 1..=128 characters and its name at most 256");
        }
        if !self.base_color.iter().all(|c| unit(*c)) {
            return bad("its colour must be in 0..=1");
        }
        for (v, what) in [
            (self.metallic, "metallic"),
            (self.roughness, "roughness"),
            (self.clearcoat, "clearcoat"),
            (self.clearcoat_roughness, "clearcoat roughness"),
            (self.transmission, "transmission"),
        ] {
            if !unit(v) {
                return bad(&format!("{what} must be in 0..=1"));
            }
        }
        if !(self.ior.is_finite() && (1.0..=3.0).contains(&self.ior)) {
            return bad("its index of refraction must be in 1..=3");
        }
        if !self.emission.iter().all(|e| e.is_finite() && (0.0..=1e4).contains(e)) {
            return bad("its emission must be in 0..=10000");
        }
        let texture_ok = match &self.texture {
            Some(Procedural::Brushed { axis, strength }) => {
                let len = axis.iter().map(|a| a * a).sum::<f32>().sqrt();
                len.is_finite() && len > 1e-6 && unit(*strength)
            }
            Some(Procedural::Noise { scale, color, roughness }) => {
                scale.is_finite() && (1e-3..=1e4).contains(scale) && unit(*color) && unit(*roughness)
            }
            None => true,
        };
        if !texture_ok {
            return bad("its texture needs a brushing direction, a grain of 0.001..=10000 mm and strengths in 0..=1");
        }
        Ok(())
    }

    fn base(id: &str, name: &str, base_color: [f32; 3], metallic: f32, roughness: f32) -> Self {
        Material {
            id: id.into(),
            name: name.into(),
            base_color,
            metallic,
            roughness,
            ior: 1.5,
            clearcoat: 0.0,
            clearcoat_roughness: 0.03,
            transmission: 0.0,
            emission: [0.0; 3],
            texture: None,
        }
    }
}

/// Trigon's built-in materials, in the order the library shows them. Values are typical measured
/// ones (metal reflectances in linear RGB, plastics' index 1.5, glass 1.52).
pub fn library() -> Vec<Material> {
    let m = Material::base;
    vec![
        m("plastic-white-gloss", "White plastic, gloss", [0.80, 0.80, 0.80], 0.0, 0.15),
        m("plastic-black-matte", "Black plastic, matte", [0.03, 0.03, 0.03], 0.0, 0.6),
        Material {
            texture: Some(Procedural::Noise { scale: 0.15, color: 0.04, roughness: 0.3 }),
            ..m("plastic-grey-textured", "Grey plastic, textured", [0.25, 0.25, 0.26], 0.0, 0.55)
        },
        m("rubber-black", "Black rubber", [0.02, 0.02, 0.02], 0.0, 0.85),
        m("aluminium-polished", "Aluminium, polished", [0.91, 0.92, 0.92], 1.0, 0.08),
        Material {
            texture: Some(Procedural::Brushed { axis: [1.0, 0.0, 0.0], strength: 0.6 }),
            ..m("aluminium-brushed", "Aluminium, brushed", [0.91, 0.92, 0.92], 1.0, 0.3)
        },
        Material {
            texture: Some(Procedural::Noise { scale: 0.05, color: 0.0, roughness: 0.25 }),
            ..m("aluminium-bead-blasted", "Aluminium, bead-blasted", [0.88, 0.89, 0.89], 1.0, 0.45)
        },
        m("steel-stainless", "Stainless steel", [0.67, 0.64, 0.60], 1.0, 0.2),
        m("chrome", "Chrome", [0.55, 0.56, 0.55], 1.0, 0.02),
        m("gold", "Gold", [1.0, 0.77, 0.34], 1.0, 0.12),
        m("copper", "Copper", [0.96, 0.64, 0.54], 1.0, 0.18),
        Material { clearcoat: 1.0, clearcoat_roughness: 0.02, ..m("paint-red-car", "Car paint, red", [0.50, 0.02, 0.02], 0.0, 0.4) },
        Material { transmission: 1.0, ior: 1.52, ..m("glass-clear", "Glass, clear", [1.0, 1.0, 1.0], 0.0, 0.0) },
        Material { transmission: 1.0, ior: 1.49, ..m("acrylic-frosted", "Acrylic, frosted", [0.95, 0.97, 1.0], 0.0, 0.35) },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every built-in material checks out and has its own id.
    #[test]
    fn the_library_is_valid_and_ids_are_unique() {
        let lib = library();
        assert!(lib.len() >= 12);
        let mut ids = std::collections::BTreeSet::new();
        for m in &lib {
            assert_eq!(m.check(), Ok(()), "{}", m.id);
            assert!(ids.insert(m.id.clone()), "{} twice", m.id);
        }
        // The kinds a product render needs are all there.
        assert!(lib.iter().any(|m| m.transmission > 0.0), "glass");
        assert!(lib.iter().any(|m| m.clearcoat > 0.0), "car paint");
        assert!(lib.iter().any(|m| m.metallic == 1.0 && m.texture.is_some()), "a textured metal");
    }

    /// Out-of-range and non-finite values are refused, each with what is wrong.
    #[test]
    fn values_out_of_range_are_refused() {
        let good = library()[0].clone();
        let cases: Vec<(&str, Material)> = vec![
            ("colour", Material { base_color: [1.5, 0.0, 0.0], ..good.clone() }),
            ("roughness", Material { roughness: -0.1, ..good.clone() }),
            ("transmission", Material { transmission: f32::NAN, ..good.clone() }),
            ("refraction", Material { ior: 0.5, ..good.clone() }),
            ("emission", Material { emission: [f32::INFINITY, 0.0, 0.0], ..good.clone() }),
            ("brushing", Material { texture: Some(Procedural::Brushed { axis: [0.0; 3], strength: 0.5 }), ..good.clone() }),
            ("noise", Material { texture: Some(Procedural::Noise { scale: 0.0, color: 0.1, roughness: 0.1 }), ..good.clone() }),
            ("id", Material { id: String::new(), ..good.clone() }),
        ];
        for (what, m) in cases {
            assert!(m.check().is_err(), "{what}");
        }
        assert_eq!(good.check(), Ok(()));
    }

    /// Materials saved before a field existed load with its default (no clearcoat, opaque).
    #[test]
    fn older_materials_without_the_newer_fields_still_load() {
        let old = r#"{"id":"p","name":"Plastic","base_color":[0.5,0.5,0.5],"metallic":0.0,"roughness":0.4,"ior":1.5}"#;
        let m: Material = serde_json::from_str(old).unwrap_or_else(|_| library()[1].clone());
        assert_eq!((m.id.as_str(), m.clearcoat, m.transmission, m.texture), ("p", 0.0, 0.0, None));
    }
}
