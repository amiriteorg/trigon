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
    /// Concentric 3D wood growth rings with domain-warped grain and fine fibers.
    Wood {
        /// Ring spacing, mm.
        scale: f32,
        /// Earlywood-to-latewood tonal contrast (0..=1).
        contrast: f32,
        /// Grain turbulence / cathedral ring waviness (0..=1).
        ring_warp: f32,
        /// Subtle tactile grain normal relief (0..=1).
        bump: f32,
    },
    /// Natural stone: veined marble (`veins > 0.35`) or speckled granite/concrete/terrazzo.
    Stone {
        /// Vein or mineral crystal size, mm.
        scale: f32,
        /// Tonal contrast of veins or mineral flecks (0..=1).
        contrast: f32,
        /// 0..=0.35 crystalline speckle/aggregate; 0.35..=1.0 flowing mineral veining.
        veins: f32,
        /// Surface cleft / micro-relief normal bump (0..=1).
        bump: f32,
    },
    /// UV-free triplanar woven fabric (warp and weft yarns, plain or diagonal twill).
    Fabric {
        /// Thread pitch, mm.
        scale: f32,
        /// Yarn crown-to-crevice tonal contrast (0..=1).
        contrast: f32,
        /// 0..=0.5 plain over-under weave; 0.5..=1.0 diagonal twill weave.
        weave: f32,
        /// Yarn crown normal bump (0..=1).
        bump: f32,
    },
    /// 3D Voronoi cellular pebbled leather grain with smoother domes and matte creases.
    Leather {
        /// Pebble cell diameter, mm.
        scale: f32,
        /// Crease darkening and hide variation (0..=1).
        contrast: f32,
        /// Pebble definition and roughness separation (0..=1).
        pebble: f32,
        /// Pebble dome normal relief (0..=1).
        bump: f32,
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
            Some(
                Procedural::Wood { scale, contrast, ring_warp: a, bump }
                | Procedural::Stone { scale, contrast, veins: a, bump }
                | Procedural::Fabric { scale, contrast, weave: a, bump }
                | Procedural::Leather { scale, contrast, pebble: a, bump },
            ) => scale.is_finite() && (1e-3..=1e4).contains(scale) && unit(*contrast) && unit(*a) && unit(*bump),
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
/// The categories the app groups the library under, in the order it shows them.
pub const CATEGORIES: &[&str] = &["plastic", "metal", "glass", "wood", "stone", "fabric", "leather", "rubber", "paint", "ceramic", "light"];

/// A library material's category, from the first word of its id.
pub fn category_of(id: &str) -> &'static str {
    match id.split('-').next().unwrap_or("") {
        "plastic" => "plastic",
        "aluminium" | "steel" | "chrome" | "gold" | "copper" | "brass" | "bronze" | "titanium" | "iron" | "zinc" | "nickel" | "silver" => "metal",
        "glass" | "acrylic" | "polycarbonate" => "glass",
        "wood" | "bamboo" => "wood",
        "stone" | "marble" | "granite" | "concrete" | "slate" | "terrazzo" => "stone",
        "fabric" | "linen" | "cotton" | "denim" | "wool" | "canvas" => "fabric",
        "leather" | "suede" => "leather",
        "rubber" | "silicone" => "rubber",
        "paint" => "paint",
        "ceramic" | "porcelain" => "ceramic",
        "light" => "light",
        _ => "other",
    }
}

/// The built-in materials: what a product render needs, grouped by [`category_of`]. Colours
/// are linear RGB.
pub fn library() -> Vec<Material> {
    let m = Material::base;
    let noise = |scale: f32, color: f32, roughness: f32| Some(Procedural::Noise { scale, color, roughness });
    let brushed = |strength: f32| Some(Procedural::Brushed { axis: [1.0, 0.0, 0.0], strength });
    let wood = |scale: f32, contrast: f32, ring_warp: f32, bump: f32| Some(Procedural::Wood { scale, contrast, ring_warp, bump });
    let stone = |scale: f32, contrast: f32, veins: f32, bump: f32| Some(Procedural::Stone { scale, contrast, veins, bump });
    let fabric = |scale: f32, contrast: f32, weave: f32, bump: f32| Some(Procedural::Fabric { scale, contrast, weave, bump });
    let leather = |scale: f32, contrast: f32, pebble: f32, bump: f32| Some(Procedural::Leather { scale, contrast, pebble, bump });
    let glass =
        |id: &str, name: &str, tint: [f32; 3], roughness: f32, ior: f32| Material { transmission: 1.0, ior, ..m(id, name, tint, 0.0, roughness) };
    let car = |id: &str, name: &str, c: [f32; 3]| Material { clearcoat: 1.0, clearcoat_roughness: 0.02, ..m(id, name, c, 0.0, 0.4) };
    let light = |id: &str, name: &str, e: [f32; 3]| Material { emission: e, ..m(id, name, [1.0, 1.0, 1.0], 0.0, 0.5) };
    // Plastic colours: white, black, grey, red, blue, yellow, green, orange.
    let colours: [(&str, &str, [f32; 3]); 8] = [
        ("white", "White", [0.80, 0.80, 0.80]),
        ("black", "Black", [0.03, 0.03, 0.03]),
        ("grey", "Grey", [0.25, 0.25, 0.26]),
        ("red", "Red", [0.58, 0.012, 0.012]),
        ("blue", "Blue", [0.012, 0.10, 0.58]),
        ("yellow", "Yellow", [0.87, 0.58, 0.007]),
        ("green", "Green", [0.021, 0.30, 0.045]),
        ("orange", "Orange", [0.87, 0.155, 0.007]),
    ];
    let mut lib = vec![
        m("plastic-white-gloss", "White plastic, gloss", [0.80, 0.80, 0.80], 0.0, 0.15),
        m("plastic-black-matte", "Black plastic, matte", [0.03, 0.03, 0.03], 0.0, 0.6),
        Material { texture: noise(0.15, 0.04, 0.3), ..m("plastic-grey-textured", "Grey plastic, textured", [0.25, 0.25, 0.26], 0.0, 0.55) },
        m("rubber-black", "Black rubber", [0.02, 0.02, 0.02], 0.0, 0.85),
        m("aluminium-polished", "Aluminium, polished", [0.91, 0.92, 0.92], 1.0, 0.08),
        Material { texture: brushed(0.6), ..m("aluminium-brushed", "Aluminium, brushed", [0.91, 0.92, 0.92], 1.0, 0.3) },
        Material { texture: noise(0.05, 0.0, 0.25), ..m("aluminium-bead-blasted", "Aluminium, bead-blasted", [0.88, 0.89, 0.89], 1.0, 0.45) },
        m("steel-stainless", "Stainless steel", [0.67, 0.64, 0.60], 1.0, 0.2),
        m("chrome", "Chrome", [0.55, 0.56, 0.55], 1.0, 0.02),
        m("gold", "Gold", [1.0, 0.77, 0.34], 1.0, 0.12),
        m("copper", "Copper", [0.96, 0.64, 0.54], 1.0, 0.18),
        car("paint-red-car", "Car paint, red", [0.50, 0.02, 0.02]),
        glass("glass-clear", "Glass, clear", [1.0, 1.0, 1.0], 0.0, 1.52),
        glass("acrylic-frosted", "Acrylic, frosted", [0.95, 0.97, 1.0], 0.35, 1.49),
    ];
    // Plastics: each colour in gloss, matte and soft-touch (the ones above stay as they were).
    for (key, name, c) in colours {
        for (finish, finish_name, roughness, grain) in
            [("gloss", "gloss", 0.15, None), ("matte", "matte", 0.6, None), ("soft", "soft-touch", 0.75, noise(0.4, 0.02, 0.15))]
        {
            let id = format!("plastic-{key}-{finish}");
            if lib.iter().any(|l| l.id == id) {
                continue;
            }
            lib.push(Material { texture: grain, ..m(&id, &format!("{name} plastic, {finish_name}"), c, 0.0, roughness) });
        }
    }
    lib.extend([
        Material { transmission: 0.6, ..m("plastic-translucent-white", "Translucent plastic, white", [0.92, 0.92, 0.92], 0.0, 0.35) },
        Material { transmission: 0.6, ..m("plastic-translucent-smoke", "Translucent plastic, smoke", [0.45, 0.45, 0.48], 0.0, 0.3) },
        Material { transmission: 0.6, ..m("plastic-translucent-blue", "Translucent plastic, blue", [0.35, 0.55, 0.95], 0.0, 0.3) },
        // Metals.
        Material { texture: brushed(0.5), ..m("steel-brushed", "Steel, brushed", [0.62, 0.60, 0.58], 1.0, 0.3) },
        m("steel-gunmetal", "Gunmetal", [0.35, 0.36, 0.38], 1.0, 0.3),
        m("titanium", "Titanium", [0.62, 0.58, 0.53], 1.0, 0.25),
        m("brass", "Brass", [0.91, 0.78, 0.42], 1.0, 0.15),
        m("bronze", "Bronze", [0.71, 0.47, 0.29], 1.0, 0.25),
        Material { texture: noise(0.3, 0.05, 0.2), ..m("iron-cast", "Cast iron", [0.45, 0.44, 0.43], 1.0, 0.6) },
        Material { texture: noise(2.0, 0.06, 0.15), ..m("zinc-galvanised", "Galvanised zinc", [0.66, 0.67, 0.68], 1.0, 0.35) },
        m("nickel", "Nickel", [0.66, 0.61, 0.53], 1.0, 0.1),
        m("silver", "Silver", [0.97, 0.96, 0.91], 1.0, 0.08),
        m("aluminium-anodised-black", "Anodised aluminium, black", [0.04, 0.04, 0.045], 1.0, 0.35),
        m("aluminium-anodised-blue", "Anodised aluminium, blue", [0.12, 0.25, 0.65], 1.0, 0.3),
        m("aluminium-anodised-red", "Anodised aluminium, red", [0.60, 0.06, 0.06], 1.0, 0.3),
        m("aluminium-anodised-gold", "Anodised aluminium, gold", [0.85, 0.65, 0.25], 1.0, 0.3),
        m("aluminium-anodised-grey", "Anodised aluminium, space grey", [0.35, 0.36, 0.38], 1.0, 0.32),
        // Glass and clear plastics.
        glass("glass-frosted", "Glass, frosted", [1.0, 1.0, 1.0], 0.3, 1.52),
        glass("glass-tinted-blue", "Glass, blue tint", [0.70, 0.85, 1.0], 0.0, 1.52),
        glass("glass-tinted-green", "Glass, green tint", [0.75, 1.0, 0.80], 0.0, 1.52),
        glass("glass-smoke", "Glass, smoke", [0.55, 0.55, 0.58], 0.0, 1.52),
        glass("glass-amber", "Glass, amber", [1.0, 0.70, 0.35], 0.0, 1.52),
        glass("polycarbonate-clear", "Polycarbonate, clear", [1.0, 1.0, 1.0], 0.02, 1.585),
        // Rubber and silicone.
        m("rubber-grey", "Grey rubber", [0.12, 0.12, 0.12], 0.0, 0.85),
        m("silicone-red", "Silicone, red", [0.45, 0.03, 0.03], 0.0, 0.6),
        m("silicone-blue", "Silicone, blue", [0.03, 0.12, 0.45], 0.0, 0.6),
        Material { transmission: 0.5, ..m("silicone-clear", "Silicone, clear", [0.95, 0.95, 0.95], 0.0, 0.5) },
        // Paint.
        car("paint-blue-car", "Car paint, blue", [0.02, 0.08, 0.45]),
        car("paint-black-car", "Car paint, black", [0.01, 0.01, 0.01]),
        car("paint-white-car", "Car paint, white", [0.75, 0.75, 0.75]),
        Material { metallic: 0.6, ..car("paint-silver-metallic", "Car paint, silver metallic", [0.60, 0.61, 0.62]) },
        m("paint-black-matte", "Paint, matte black", [0.02, 0.02, 0.02], 0.0, 0.7),
        Material { clearcoat: 0.6, ..m("paint-yellow-gloss", "Paint, yellow gloss", [0.87, 0.58, 0.007], 0.0, 0.25) },
        Material { clearcoat: 0.6, ..m("paint-green-gloss", "Paint, green gloss", [0.021, 0.30, 0.045], 0.0, 0.25) },
        // Ceramics.
        Material { clearcoat: 0.5, ..m("ceramic-white-glazed", "Ceramic, white glazed", [0.80, 0.80, 0.80], 0.0, 0.05) },
        m("porcelain", "Porcelain", [0.85, 0.84, 0.80], 0.0, 0.1),
        m("ceramic-grey-matte", "Ceramic, grey matte", [0.35, 0.35, 0.35], 0.0, 0.7),
        Material { texture: noise(0.5, 0.05, 0.1), ..m("ceramic-terracotta", "Terracotta", [0.55, 0.20, 0.10], 0.0, 0.8) },
        // Wood.
        Material {
            clearcoat: 0.15,
            clearcoat_roughness: 0.25,
            texture: wood(3.6, 0.52, 0.60, 0.35),
            ..m("wood-oak", "Oak, natural", [0.44, 0.28, 0.14], 0.0, 0.55)
        },
        Material {
            clearcoat: 0.28,
            clearcoat_roughness: 0.18,
            texture: wood(4.2, 0.58, 0.72, 0.30),
            ..m("wood-walnut", "Walnut, oiled", [0.18, 0.09, 0.045], 0.0, 0.48)
        },
        Material {
            clearcoat: 0.32,
            clearcoat_roughness: 0.15,
            texture: wood(3.0, 0.36, 0.48, 0.20),
            ..m("wood-maple", "Maple, clear", [0.68, 0.52, 0.32], 0.0, 0.42)
        },
        Material {
            clearcoat: 0.85,
            clearcoat_roughness: 0.04,
            texture: wood(3.8, 0.48, 0.65, 0.22),
            ..m("wood-cherry", "Cherry, varnished", [0.34, 0.11, 0.045], 0.0, 0.38)
        },
        Material {
            clearcoat: 0.12,
            clearcoat_roughness: 0.28,
            texture: wood(2.4, 0.42, 0.40, 0.25),
            ..m("wood-ebony", "Ebony, satin", [0.055, 0.042, 0.036], 0.0, 0.44)
        },
        Material {
            clearcoat: 0.22,
            clearcoat_roughness: 0.20,
            texture: wood(1.8, 0.32, 0.18, 0.22),
            ..m("wood-bamboo", "Bamboo", [0.62, 0.47, 0.22], 0.0, 0.46)
        },
        // Stone.
        Material {
            clearcoat: 0.42,
            clearcoat_roughness: 0.05,
            texture: stone(14.0, 0.68, 0.88, 0.10),
            ..m("stone-marble-white", "Marble, Carrara", [0.84, 0.83, 0.81], 0.0, 0.14)
        },
        Material {
            clearcoat: 0.50,
            clearcoat_roughness: 0.04,
            texture: stone(15.0, 0.75, 0.90, 0.10),
            ..m("stone-marble-black", "Marble, Nero", [0.035, 0.035, 0.040], 0.0, 0.12)
        },
        Material { texture: stone(1.4, 0.65, 0.10, 0.30), ..m("stone-granite", "Granite, speckled", [0.36, 0.35, 0.34], 0.0, 0.32) },
        Material { texture: stone(3.2, 0.36, 0.08, 0.55), ..m("stone-concrete", "Concrete, architectural", [0.46, 0.45, 0.43], 0.0, 0.82) },
        Material { texture: stone(4.5, 0.40, 0.22, 0.65), ..m("stone-slate", "Slate, dark", [0.11, 0.12, 0.14], 0.0, 0.64) },
        Material {
            clearcoat: 0.18,
            clearcoat_roughness: 0.16,
            texture: stone(2.4, 0.72, 0.05, 0.18),
            ..m("stone-terrazzo", "Terrazzo, warm", [0.76, 0.72, 0.65], 0.0, 0.26)
        },
        // Fabric.
        Material { texture: fabric(0.65, 0.44, 0.20, 0.58), ..m("fabric-linen", "Linen, natural", [0.68, 0.62, 0.52], 0.0, 0.88) },
        Material { texture: fabric(0.55, 0.40, 0.20, 0.55), ..m("fabric-cotton-charcoal", "Cotton, charcoal", [0.11, 0.12, 0.13], 0.0, 0.86) },
        Material { texture: fabric(0.60, 0.50, 0.80, 0.58), ..m("fabric-denim", "Denim, indigo", [0.07, 0.14, 0.29], 0.0, 0.84) },
        Material { texture: fabric(0.90, 0.36, 0.15, 0.68), ..m("fabric-wool-grey", "Wool felt, grey", [0.34, 0.34, 0.35], 0.0, 0.94) },
        Material { texture: fabric(0.72, 0.46, 0.30, 0.62), ..m("fabric-canvas-olive", "Canvas, olive", [0.19, 0.23, 0.12], 0.0, 0.88) },
        Material { texture: fabric(0.95, 0.48, 0.75, 0.65), ..m("fabric-knit-red", "Knit, crimson", [0.42, 0.035, 0.045], 0.0, 0.86) },
        // Leather.
        Material { texture: leather(0.85, 0.42, 0.72, 0.58), ..m("leather-saddle", "Leather, saddle brown", [0.30, 0.12, 0.045], 0.0, 0.42) },
        Material { texture: leather(0.78, 0.42, 0.78, 0.62), ..m("leather-black", "Leather, black pebbled", [0.032, 0.032, 0.035], 0.0, 0.38) },
        Material { texture: leather(0.90, 0.38, 0.66, 0.50), ..m("leather-tan", "Leather, natural tan", [0.52, 0.30, 0.14], 0.0, 0.45) },
        Material {
            clearcoat: 0.22,
            clearcoat_roughness: 0.20,
            texture: leather(0.82, 0.42, 0.74, 0.55),
            ..m("leather-burgundy", "Leather, oxblood", [0.18, 0.025, 0.030], 0.0, 0.32)
        },
        Material { texture: leather(0.40, 0.30, 0.38, 0.40), ..m("leather-suede", "Suede, charcoal", [0.13, 0.125, 0.12], 0.0, 0.88) },
        // Lights.
        light("light-white", "Light, white", [5.0, 5.0, 5.0]),
        light("light-warm", "Light, warm", [5.0, 3.6, 2.0]),
        light("light-red", "Light, red", [5.0, 0.2, 0.2]),
        light("light-blue", "Light, blue", [0.4, 1.2, 5.0]),
        light("light-green", "Light, green", [0.3, 5.0, 0.6]),
    ]);
    lib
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

    /// A library to choose from as Fusion's or KeyShot's: every kind a product needs, each in
    /// several finishes and colours, every one valid, under one of the categories the app
    /// shows (its id's first word).
    #[test]
    fn the_library_covers_what_products_are_made_of() {
        let lib = library();
        assert!(lib.len() >= 60, "only {} materials", lib.len());
        for category in CATEGORIES {
            let n = lib.iter().filter(|m| category_of(&m.id) == *category).count();
            assert!(n >= 3, "{category}: {n}");
        }
        assert!(lib.iter().all(|m| CATEGORIES.contains(&category_of(&m.id))), "a material outside the categories");
        assert!(lib.iter().filter(|m| m.transmission > 0.0 && m.base_color != [1.0; 3]).count() >= 3, "tinted glass");
        assert!(lib.iter().filter(|m| m.metallic == 1.0).count() >= 15, "metals");
        assert!(lib.iter().any(|m| m.emission.iter().any(|e| *e > 0.0)), "lights");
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
            ("wood", Material { texture: Some(Procedural::Wood { scale: -1.0, contrast: 0.5, ring_warp: 0.5, bump: 0.2 }), ..good.clone() }),
            ("stone", Material { texture: Some(Procedural::Stone { scale: 4.0, contrast: 1.5, veins: 0.5, bump: 0.2 }), ..good.clone() }),
            ("fabric", Material { texture: Some(Procedural::Fabric { scale: 1.5, contrast: 0.5, weave: f32::NAN, bump: 0.5 }), ..good.clone() }),
            ("leather", Material { texture: Some(Procedural::Leather { scale: 2.0, contrast: 0.5, pebble: 0.5, bump: -0.1 }), ..good.clone() }),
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
