//! Only deform vegetation. Picking, collisions and the voxel grid stay at rest.
use crate::surface::SurfaceBatch;
use bevy::{mesh::VertexAttributeValues, prelude::*};

pub struct WindPlugin;
#[derive(Resource)]
pub struct Wind(pub f32);
impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Wind(4.)).add_systems(Update, sway);
    }
}

#[derive(Component)]
pub struct Bend(Vec<([f32; 3], f32, f32)>);
impl Bend {
    pub fn tips(b: &SurfaceBatch, amount: f32) -> Self {
        Self::new(b, |i| {
            if i % 4 >= 2 && b.positions[i][1] > b.positions[i - 2][1] {
                amount
            } else {
                0.
            }
        })
    }
    pub fn canopy(b: &SurfaceBatch, amount: f32) -> Self {
        Self::new(b, |_| amount)
    }
    fn new(b: &SurfaceBatch, weight: impl Fn(usize) -> f32) -> Self {
        Self(
            b.positions
                .iter()
                .enumerate()
                .map(|(i, &p)| (p, weight(i), p[0] * 0.43 + p[2] * 0.31 + p[1] * 0.18))
                .collect(),
        )
    }
}
fn sway(
    time: Res<Time>,
    wind: Res<Wind>,
    mut last: Local<f32>,
    plants: Query<(&Mesh3d, &Bend, &ViewVisibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let t = time.elapsed_secs();
    if t - *last < 1. / 30. && !wind.is_changed() {
        return;
    }
    *last = t;
    let gain = (wind.0 / 4.).clamp(0., 2.);
    for (id, b, vis) in &plants {
        if !vis.get() {
            continue;
        }
        let Some(mesh) = meshes.get_mut(&id.0) else {
            continue;
        };
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        else {
            continue;
        };
        for (p, &(origin, w, phase)) in positions.iter_mut().zip(&b.0) {
            if w == 0. {
                continue;
            }
            let gust = w
                * gain
                * (0.46 + 0.38 * (phase + 2.35 * t).sin() + 0.16 * (phase * 2.7 + 4.4 * t).sin());
            *p = [
                origin[0] - gust,
                origin[1] - gust.abs() * 0.16,
                origin[2] + gust * 0.35,
            ];
        }
    }
}

#[test]
fn blade_roots_and_horizontal_chips_are_fixed() {
    let mut b = SurfaceBatch::default();
    b.quad(Vec3::ZERO, Vec3::X, Vec3::Y, [0.; 4], [1.; 4]);
    b.quad(Vec3::ZERO, Vec3::Z, Vec3::X, [0.; 4], [1.; 4]);
    assert_eq!(
        Bend::tips(&b, 0.2)
            .0
            .iter()
            .map(|(_, weight, _)| *weight)
            .collect::<Vec<_>>(),
        [0., 0., 0.2, 0.2, 0., 0., 0., 0.]
    );
}
