use super::*;
use aether_flexible::{FlexibleGraph, FlexibleNode, SolverConfig, build_rope};

const LINKS: usize = 8;
#[derive(Component)]
pub(super) struct Swing {
    graph: FlexibleGraph,
    links: Vec<Entity>,
    phase: f32,
}
impl Swing {
    pub(super) fn hits(&self, feet: Vec3) -> bool {
        let delta = self.graph.nodes[LINKS].position - feet;
        Vec3::new(delta.x, delta.y - delta.y.clamp(0.35, 1.65), delta.z).length() < 1.19
    }
}
fn rope(p: Vec3, side: f32) -> FlexibleGraph {
    let mut graph = FlexibleGraph::default();
    let end = p + Vec3::new(side * 3.6, -5.4, 0.);
    build_rope(&mut graph, p, end, LINKS, 0.3, 1e-7);
    graph.nodes[0] = FlexibleNode::fixed(p);
    graph.nodes[LINKS] = FlexibleNode::dynamic(end, 1.6);
    graph
}
pub(super) fn spawn(
    cmd: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
) {
    let cube = meshes.add(Cuboid::default());
    let wood = materials.add(StandardMaterial {
        base_color_texture: Some(
            assets.load("voxel_materials/wooden_plank/textures/walnut/base_color.png"),
        ),
        ..default()
    });
    let brass = materials.add(Color::srgb_u8(240, 166, 59));
    let cord = materials.add(Color::srgb_u8(223, 169, 100));
    let mut cells = std::collections::HashMap::new();
    for x in -2..=2 {
        for y in -2..=2 {
            for z in -2..=2 {
                if x * x + y * y + z * z <= 7 {
                    cells.insert(IVec3::new(x, y, z), aether_voxels::BlockKind::Stone.into());
                }
            }
        }
    }
    let mut faces = aether_voxels::terrain::surfaces(&cells, false).faces;
    // Brass hazard band around the equator, retaining the stone relief.
    for (p, c) in faces
        .positions
        .chunks_exact(4)
        .zip(faces.colors.chunks_exact_mut(4))
    {
        if p.iter().all(|v| v[1].abs() <= 0.5) {
            c.fill([3.2, 1.25, 0.12, 1.]);
        }
    }
    let rock = meshes.add(aether_voxels::terrain::textured(faces));
    let mat = materials.add(aether_voxels::terrain::atlas(assets));
    for (i, d) in [24., 64., 103., 149., 193., 229.].into_iter().enumerate() {
        let anchor = sample_route(d).0 + Vec3::Y * 8.;
        for side in [-1., 1.] {
            let post = anchor + Vec3::X * side * 5.;
            for (p, s, m) in [
                (post - Vec3::Y * 3.75, Vec3::new(0.6, 8., 0.6), &wood),
                (post, Vec3::splat(0.86), &brass),
                (post - Vec3::Y * 6.8, Vec3::new(0.8, 0.35, 0.8), &brass),
            ] {
                cmd.spawn((
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(m.clone()),
                    Transform::from_translation(p).with_scale(s),
                ));
            }
        }
        cmd.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(wood.clone()),
            Transform::from_translation(anchor).with_scale(Vec3::new(11.8, 0.6, 0.6)),
        ));
        let links = (0..LINKS)
            .map(|_| {
                cmd.spawn((Mesh3d(cube.clone()), MeshMaterial3d(cord.clone())))
                    .id()
            })
            .collect();
        let graph = rope(anchor, if i % 2 == 0 { 1. } else { -1. });
        cmd.spawn((
            Swing {
                graph,
                links,
                phase: i as f32 * 2.7,
            },
            Mesh3d(rock.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_scale(Vec3::splat(0.36)),
        ));
    }
}
pub(super) fn swing(
    mut weights: Query<(&mut Swing, &mut Transform)>,
    mut cords: Query<&mut Transform, Without<Swing>>,
    time: Res<Time>,
    mut remainder: Local<f32>,
) {
    const STEP: f32 = 1. / 60.;
    *remainder += time.delta_secs();
    let steps = (*remainder / STEP) as usize;
    *remainder -= steps as f32 * STEP;
    for (mut s, mut weight) in &mut weights {
        for _ in 0..steps {
            s.phase += STEP * 1.6;
            let force = Vec3::new(2.6 * s.phase.sin(), -17., 0.);
            s.graph.step(
                STEP,
                &[force; LINKS + 1],
                SolverConfig {
                    substeps: 2,
                    iterations: 6,
                    damping: 0.003,
                },
            );
        }
        for (pair, id) in s.graph.nodes.windows(2).zip(&s.links) {
            let (a, b) = (pair[0].position, pair[1].position);
            let mut t = cords.get_mut(*id).unwrap();
            t.translation = (a + b) * 0.5;
            t.rotation = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::NEG_Y));
            t.scale = Vec3::new(0.13, (a - b).length() + 0.02, 0.13);
        }
        weight.translation = s.graph.nodes[LINKS].position;
        weight.rotation = Quat::from_rotation_arc(
            Vec3::Y,
            (s.graph.nodes[LINKS - 1].position - weight.translation).normalize_or(Vec3::Y),
        );
    }
}

#[test]
fn boulder_swings_through_the_lane_without_detaching() {
    let anchor = Vec3::Y * 8.;
    let mut swing = Swing {
        graph: rope(anchor, 1.),
        links: vec![],
        phase: 0.,
    };
    assert!(!swing.hits(Vec3::Y * GROUND_Y));
    let mut hit = false;
    for _ in 0..120 {
        swing.graph.step(
            1. / 60.,
            &[Vec3::NEG_Y * 17.; LINKS + 1],
            SolverConfig {
                substeps: 2,
                iterations: 6,
                damping: 0.003,
            },
        );
        hit |= swing.hits(Vec3::Y * GROUND_Y);
    }
    assert!(hit);
    assert_eq!(swing.graph.nodes[0].position, anchor);
    assert!(swing.graph.nodes[LINKS].position.x < 0.);
}
