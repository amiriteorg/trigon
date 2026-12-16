//! A scene: how the design is lit and shown when rendered.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The light around the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lighting {
    /// A built-in lighting environment, by name (`studio`, and more as the renderer gains them).
    pub preset: String,
    /// Brightness multiplier (1: as designed).
    pub intensity: f32,
    /// Turn of the environment about the up axis, degrees.
    pub rotation_deg: f32,
}

/// What shows behind the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Background {
    /// The lighting environment itself.
    Environment,
    /// A flat colour (linear RGB 0..=1).
    Color { color: [f32; 3] },
    /// Nothing: a transparent PNG.
    Transparent,
}

/// A saved camera, in SolidCraft's terms (target, orbit angles, distance, field of view).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub target: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    /// Vertical field of view, radians (0: orthographic).
    pub fov: f64,
    /// Turn about the view direction, radians (cameras saved before it have none).
    #[serde(default)]
    pub roll: f64,
}

/// A photographic lens's depth of field: only what lies at the focus distance is sharp.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthOfField {
    /// The f-number: the focal length over the aperture's diameter (smaller, less in focus).
    pub f_stop: f64,
    /// How far in front of the camera things are sharp, mm; 0 is the camera's target.
    #[serde(default)]
    pub focus_mm: f64,
}

impl DepthOfField {
    /// The lens's radius, mm, for a vertical field of view `fov` on a full-frame (24 mm high)
    /// sensor: its focal length over twice the f-number. 0 for an orthographic view.
    pub fn aperture_radius(&self, fov: f64) -> f64 {
        if fov <= 0.0 || self.f_stop <= 0.0 {
            return 0.0;
        }
        let focal = 12.0 / (fov / 2.0).tan();
        focal / (2.0 * self.f_stop)
    }
}

/// A scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub lighting: Lighting,
    /// Photographic exposure, stops.
    #[serde(default)]
    pub exposure_ev: f32,
    pub background: Background,
    /// A soft shadow on the ground under the model (on unless switched off; scenes saved before
    /// it existed have it on).
    #[serde(default = "on")]
    pub ground_shadow: bool,
    /// `None`: the view at render time.
    #[serde(default)]
    pub camera: Option<Camera>,
    /// `None`: everything sharp.
    #[serde(default)]
    pub depth_of_field: Option<DepthOfField>,
    /// The scene's clip, rendered frame by frame with its look.
    #[serde(default)]
    pub animation: Option<crate::Animation>,
}

fn on() -> bool {
    true
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            name: "Studio".into(),
            lighting: Lighting { preset: "studio".into(), intensity: 1.0, rotation_deg: 0.0 },
            exposure_ev: 0.0,
            background: Background::Color { color: [0.84, 0.87, 0.91] },
            ground_shadow: true,
            camera: None,
            depth_of_field: None,
            animation: None,
        }
    }
}

impl Scene {
    /// A name, a preset, and finite values in range.
    pub fn check(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Invalid(format!("scene `{}`: {what}", self.name)));
        if self.name.is_empty() || self.name.len() > 256 || self.lighting.preset.is_empty() {
            return bad("it needs a name (at most 256 characters) and a lighting preset");
        }
        let l = &self.lighting;
        if !(l.intensity.is_finite() && (0.0..=1e4).contains(&l.intensity)) || !l.rotation_deg.is_finite() {
            return bad("its lighting's intensity must be in 0..=10000 and its rotation finite");
        }
        if !(self.exposure_ev.is_finite() && (-20.0..=20.0).contains(&self.exposure_ev)) {
            return bad("its exposure must be in -20..=20 stops");
        }
        if let Background::Color { color } = &self.background
            && !color.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c))
        {
            return bad("its background colour must be in 0..=1");
        }
        if let Some(c) = &self.camera {
            let finite = c.target.iter().all(|v| v.is_finite()) && [c.yaw, c.pitch, c.roll, c.distance, c.fov].iter().all(|v| v.is_finite());
            if !finite || c.distance <= 0.0 || !(0.0..3.0).contains(&c.fov) {
                return bad("its camera needs finite values, a positive distance and a field of view under 3 radians");
            }
        }
        if let Some(d) = &self.depth_of_field
            && !(d.f_stop.is_finite() && (0.5..=128.0).contains(&d.f_stop) && d.focus_mm.is_finite() && d.focus_mm >= 0.0)
        {
            return bad("its depth of field needs an f-stop in 0.5..=128 and a focus distance of 0 or more");
        }
        if let Some(a) = &self.animation {
            a.check()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scene saved before the ground shadow could be switched off opens with it on.
    #[test]
    fn an_older_scene_has_its_ground_shadow_on() -> std::result::Result<(), String> {
        let mut old = serde_json::to_value(Scene::default()).map_err(|e| e.to_string())?;
        old.as_object_mut().ok_or("a scene is an object")?.remove("ground_shadow");
        let scene: Scene = serde_json::from_value(old).map_err(|e| e.to_string())?;
        if scene.ground_shadow { Ok(()) } else { Err("an older scene opened with its ground shadow off".into()) }
    }

    /// A camera saved before roll existed opens level; a 50 mm lens (a 27° view) at f/2 is
    /// 12.5 mm across its radius; a depth of field out of range is refused.
    #[test]
    fn a_lens_has_its_aperture_and_old_cameras_open() -> std::result::Result<(), String> {
        let old = serde_json::json!({ "target": [0.0, 0.0, 0.0], "yaw": 0.5, "pitch": 0.2, "distance": 100.0, "fov": 0.6 });
        let cam: Camera = serde_json::from_value(old).map_err(|e| e.to_string())?;
        if cam.roll != 0.0 {
            return Err("an older camera opened rolled".into());
        }
        let fov = 2.0 * (12.0f64 / 50.0).atan();
        let r = DepthOfField { f_stop: 2.0, focus_mm: 0.0 }.aperture_radius(fov);
        if (r - 12.5).abs() > 1e-9 {
            return Err(format!("a 50 mm f/2 lens has a radius of {r} mm"));
        }
        if (DepthOfField { f_stop: 2.0, focus_mm: 0.0 }).aperture_radius(0.0) != 0.0 {
            return Err("an orthographic view has a lens".into());
        }
        let bad = Scene { depth_of_field: Some(DepthOfField { f_stop: 0.1, focus_mm: 0.0 }), ..Scene::default() };
        if bad.check().is_ok() { Err("an f/0.1 lens was taken".into()) } else { Ok(()) }
    }

    #[test]
    fn the_default_scene_checks_out_and_bad_values_are_refused() {
        assert_eq!(Scene::default().check(), Ok(()));
        let d = Scene::default();
        for (what, s) in [
            ("name", Scene { name: String::new(), ..d.clone() }),
            ("intensity", Scene { lighting: Lighting { intensity: -1.0, ..d.lighting.clone() }, ..d.clone() }),
            ("exposure", Scene { exposure_ev: f32::NAN, ..d.clone() }),
            ("background", Scene { background: Background::Color { color: [2.0, 0.0, 0.0] }, ..d.clone() }),
            ("camera", Scene { camera: Some(Camera { target: [0.0; 3], yaw: 0.0, pitch: 0.0, distance: 0.0, fov: 0.6, roll: 0.0 }), ..d.clone() }),
        ] {
            assert!(s.check().is_err(), "{what}");
        }
    }
}
