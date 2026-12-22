use aether_voxels::{
    Block,
    BlockKind::*,
    surface::GrainAxis,
    terrain,
    wind::{Bend, Wind},
};
type Land = HashMap<IVec3, Block>;
use super::*;
use aether_voxels::{greedy_mesh, surface::SurfaceBatch};
use std::collections::HashMap;
pub(super) type Cells = HashMap<IVec3, u32>;

fn hash(x: i32, z: i32) -> usize {
    let v = (x as u32).wrapping_mul(2654435761) ^ (z as u32).wrapping_mul(2246822519);
    (v ^ (v >> 16)).wrapping_mul(3266489917) as usize
}
pub(super) fn mesh(cells: &Cells) -> Mesh {
    let mut batch = SurfaceBatch::default();
    for part in greedy_mesh(cells, |_| true) {
        let base = batch.positions.len() as u32;
        let [_, r, g, b] = part.material.to_be_bytes();
        let c = Color::srgb_u8(r, g, b).to_linear().to_f32_array();
        batch.colors.extend(vec![c; part.positions.len()]);
        batch.positions.extend(part.positions);
        batch.normals.extend(part.normals);
        batch.uvs.extend(part.uvs);
        batch
            .indices
            .extend(part.indices.into_iter().map(|i| i + base));
    }
    batch.into_mesh()
}
fn plant(data: &str) -> Land {
    let (_, blocks, _): (String, Vec<([i32; 3], u8, u8)>, serde_json::Value) =
        serde_json::from_str(data).unwrap();
    blocks
        .into_iter()
        .map(|(p, id, axis)| {
            (
                IVec3::from_array(p),
                Block {
                    kind: match id {
                        8 => Trunk,
                        21 => Oak,
                        22 => Fir,
                        23 => Bush,
                        _ => unreachable!(),
                    },
                    axis: [GrainAxis::X, GrainAxis::Y, GrainAxis::Z][axis as usize],
                },
            )
        })
        .collect()
}
#[derive(Component)]
pub(super) struct Crown;
pub(super) fn sway(
    time: Res<Time>,
    wind: Res<Wind>,
    mut crowns: Query<&mut Transform, With<Crown>>,
) {
    for mut t in &mut crowns {
        let phase = t.translation.x * 0.52 + t.translation.z * 0.27;
        t.rotation = Quat::from_rotation_z(
            wind.0 * 0.005 * (0.6 + (time.elapsed_secs() * 2.2 + phase).sin()),
        );
    }
}
const MOSS: [u32; 5] = [0x6a962b, 0x93af3e, 0x799533, 0x587a2a, 0x94b748];
fn island(start: i32, end: i32, index: usize) -> Land {
    let mut cells = Land::new();
    for d in start..=end {
        let center = sample_route(d as f32).0.x.round() as i32;
        let edge = (end - d).min(d - start);
        let width =
            4 + (edge / 3).min(if index % 2 == 0 { 3 } else { 1 }) + (hash(d, 3) % 2) as i32;
        for x in -width..=width {
            let n = hash(x, d);
            let top = if x.abs() >= 7 {
                ((n % 3) as i32).min(edge)
            } else {
                0
            };
            let depth = 2 + ((width - x.abs()) * 2).min(edge + 1) + (n % 4) as i32;
            for y in -depth..=top {
                let kind = if y < top - 1 {
                    Stone
                } else if y < top {
                    Dirt
                } else if x.abs() <= 2 || x.abs() == 3 && n % 3 != 0 {
                    match index {
                        2 | 5 => StoneWall,
                        1 | 4 => BrickWall,
                        _ => Path,
                    }
                } else {
                    Grass
                };
                cells.insert(IVec3::new(x + center, y, -d), kind.into());
            }
        }
    }
    cells
}
#[derive(Component)]
pub(super) struct Gem;
#[derive(Component)]
pub(super) struct Score(usize);
pub(super) fn spawn(
    cmd: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
) {
    let mat = materials.add(StandardMaterial {
        perceptual_roughness: 0.93,
        ..default()
    });
    let atlas = materials.add(terrain::atlas(assets));
    let plants = [
        include_str!("../../../../library/code/oak.json"),
        include_str!("../../../../library/code/fir.json"),
        include_str!("../../../../library/code/bush.json"),
    ]
    .map(|s| {
        let parts = terrain::surfaces(&plant(s), false);
        [parts.faces, parts.foliage]
            .map(|b| (!b.positions.is_empty()).then(|| meshes.add(terrain::textured(b))))
    });
    let plant_at = |cmd: &mut Commands, kind: usize, p: Vec3, size: f32| {
        for (i, m) in plants[kind].iter().enumerate() {
            if let Some(m) = m {
                let mut entity = cmd.spawn((
                    Mesh3d(m.clone()),
                    MeshMaterial3d(atlas.clone()),
                    Transform::from_translation(p).with_scale(Vec3::splat(size)),
                ));
                if i == 1 {
                    entity.insert(Crown);
                }
            }
        }
    };
    for (i, (a, b)) in ISLAND_SPANS.into_iter().enumerate() {
        let cells = island(a as i32, b as i32, i);
        cmd.spawn((
            Mesh3d(meshes.add(terrain::textured(terrain::surfaces(&cells, false).faces))),
            MeshMaterial3d(atlas.clone()),
        ));
        // Inset paving chips, grass blades and alpine flowers, batched per island.
        let mut detail = SurfaceBatch::default();
        for d in a as i32..=b as i32 {
            let center = sample_route(d as f32).0.round();
            for x in -4i32..=4 {
                for k in 0..4 {
                    let n = hash(x * 7 + k, d);
                    let p = center
                        + Vec3::new(
                            x as f32 + (n % 71) as f32 / 100. - 0.42,
                            0.505,
                            ((n / 71) % 74) as f32 / 100. - 0.38,
                        );
                    let (u, v, col) = if x.abs() >= 3 && n % 3 != 0 {
                        let h = 0.1 + (n % 17) as f32 * 0.012;
                        (
                            Vec3::X * 0.09,
                            Vec3::Y * h + Vec3::X * 0.04,
                            if n % 23 == 0 {
                                0xffcd48
                            } else if n % 31 == 0 {
                                0xfff3cf
                            } else {
                                MOSS[n % 5]
                            },
                        )
                    } else {
                        (
                            Vec3::Z * 0.09,
                            Vec3::X * (0.09 + (n % 16) as f32 * 0.01),
                            [0x967354, 0xe3c595, 0xba9469, 0xc0ad8e][n % 4],
                        )
                    };
                    let [_, r, g, b] = col.to_be_bytes();
                    detail.quad(
                        p,
                        u,
                        v,
                        [0.; 4],
                        Color::srgb_u8(r, g, b).to_linear().to_f32_array(),
                    );
                }
            }
        }
        cmd.spawn((
            Bend::tips(&detail, 0.12),
            Mesh3d(meshes.add(detail.into_mesh())),
            MeshMaterial3d(mat.clone()),
        ));
        for d in (a as i32 + 2..b as i32).step_by(2) {
            let pos = sample_route(d as f32).0.round();
            for side in [-1, 1] {
                let n = hash(side, d);
                let tree =
                    n % 7 == 0 && cells.contains_key(&IVec3::new(pos.x as i32 + side * 6, 0, -d));
                if !tree && (n % 3 == 0 || d == a as i32 + 2) {
                    continue;
                }
                let kind = if tree { (i + n / 4) % 2 } else { 2 };
                let scale = if tree {
                    0.22 + (n % 11) as f32 * 0.01
                } else {
                    0.16 + (n % 8) as f32 * 0.02
                };
                plant_at(
                    cmd,
                    kind,
                    pos + Vec3::new((if tree { 6. } else { 4.5 }) * side as f32, 0.5, 0.),
                    scale,
                );
            }
        }
    }
    // Satellites use the same tapered stone shelves, with towers above the cloud line.
    let mut rock = Land::new();
    for x in -6..=6 {
        for z in -6..=6 {
            let r = x * x + z * z;
            if r > 34 {
                continue;
            }
            for y in -(37 - r) / 3..=0 {
                rock.insert(
                    IVec3::new(x, y, z),
                    Block::from(if y == 0 { Grass } else { Stone }),
                );
            }
        }
    }
    for (x, z, h) in [(0, 0, 9), (3, 1, 5), (-2, 3, 4)] {
        for y in 1..=h {
            let w = if y >= h - 1 { 0 } else { 1 };
            for u in -w..=w {
                for v in -w..=w {
                    rock.insert(
                        IVec3::new(x + u, y, z + v),
                        Block::from(if y >= h - 2 { BrickWall } else { StoneWall }),
                    );
                }
            }
        }
    }
    let satellite = meshes.add(terrain::textured(terrain::surfaces(&rock, false).faces));
    for d in (0..295).step_by(12) {
        let n = hash(d, 4);
        let pos = Vec3::new(
            (if d % 24 == 0 { 1. } else { -1. }) * (22. + (n % 40) as f32),
            (n % 32) as f32 - 21.,
            -(d as f32),
        );
        let size = 0.5 + (n % 11) as f32 * 0.09;
        cmd.spawn((
            Mesh3d(satellite.clone()),
            MeshMaterial3d(atlas.clone()),
            Transform::from_translation(pos).with_scale(Vec3::splat(size)),
        ));
        plant_at(cmd, 1, pos + Vec3::new(-3., 0.6, -1.) * size, 0.4 * size);
    }
    let crystal = meshes.add(Sphere::new(0.23).mesh().ico(0).unwrap());
    let violet = materials.add(StandardMaterial {
        base_color: Color::srgb(0.73, 0.24, 1.),
        emissive: LinearRgba::rgb(0.32, 0.015, 0.7),
        ..default()
    });
    for d in (8..235).step_by(3) {
        let lane = [0, 1, 0, -1][(d / 15) % 4];
        let y = if floor_height(d as f32).is_some() {
            1.45
        } else {
            3.6
        };
        cmd.spawn((
            Gem,
            Mesh3d(crystal.clone()),
            MeshMaterial3d(violet.clone()),
            Transform::from_translation(
                sample_route(d as f32).0 + Vec3::new(lane as f32 * LANE_WIDTH, y, 0.),
            )
            .with_scale(Vec3::new(1., 1.65, 1.)),
        ));
    }
    cmd.spawn((
        Score(0),
        Text::new(""),
        TextFont {
            font_size: 18.,
            ..default()
        },
        BackgroundColor(Color::srgba(0.035, 0.055, 0.14, 0.84)),
        TextColor(Color::srgb(1., 0.86, 0.55)),
        Node {
            position_type: PositionType::Absolute,
            top: px(18),
            left: px(18),
            padding: UiRect::axes(px(18), px(10)),
            ..default()
        },
    ));
}
pub(super) fn collect(
    actor: Single<(&RunnerActor, &Transform)>,
    mut gems: Query<(&mut Transform, &mut Visibility), (With<Gem>, Without<RunnerActor>)>,
    mut score: Single<(&mut Text, &mut Score)>,
    time: Res<Time>,
    mut last: Local<f32>,
) {
    let (a, t) = *actor;
    let reset = a.distance < 5. && *last > ROUTE_LENGTH - 5.;
    *last = a.distance;
    if reset {
        score.1.0 = 0;
    }
    for (mut gem, mut vis) in &mut gems {
        if reset {
            *vis = Visibility::Inherited;
        }
        gem.rotate_y(time.delta_secs() * 2.);
        if *vis != Visibility::Hidden && gem.translation.distance(t.translation + Vec3::Y) < 1.12 {
            *vis = Visibility::Hidden;
            score.1.0 += 1;
        }
    }
    let index = ISLAND_SPANS
        .iter()
        .filter(|(start, _)| *start <= a.distance)
        .count();
    score.0.0 = format!(
        "SKYWAY   {index}/6   |   {} crystals   |   {:03} m",
        score.1.0, a.distance as i32
    );
}
