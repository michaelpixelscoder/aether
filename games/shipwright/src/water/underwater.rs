//! Camera immersion is evaluated in the island's local grid.
use super::{Water, render};
use crate::{Body, OrbitCamera, Selection, harbor};
pub(crate) use aether_voxels::immersion::Immersion;
use bevy::prelude::*;
pub(crate) fn update(
    mut commands: Commands,
    scenes: Res<harbor::Scenes>,
    sel: Res<Selection>,
    water: Res<Water>,
    bodies: Query<(&Body, &Transform)>,
    camera: Query<(Entity, &Transform), With<OrbitCamera>>,
    mut state: ResMut<Immersion>,
    time: Res<Time>,
) {
    let Ok((id, cam)) = camera.single() else {
        return;
    };
    let depth = if scenes.island
        && let Ok((body, pose)) = bodies.get(sel.island)
    {
        let eye = pose
            .compute_affine()
            .inverse()
            .transform_point3(cam.translation);
        render::depth(&body.world.blocks, &water, eye, time.elapsed_secs())
    } else {
        0.
    };
    state.update(&mut commands, id, depth);
}
