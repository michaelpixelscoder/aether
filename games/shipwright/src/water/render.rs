use crate::{fittings, harbor};
use aether_voxels::water::{Layer, Overlay};
pub(crate) use aether_voxels::water::{Sheet, depth};
use bevy::prelude::*;

pub(crate) fn spawn(
    chunk: harbor::Chunk,
    sheet: Sheet,
    commands: &mut Commands,
    parent: Entity,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    maps: &fittings::Maps,
    wireframe: bool,
) {
    for (layer, texture, alpha_mode) in sheet.layers(&maps.water) {
        if !wireframe
            && layer.spawn_surface(
                commands,
                parent,
                meshes,
                &texture,
                (harbor::Scenery, harbor::IslandMesh, chunk),
            )
        {
            continue;
        }
        let frame = layer.frame(0., Vec3::splat(100.));
        if frame.positions.is_empty() {
            continue;
        }
        let mut overlay = None;
        if wireframe && !matches!(layer, Layer::Mist(_)) {
            let wire = meshes.add(crate::wire(&frame));
            overlay = Some(wire.clone());
            commands.spawn((
                harbor::Scenery,
                harbor::IslandMesh,
                chunk,
                ChildOf(parent),
                crate::WireframeEntity,
                Mesh3d(wire),
                MeshMaterial3d(materials.add(crate::wire_material())),
            ));
        }
        commands.spawn((
            harbor::Scenery,
            harbor::IslandMesh,
            chunk,
            ChildOf(parent),
            bevy::camera::visibility::NoFrustumCulling,
            Overlay(overlay),
            layer,
            Mesh3d(meshes.add(frame.into_mesh())),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(texture),
                alpha_mode,
                unlit: true,
                cull_mode: None,
                ..default()
            })),
        ));
    }
}
pub(crate) fn animate(
    time: Res<Time>,
    scenes: Res<harbor::Scenes>,
    camera: Query<&Transform, With<crate::OrbitCamera>>,
    poses: Query<&Transform>,
    sim: Res<crate::rig::Simulation>,
    layers: Query<(&mut Layer, &Mesh3d, &ChildOf, &Overlay)>,
    meshes: ResMut<Assets<Mesh>>,
    mut last: Local<f32>,
) {
    if scenes.island {
        aether_voxels::water::update(
            time.elapsed_secs(),
            &mut last,
            camera,
            poses,
            layers,
            meshes,
            sim.wind,
            sim.gravity,
        );
    }
}
