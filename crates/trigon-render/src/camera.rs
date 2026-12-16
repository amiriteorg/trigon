//! A scene's saved camera (`trigon_studio::Camera`) as the renderer's, and back.

use cad_values::Vec3;

/// The renderer's camera for a scene's saved one.
pub fn engine(c: &trigon_studio::Camera) -> solidcraft_viewport::Camera {
    solidcraft_viewport::Camera {
        target: Vec3::new(c.target[0], c.target[1], c.target[2]),
        yaw: c.yaw,
        pitch: c.pitch,
        roll: c.roll,
        distance: c.distance,
        fov: c.fov,
        ..Default::default()
    }
}

/// A camera to save with a scene, looking as `c` does.
pub fn saved(c: &solidcraft_viewport::Camera) -> trigon_studio::Camera {
    trigon_studio::Camera { target: [c.target.x, c.target.y, c.target.z], yaw: c.yaw, pitch: c.pitch, roll: c.roll, distance: c.distance, fov: c.fov }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved and read back, a camera looks the same way from the same place.
    #[test]
    fn a_camera_round_trips() -> Result<(), String> {
        let c = solidcraft_viewport::Camera {
            target: Vec3::new(1.0, -2.0, 3.0),
            yaw: 0.7,
            pitch: -0.3,
            roll: 0.2,
            distance: 250.0,
            fov: 0.5,
            ..Default::default()
        };
        let back = engine(&saved(&c));
        let close = |a: Vec3, b: Vec3| [a.x - b.x, a.y - b.y, a.z - b.z].iter().all(|d| d.abs() < 1e-9);
        let (r0, u0, b0) = c.basis();
        let (r1, u1, b1) = back.basis();
        if close(c.eye(), back.eye()) && close(r0, r1) && close(u0, u1) && close(b0, b1) && back.fov == c.fov {
            Ok(())
        } else {
            Err(format!("{c:?} came back as {back:?}"))
        }
    }
}
