//! A design part of the way to an exploded view: each part moved along the line from where it
//! sits assembled to where the exploded view puts it (an animation's frames, a clip's).

use std::sync::Arc;

use cad_values::Vec3;
use solidcraft_geom::prelude::*;
use solidcraft_geom::{Aabb3, Mesh};
use solidcraft_render::ProductScene;

/// How far each part moves to reach the exploded view: the shift of its bounds' centre, by
/// part name (a part missing from either scene stays put).
pub fn explode_offsets(assembled: &ProductScene, exploded: &ProductScene) -> Vec<Vec3> {
    assembled
        .meshes
        .iter()
        .map(|a| {
            exploded
                .meshes
                .iter()
                .find(|e| e.name == a.name)
                .map_or(Vec3::ZERO, |e| e.mesh.as_ref().bounds().center() - a.mesh.as_ref().bounds().center())
        })
        .collect()
}

fn moved(mesh: &Mesh, by: Vec3) -> Mesh {
    let mut m = mesh.clone();
    for p in &mut m.positions {
        *p += by;
    }
    for edge in &mut m.edges {
        for p in edge {
            *p += by;
        }
    }
    m
}

/// The assembled scene with each part moved `explode` (0..=1) of the way to the exploded view.
pub fn posed(assembled: &ProductScene, offsets: &[Vec3], explode: f64) -> ProductScene {
    let mut scene = assembled.clone();
    if explode == 0.0 {
        return scene;
    }
    let mut bounds = Aabb3::EMPTY;
    for (mesh, offset) in scene.meshes.iter_mut().zip(offsets) {
        if *offset != Vec3::ZERO {
            mesh.mesh = Arc::new(moved(&mesh.mesh, *offset * explode));
        }
        bounds = bounds.union(&mesh.mesh.as_ref().bounds());
    }
    scene.bounds = bounds;
    scene
}
