//! Separate render geometry from editable cell occupancy. Merge fittings by finish.
use super::{
    flight::Rotor,
    machines::{Cells, Kind, Machine},
};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};
const IRON: usize = 0;
const GOLD: usize = 1;
const WOOD: usize = 2;
const LIGHT: usize = 3;
const HIDE: usize = 4;
#[derive(Default)]
struct Parts([Option<Mesh>; 5]);
impl Parts {
    fn add(&mut self, mat: usize, mesh: Mesh, pos: Vec3, q: Quat, size: Vec3) {
        let mesh = mesh.transformed_by(
            Transform::from_translation(pos)
                .with_rotation(q)
                .with_scale(size),
        );
        if let Some(batch) = &mut self.0[mat] {
            batch.merge(&mesh).unwrap()
        } else {
            self.0[mat] = Some(mesh)
        }
    }
    fn bar(&mut self, m: usize, p: Vec3, s: Vec3) {
        self.add(m, Cuboid::default().into(), p, Quat::IDENTITY, s);
    }
    fn drum(&mut self, m: usize, p: Vec3, r: f32, h: f32, axis: Vec3) {
        self.add(
            m,
            Cylinder::new(r, h).into(),
            p,
            Quat::from_rotation_arc(Vec3::Y, axis),
            Vec3::ONE,
        );
    }
    fn ring(&mut self, m: usize, p: Vec3, r: f32, w: f32, axis: Vec3) {
        self.add(
            m,
            Torus::new(r - w, r + w).into(),
            p,
            Quat::from_rotation_arc(Vec3::Y, axis),
            Vec3::ONE,
        );
    }
}
fn shape(kind: Kind) -> (Parts, Parts, Vec3) {
    let (mut shell, mut spin) = (Parts::default(), Parts::default());
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let mut pivot = Vec3::ZERO;
    match kind {
        Kind::Wheel => {
            shell.drum(IRON, Vec3::ZERO, 0.38, 1.3, z);
            shell.bar(IRON, y, Vec3::new(1.7, 0.73, 0.86));
            pivot = z;
            spin.drum(IRON, Vec3::ZERO, 1.39, 0.88, z);
            spin.drum(GOLD, Vec3::ZERO, 0.95, 0.91, z);
            spin.drum(HIDE, Vec3::ZERO, 0.79, 0.95, z);
            spin.drum(GOLD, Vec3::ZERO, 0.33, 1.03, z);
            for i in 0..24 {
                let q = Quat::from_rotation_z(TAU * i as f32 / 24.);
                spin.add(
                    HIDE,
                    Cuboid::default().into(),
                    q * y * 1.41,
                    q,
                    Vec3::new(0.26, 0.17, 0.94),
                );
                if i % 4 == 0 {
                    spin.add(
                        GOLD,
                        Cuboid::default().into(),
                        q * y * 0.52,
                        q,
                        Vec3::new(0.15, 0.65, 0.99),
                    );
                }
            }
        }
        Kind::Gravity => {
            shell.bar(IRON, -y * 0.32, Vec3::new(2.94, 0.34, 2.94));
            shell.drum(IRON, y, 1.04, 2.32, y);
            for h in [0., 0.37, 1.63, 2.] {
                shell.drum(GOLD, y * h, 1.34, 0.16, y);
            }
            for i in 0..8 {
                let q = Quat::from_rotation_y(TAU * i as f32 / 8.);
                shell.add(
                    IRON,
                    Cuboid::default().into(),
                    q * x * 1.24 + y,
                    q,
                    Vec3::new(0.31, 2.34, 0.27),
                );
            }
            for h in [0.65, 1., 1.35] {
                shell.ring(LIGHT, y * h, 1.035, 0.085, y);
            }
            shell.drum(LIGHT, 2.17 * y, 0.72, 0.2, y);
            shell.ring(GOLD, y * 2.28, 0.83, 0.095, y);
        }
        Kind::Propeller => {
            shell.drum(GOLD, -0.36 * y, 0.52, 0.26, y);
            shell.drum(IRON, y, 0.27, 2.6, y);
            shell.drum(IRON, 2. * y + 0.38 * x, 0.57, 1.92, x);
            for k in 0..5 {
                shell.drum(GOLD, 2. * y + x * (k as f32 * 0.28 - 0.18), 0.61, 0.09, x);
            }
            shell.drum(LIGHT, 2. * y + 1.36 * x, 0.37, 0.12, x);
            pivot = 2. * y - x;
            spin.drum(GOLD, Vec3::ZERO, 0.43, 0.91, x);
            for i in 0..4 {
                let q = Quat::from_rotation_x(i as f32 * FRAC_PI_2);
                spin.add(
                    WOOD,
                    Sphere::new(1.).mesh().uv(16, 10),
                    q * y * 1.29,
                    q * Quat::from_rotation_y(0.42),
                    Vec3::new(0.14, 1.18, 0.38),
                );
                spin.add(
                    GOLD,
                    Cuboid::default().into(),
                    q * y * 2.2,
                    q * Quat::from_rotation_y(0.42),
                    Vec3::new(0.16, 0.13, 0.51),
                );
            }
        }
        Kind::Seat | Kind::Helm => {
            shell.bar(IRON, x * 0.36 - y * 0.35, Vec3::new(1.65, 0.28, 0.98));
            shell.drum(WOOD, 1.25 * y, 0.31, 3.15, y);
            for h in [0., 0.42, 2.49] {
                shell.drum(GOLD, y * h, 0.4, 0.17, y);
            }
            let hub = y * 3.;
            shell.drum(GOLD, hub + x * 0.36, 0.28, 1.55, x);
            shell.drum(LIGHT, hub + x * 1.16, 0.2, 0.12, x);
            shell.ring(WOOD, hub, 1.13, 0.136, x);
            shell.ring(GOLD, hub - 0.12 * x, 1.12, 0.035, x);
            for i in 0..8 {
                let d = Quat::from_rotation_x(TAU * i as f32 / 8.) * y;
                shell.drum(GOLD, hub + d * 0.65, 0.059, 1.22, d);
                shell.drum(WOOD, hub + d * 1.37, 0.094, 0.36, d);
            }
            if kind == Kind::Seat {
                shell.drum(IRON, -2. * x, 0.38, 1.45, y);
                shell.bar(HIDE, -2. * x + y, Vec3::new(2.34, 0.55, 1.65));
                shell.add(
                    HIDE,
                    Cuboid::default().into(),
                    -3. * x + y * 2.64,
                    Quat::from_rotation_z(0.11),
                    Vec3::new(0.48, 3.2, 1.65),
                );
                for s in [-1., 1.] {
                    shell.bar(
                        GOLD,
                        -2. * x + y * 1.37 + z * s * 0.79,
                        Vec3::new(2., 0.18, 0.16),
                    );
                }
            }
        }
    }
    (shell, spin, pivot)
}
pub fn spawn(
    cmd: &mut Commands,
    parent: Entity,
    cells: &mut Cells,
    devices: &[Machine],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Vec<Entity> {
    let mut roots = vec![];
    if devices.is_empty() {
        return roots;
    }
    let mats = [0x243341, 0xe3aa52, 0x904825, 0x54f3ff, 0x392937].map(|c: u32| {
        materials.add(StandardMaterial {
            base_color: Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8),
            metallic: if matches!(c, 0x243341 | 0xe3aa52) {
                0.69
            } else {
                0.
            },
            perceptual_roughness: 0.36,
            emissive: if c == 0x54f3ff {
                LinearRgba::rgb(0.16, 1.68, 2.8)
            } else {
                LinearRgba::BLACK
            },
            ..default()
        })
    });
    for m in devices {
        for p in m.cells() {
            cells.remove(&p);
        }
        let (shell, spin, pivot) = shape(m.kind);
        let frame = Transform::from_translation(m.base.as_vec3()).with_rotation(
            Quat::from_rotation_y(-(m.face.z as f32).atan2(m.face.x as f32)),
        );
        for (parts, moving) in [(shell, false), (spin, true)] {
            if moving && pivot == Vec3::ZERO {
                continue;
            }
            let pose = Transform::from_translation(frame.transform_point(if moving {
                pivot
            } else {
                Vec3::ZERO
            }));
            let mut root = cmd.spawn((pose, Visibility::Inherited, ChildOf(parent)));
            if moving {
                root.insert(Rotor(m.face, m.kind == Kind::Wheel));
            }
            let id = root.id();
            roots.push(id);
            for (mesh, mat) in parts.0.into_iter().zip(&mats) {
                if let Some(mesh) = mesh {
                    cmd.spawn((
                        ChildOf(id),
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(mat.clone()),
                        Transform::from_rotation(frame.rotation),
                    ));
                }
            }
        }
    }
    roots
}
#[test]
fn all_models_have_renderable_geometry_and_complete_hit_bounds() {
    for k in Kind::ALL {
        let (parts, _, _) = shape(k);
        assert!(
            parts
                .0
                .into_iter()
                .flatten()
                .map(|m| m.count_vertices())
                .sum::<usize>()
                > 100
        );
        for face in super::machines::FACES {
            let cells: Cells = k.footprint(IVec3::ZERO, face).into_iter().collect();
            for &p in cells.keys() {
                let m = super::machines::at(&cells, p).unwrap();
                assert_eq!(m.kind, k);
                assert_eq!(m.cells().count(), cells.len());
            }
        }
    }
}
