//! Animations: a clip of frames rendered with the scene's look. The camera turns about the
//! model (a turntable) and, with an exploded view named, the parts move out to it and back.
//! Every frame's pose is a pure function of the frame number, so any frame renders alone.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The most frames a clip may have (a minute at 60 frames a second).
pub const MAX_FRAMES: u32 = 3600;

/// A clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub name: String,
    /// Frames in the clip, 1..=[`MAX_FRAMES`].
    pub frames: u32,
    /// Frames a second when played, 1..=120.
    pub fps: u32,
    /// How far the camera turns about the model's up axis over the clip, degrees (360: one
    /// turn that loops seamlessly; 0: a still camera).
    pub turn_degrees: f32,
    /// An exploded view of the design, by name: the parts move out to it over the first half
    /// and back over the second, so the clip loops.
    #[serde(default)]
    pub explode: Option<String>,
    /// Ease the explosion in and out (else it moves at a constant rate).
    #[serde(default = "yes")]
    pub ease: bool,
}

fn yes() -> bool {
    true
}

/// Where a frame is: the camera's turn and how far the parts are exploded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The camera's turn from its start, radians.
    pub turn: f64,
    /// 0: assembled; 1: as in the exploded view.
    pub explode: f64,
}

impl Animation {
    /// A one-turn turntable: three seconds at 24 frames a second.
    pub fn turntable() -> Self {
        Animation { name: "Turntable".into(), frames: 72, fps: 24, turn_degrees: 360.0, explode: None, ease: true }
    }

    /// A name, a frame count and a rate in range, a finite turn.
    pub fn check(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Invalid(format!("animation `{}`: {what}", self.name)));
        if self.name.is_empty() || self.name.len() > 256 {
            return bad("it needs a name of at most 256 characters");
        }
        if !(1..=MAX_FRAMES).contains(&self.frames) || !(1..=120).contains(&self.fps) {
            return bad(&format!("it needs 1..={MAX_FRAMES} frames at 1..=120 a second"));
        }
        if !self.turn_degrees.is_finite() || self.turn_degrees.abs() > 3600.0 {
            return bad("its turn must be finite, at most ten turns");
        }
        if self.explode.as_ref().is_some_and(|e| e.is_empty() || e.len() > 256) {
            return bad("its exploded view needs a name");
        }
        Ok(())
    }

    /// The clip's length, seconds.
    pub fn seconds(&self) -> f64 {
        f64::from(self.frames) / f64::from(self.fps.max(1))
    }

    /// The pose of `frame` (0-based; past the end, the last frame). Frames are spaced so a
    /// clip loops: the frame after the last would be the first again.
    pub fn pose(&self, frame: u32) -> Pose {
        let n = self.frames.max(1);
        let t = f64::from(frame.min(n - 1)) / f64::from(n);
        let turn = f64::from(self.turn_degrees).to_radians() * t;
        let explode = if self.explode.is_some() {
            // Out over the first half, back over the second.
            let s = 1.0 - (2.0 * t - 1.0).abs();
            if self.ease { s * s * (3.0 - 2.0 * s) } else { s }
        } else {
            0.0
        };
        Pose { turn, explode }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turntable turns evenly and loops: the frame after the last would be a whole turn on.
    #[test]
    fn a_turntable_turns_evenly_and_loops() {
        let a = Animation::turntable();
        assert_eq!(a.check(), Ok(()));
        assert_eq!(a.seconds(), 3.0);
        let step = a.pose(1).turn - a.pose(0).turn;
        assert!((step - std::f64::consts::TAU / 72.0).abs() < 1e-12);
        assert_eq!(a.pose(0), Pose { turn: 0.0, explode: 0.0 });
        assert!((a.pose(71).turn + step - std::f64::consts::TAU).abs() < 1e-12, "the next frame would be frame 0 again");
        assert_eq!(a.pose(500), a.pose(71), "past the end is the last frame");
    }

    /// An exploded clip goes out to the exploded view at the middle and back, smoothly.
    #[test]
    fn an_exploded_clip_goes_out_and_back() {
        let a = Animation { explode: Some("Exploded".into()), frames: 40, turn_degrees: 0.0, ..Animation::turntable() };
        assert_eq!(a.pose(0).explode, 0.0);
        assert_eq!(a.pose(20).explode, 1.0, "fully out at the middle");
        assert!((a.pose(10).explode - a.pose(30).explode).abs() < 1e-12, "the way back mirrors the way out");
        assert!(a.pose(1).explode < 1.0 / 20.0, "eased: slow to start");
        let linear = Animation { ease: false, ..a.clone() };
        assert!((linear.pose(10).explode - 0.5).abs() < 1e-12);
        assert_eq!(a.pose(5).turn, 0.0, "a still camera");
    }

    #[test]
    fn bad_clips_are_refused() {
        let a = Animation::turntable();
        for (what, bad) in [
            ("frames", Animation { frames: 0, ..a.clone() }),
            ("too many", Animation { frames: MAX_FRAMES + 1, ..a.clone() }),
            ("fps", Animation { fps: 0, ..a.clone() }),
            ("turn", Animation { turn_degrees: f32::NAN, ..a.clone() }),
            ("name", Animation { name: String::new(), ..a.clone() }),
            ("view", Animation { explode: Some(String::new()), ..a.clone() }),
        ] {
            assert!(bad.check().is_err(), "{what}");
        }
    }

    /// A clip saved without `ease` eases (the default).
    #[test]
    fn older_clips_ease() {
        let json = r#"{"name":"T","frames":10,"fps":24,"turn_degrees":90}"#;
        let a: Option<Animation> = serde_json::from_str(json).ok();
        assert_eq!(a.map(|a| (a.ease, a.explode)), Some((true, None)));
    }
}
