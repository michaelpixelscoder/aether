use super::*;
#[derive(Component)]
pub struct Target;
#[derive(Component)]
pub struct Line;
pub fn markers(cmd: &mut Commands, meshes: &mut Assets<Mesh>, m: &mut Assets<StandardMaterial>) {
    let highlight = m.add(StandardMaterial {
        base_color: Color::srgb(1., 0.87, 0.42),
        unlit: true,
        ..default()
    });
    let cube = meshes.add(Cuboid::default());
    cmd.spawn((Target, Transform::default(), Visibility::Hidden))
        .with_children(|c| {
            for i in 0..3 {
                for a in [-0.504, 0.504] {
                    for b in [-0.504, 0.504] {
                        let mut size = Vec3::splat(0.016);
                        size[i] = 1.025;
                        let p = Vec3::AXES[(i + 1) % 3] * a + Vec3::AXES[(i + 2) % 3] * b;
                        c.spawn((
                            Mesh3d(cube.clone()),
                            MeshMaterial3d(highlight.clone()),
                            Transform::from_translation(p).with_scale(size),
                        ));
                    }
                }
            }
        });
    cmd.spawn((
        Line,
        Mesh3d(cube),
        MeshMaterial3d(m.add(Color::srgb_u8(193, 124, 62))),
        Visibility::Hidden,
    ));
}
pub fn indicators(
    player: Single<(&Transform, &movement::Motion), With<FirstPersonPlayer>>,
    mut line: Single<(&mut Transform, &mut Visibility), (With<Line>, Without<FirstPersonPlayer>)>,
) {
    let (cam, m) = *player;
    *line.1 = Visibility::Hidden;
    if let Some((end, _)) = m.tether {
        let start = cam.transform_point(Vec3::new(0.26, -0.23, -0.45));
        let delta = end - start;
        *line.0 = Transform::from_translation((start + end) * 0.5)
            .with_rotation(Quat::from_rotation_arc(
                Vec3::Y,
                delta.normalize_or(Vec3::Y),
            ))
            .with_scale(Vec3::new(0.044, delta.length(), 0.044));
        *line.1 = Visibility::Visible;
    }
}
