//! Articulated voxel explorer. Coordinates are local to each joint in 5 cm units.
use super::*;
use islands::Cells;
const BLUE: u32 = 0x132866;
const INK: u32 = 0x121e3d;
const GOLD: u32 = 0xf5b748;
const LEATHER: u32 = 0x834326;
const SKIN: u32 = 0xc67c48;
const BOOT: u32 = 0x472821;
#[derive(Component, Clone, Copy)]
pub(super) enum Joint {
    Body,
    Arm(f32),
    Leg(f32),
    Cape,
    Wing(f32),
}
fn fill(c: &mut Cells, [x, y, z]: [i32; 3], [w, h, d]: [i32; 3], color: u32) {
    for i in x..x + w {
        for j in y..y + h {
            for k in z..z + d {
                c.insert(IVec3::new(i, j, k), color);
            }
        }
    }
}
fn body() -> Cells {
    let mut c = Cells::new();
    fill(&mut c, [-5, 0, -3], [11, 13, 7], BLUE);
    fill(&mut c, [-5, 0, -4], [11, 3, 9], BOOT);
    fill(&mut c, [-1, 0, -5], [3, 3, 1], GOLD);
    fill(&mut c, [4, -2, 1], [4, 5, 5], LEATHER);
    fill(&mut c, [5, 0, 6], [2, 1, 1], GOLD);
    for i in 0..10 {
        fill(&mut c, [i - 5, 3 + i, -4], [2, 1, 1], LEATHER);
    }
    fill(&mut c, [-4, 13, -4], [9, 9, 9], SKIN);
    for x in [-3, 2] {
        fill(&mut c, [x, 16, -5], [2, 2, 1], INK);
        fill(&mut c, [x, 17, -6], [1, 1, 1], 0xffefbb);
    }
    fill(&mut c, [-5, 19, -5], [11, 5, 11], 0x321d1b);
    fill(&mut c, [-5, 15, 3], [11, 5, 3], 0x281820);
    for i in 0..15 {
        let x = i % 5 * 2 - 5;
        let y = 21 + (i * 7 % 5);
        let z = i / 5 * 4 - 4;
        for j in 0..3 {
            fill(
                &mut c,
                [x + j - 1, y + j - 1, z + j],
                [3 - j / 2, 2, 3],
                if (i + j) % 3 == 0 { 0x68351f } else { 0x432319 },
            );
        }
    }
    for x in -5i32..=5 {
        let y = 15 + (x + 6) % 3;
        fill(
            &mut c,
            [x, y, 5],
            [1, 8, 2],
            if x % 3 == 0 { 0x4a2719 } else { 0x321a17 },
        );
        fill(
            &mut c,
            [x + 1, y + 4, 7],
            [1, 5, 1],
            if x % 3 == 0 { 0x673c21 } else { 0x41231b },
        );
    }
    for x in [-5i32, -3, 0, 4] {
        fill(&mut c, [x, 18 + x.abs() % 3, -5], [2, 4, 2], 0x331d17);
    }
    fill(&mut c, [-6, 11, -4], [13, 3, 10], 0x304998);
    fill(&mut c, [-5, 10, 5], [11, 2, 2], INK);
    c
}
fn limb(arm: bool) -> Cells {
    let mut c = Cells::new();
    if arm {
        fill(&mut c, [-2, -10, -2], [5, 11, 5], SKIN);
        fill(&mut c, [-2, -4, -3], [5, 6, 7], BLUE);
        fill(&mut c, [-2, -4, -3], [5, 1, 7], GOLD);
        fill(&mut c, [-2, -12, -2], [5, 6, 5], BOOT);
        for y in [-7, -10] {
            fill(&mut c, [-2, y, -2], [5, 1, 5], GOLD);
        }
        fill(&mut c, [-1, -14, -2], [4, 3, 5], LEATHER);
    } else {
        fill(&mut c, [-2, -11, -2], [5, 12, 6], 0x225065);
        fill(&mut c, [-2, -15, -2], [5, 7, 6], BOOT);
        fill(&mut c, [-2, -16, -5], [5, 4, 9], LEATHER);
        fill(&mut c, [-2, -16, -5], [5, 1, 9], 0x231d21);
        for y in [-9, -12] {
            fill(&mut c, [-2, y, -2], [5, 1, 6], 0xae6a39);
        }
    }
    c
}
fn cape() -> Cells {
    let mut c = Cells::new();
    for y in 0i32..20 {
        let w = 5 + y / 6;
        for x in -w..=w {
            if y > 17 && (x + 10) % 4 == 0 {
                continue;
            }
            let r = x * x + (y - 9) * (y - 9);
            let emblem = (14..=20).contains(&r)
                || r < 51 && (x == 0 || y == 9)
                || r < 13 && x.abs() == (y - 9).abs();
            let col = if x.abs() == w || y == 17 || emblem {
                GOLD
            } else if (x + 9) % 4 == 0 {
                0x213b82
            } else {
                BLUE
            };
            c.insert(IVec3::new(x, -y, x.abs() / 3), col);
        }
    }
    c
}
pub(super) fn spawn(
    cmd: &mut Commands,
    actor: Entity,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mat = materials.add(StandardMaterial::default());
    let mut add = |joint: Joint, c: Cells, p: Vec3| {
        let mesh = islands::mesh(&c);
        let cloth = matches!(joint, Joint::Cape).then(|| Cape::new(&mesh));
        let mut part = cmd.spawn((
            ChildOf(actor),
            joint,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(p * 0.05).with_scale(Vec3::splat(0.05)),
        ));
        if let Some(cloth) = cloth {
            part.insert(cloth);
        }
        if matches!(joint, Joint::Wing(_)) {
            part.insert((GliderVisual, Visibility::Hidden));
        }
    };
    add(Joint::Body, body(), Vec3::Y * 16.5);
    add(Joint::Cape, cape(), Vec3::new(0., 28., 6.));
    for s in [-1., 1.] {
        add(Joint::Arm(s), limb(true), Vec3::new(8. * s, 27., 0.));
        add(Joint::Leg(s), limb(false), Vec3::new(3. * s, 16.5, 0.));
        let mut wing = Cells::new();
        for i in 0..42 {
            for j in 0..16 - i / 3 {
                wing.insert(
                    IVec3::new(i * s as i32, 0, j + i / 4),
                    if j == 0 || j == 15 - i / 3 || i % 13 == 0 {
                        GOLD
                    } else {
                        BLUE
                    },
                );
            }
        }
        add(Joint::Wing(s), wing, Vec3::new(0., 33., -4.));
    }
}
pub(super) fn animate(actor: Single<&RunnerActor>, mut parts: Query<(&Joint, &mut Transform)>) {
    let phase = actor.distance * 1.65;
    let stride = if actor.airborne { 0.65 } else { phase.sin() };
    let bob = if actor.airborne {
        0.
    } else {
        phase.cos().abs() * 0.06
    };
    for (j, mut t) in &mut parts {
        let (height, angle) = match *j {
            Joint::Body => (16.5, -0.09),
            Joint::Arm(s) => {
                t.rotation = if actor.gliding {
                    Quat::from_rotation_z(s * 1.55)
                } else if actor.rope.is_some() && s > 0. {
                    Quat::from_rotation_x(2.7)
                } else {
                    Quat::from_rotation_x(-stride * s * 0.85 + 0.22)
                };
                t.translation.y = 1.35 + bob;
                continue;
            }
            Joint::Leg(s) => (16.5, stride * s * 0.87 - 0.1),
            Joint::Cape => (28., 0.),
            Joint::Wing(s) => {
                t.rotation = Quat::from_rotation_z(s * 0.22);
                continue;
            }
        };
        t.translation.y = height * 0.05 + bob;
        t.rotation = Quat::from_rotation_x(angle);
    }
}

use aether_flexible::{FabricSpec, FlexibleGraph, FlexibleNode, SolverConfig, build_fabric};
use bevy::mesh::VertexAttributeValues;
#[derive(Component)]
pub(super) struct Cape {
    graph: FlexibleGraph,
    rest: Vec<[f32; 3]>,
    remainder: f32,
}
impl Cape {
    fn new(mesh: &Mesh) -> Self {
        let mut graph = FlexibleGraph::default();
        let topology = build_fabric(
            &mut graph,
            FabricSpec {
                width: 9,
                height: 11,
                bottom_left: Vec3::new(-8., -20., 0.),
                spacing: 2.,
                mass_per_node: 0.1,
                compliance: 1e-6,
                include_shear: true,
            },
        );
        for x in 0..9 {
            let i = topology.node(x, 10);
            graph.nodes[i] = FlexibleNode::fixed(graph.nodes[i].position);
        }
        let Some(VertexAttributeValues::Float32x3(rest)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            unreachable!()
        };
        Self {
            graph,
            rest: rest.clone(),
            remainder: 0.,
        }
    }
    // Preserve the raised emblem and cut hem while following the simulated sheet.
    fn deform(&self, p: Vec3) -> Vec3 {
        let q = ((p.xy() + Vec2::new(8., 20.)) * 0.5).clamp(Vec2::ZERO, Vec2::new(8., 10.));
        let base = q.floor().min(Vec2::new(7., 9.));
        let f = q - base;
        let i = base.y as usize * 9 + base.x as usize;
        let row = |i: usize| {
            self.graph.nodes[i]
                .position
                .lerp(self.graph.nodes[i + 1].position, f.x)
        };
        p + row(i).lerp(row(i + 9), f.y) - Vec3::new(q.x * 2. - 8., q.y * 2. - 20., 0.)
    }
}
pub(super) fn simulate_cape(
    actor: Single<&RunnerActor>,
    time: Res<Time>,
    mut capes: Query<(&Mesh3d, &mut Cape)>,
    mut meshes: ResMut<Assets<Mesh>>,
    wind: Res<aether_voxels::wind::Wind>,
) {
    for (id, mut cape) in &mut capes {
        const DT: f32 = 1. / 60.;
        cape.remainder += time.delta_secs().min(0.1);
        while cape.remainder >= DT {
            cape.remainder -= DT;
            let t = time.elapsed_secs() - cape.remainder;
            let force = std::array::from_fn::<_, 99, _>(|i| {
                Vec3::new(
                    wind.0 * 8. * (t * 4. + i as f32 * 0.04).sin(),
                    if actor.airborne { -75. } else { -190. },
                    actor.forward_speed * 17. + 45. * (t * 7. + i as f32 * 0.12).sin(),
                )
            });
            cape.graph.step(
                DT,
                &force,
                SolverConfig {
                    substeps: 2,
                    iterations: 5,
                    damping: 0.025,
                },
            );
            for node in &mut cape.graph.nodes {
                node.position.z = node.position.z.max(0.);
            }
        }
        let Some(mesh) = meshes.get_mut(&id.0) else {
            continue;
        };
        if let Some(VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        {
            for (v, p) in pos.iter_mut().zip(&cape.rest) {
                *v = cape.deform(Vec3::from_array(*p)).to_array();
            }
        }
        mesh.compute_smooth_normals();
    }
}

#[test]
fn cloth_is_pinned_at_the_collar_and_free_at_the_hem() {
    let mut c = Cape::new(&islands::mesh(&cape()));
    let hem = Vec3::new(0., -18., 0.);
    let neck = Vec3::new(0., 0., 1.);
    assert_eq!(c.deform(hem), hem);
    for _ in 0..30 {
        c.graph.step(
            1. / 60.,
            &[Vec3::new(5., -190., 160.); 99],
            SolverConfig {
                substeps: 2,
                iterations: 5,
                damping: 0.025,
            },
        );
    }
    assert_eq!(c.deform(neck), neck);
    assert!(c.deform(hem).z > 1.);
    assert!(c.graph.is_finite());
}
