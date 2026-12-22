use super::*;
use aether_voxels::detail::Detail;
use aether_voxels::{surface::*, wind::Bend};
#[derive(Component)]
pub struct Target;
#[derive(Component)]
pub struct Line;
#[derive(Component)]
pub struct Layer;
#[derive(Resource)]
pub struct Palette {
    atlas: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    end: Handle<StandardMaterial>,
    iron: Handle<StandardMaterial>,
    brass: Handle<StandardMaterial>,
    edge: Handle<StandardMaterial>,
    herbs: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    crystal: Handle<StandardMaterial>,
}
pub fn setup(
    images: &mut Assets<Image>,
    cmd: &mut Commands,
    assets: &AssetServer,
    meshes: &mut Assets<Mesh>,
    m: &mut Assets<StandardMaterial>,
) {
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
    let texture = |path: &'static str| StandardMaterial {
        base_color_texture: Some(assets.load(path)),
        ..default()
    };
    cmd.insert_resource(Palette {
        atlas: m.add(terrain::atlas(assets)),
        wood: m.add(texture(
            "voxel_materials/wooden_plank/textures/walnut/base_color.png",
        )),
        end: m.add(texture(
            "voxel_materials/wooden_plank/textures/end_grain.png",
        )),
        iron: m.add(StandardMaterial {
            metallic: 0.54,
            ..texture("voxel_materials/iron/textures/base_color.png")
        }),
        edge: m.add(border_material()),
        brass: m.add(StandardMaterial {
            base_color_texture: Some(images.add(Detail::Brass.image())),
            ..brass_material()
        }),
        herbs: m.add(StandardMaterial {
            base_color_texture: Some(images.add(Detail::Foliage.image())),
            cull_mode: None,
            ..default()
        }),
        glass: m.add(StandardMaterial {
            base_color_texture: Some(assets.load("textures/shipwright/glass.png")),
            base_color: Glass.color(),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        crystal: m.add(StandardMaterial {
            base_color_texture: Some(images.add(Detail::Crystal.image())),
            base_color: Crystal.color(),
            emissive: LinearRgba::rgb(0.31, 0.015, 0.75),
            ..default()
        }),
    });
}
pub fn rebuild(
    mut cmd: Commands,
    grids: Query<(Entity, &Grid), Changed<Grid>>,
    old: Query<(Entity, &ChildOf), With<Layer>>,
    palette: Res<Palette>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let p = &*palette;
    for (id, g) in &grids {
        for (child, parent) in &old {
            if parent.parent() == id {
                cmd.entity(child).despawn();
            }
        }
        let mut add = |batch: SurfaceBatch, mat: &Handle<StandardMaterial>, wind: Option<Bend>| {
            if batch.positions.is_empty() {
                return;
            }
            let mesh = if mat == &p.atlas {
                terrain::textured(batch)
            } else {
                batch.into_mesh()
            };
            let mut e = cmd.spawn((
                ChildOf(id),
                Layer,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(mat.clone()),
            ));
            if let Some(w) = wind {
                e.insert(w);
            }
        };
        let data = terrain::surfaces(&g.cells, false);
        add(data.faces, &p.atlas, None);
        let bend = Bend::canopy(&data.foliage, 0.095);
        add(data.foliage, &p.atlas, Some(bend));
        add(data.plates, &p.iron, None);
        add(data.iron, &p.iron, None);
        for kind in [WoodenPlank, ReinforcedWood] {
            let boards = board_surfaces(&g.cells, kind, WOOD);
            add(boards.grain, &p.wood, None);
            add(boards.cuts, &p.end, None);
            add(boards.borders, &p.edge, None);
            add(boards.pins, &p.brass, None);
        }
        for part in aether_voxels::greedy_mesh_filtered(
            &g.cells,
            |_| true,
            |m| matches!(m.kind, Glass | Crystal | Brass),
        ) {
            let mat = match part.material.kind {
                Glass => &p.glass,
                Crystal => &p.crystal,
                _ => &p.brass,
            };
            add(SurfaceBatch::clamped(part), mat, None);
        }
        let mut herbs = SurfaceBatch::default();
        for (&pos, b) in &g.cells {
            if b.kind != Grass
                || g.cells.contains_key(&(pos + IVec3::Y))
                || (pos.x * 17 + pos.z * 37).rem_euclid(5) > 1
            {
                continue;
            }
            for j in -1i32..=1 {
                let origin = pos.as_vec3() + Vec3::new(j as f32 * 0.13, 0.49, 0.);
                herbs.quad(
                    origin,
                    Vec3::X * 0.08,
                    Vec3::new(j as f32 * 0.1, 0.29 - 0.055 * j.abs() as f32, 0.),
                    [0., 0., 1., 1.],
                    [0.2, 0.41, 0.038, 1.],
                );
            }
        }
        let bend = Bend::tips(&herbs, 0.15);
        add(herbs, &p.herbs, Some(bend));
    }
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

#[test]
fn every_inventory_item_has_a_textured_mesh_after_merging() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .add_systems(
            Startup,
            |mut commands: Commands,
             assets: Res<AssetServer>,
             mut images: ResMut<Assets<Image>>,
             mut meshes: ResMut<Assets<Mesh>>,
             mut materials: ResMut<Assets<StandardMaterial>>| {
                setup(
                    &mut images,
                    &mut commands,
                    &assets,
                    &mut meshes,
                    &mut materials,
                );
            },
        )
        .add_systems(Update, rebuild);
    let grids = ITEMS.map(|kind| {
        let cells = [IVec3::ZERO, IVec3::X].map(|p| (p, kind.into())).into();
        (
            kind,
            app.world_mut()
                .spawn(Grid {
                    cells,
                    source: IVec3::ZERO,
                })
                .id(),
        )
    });
    app.update();
    let world = app.world();
    let materials = world.resource::<Assets<StandardMaterial>>();
    let meshes = world.resource::<Assets<Mesh>>();
    for (kind, id) in grids {
        let mut textured = false;
        for child in world.get::<Children>(id).into_iter().flatten() {
            let handle = world
                .get::<MeshMaterial3d<StandardMaterial>>(*child)
                .unwrap();
            if materials
                .get(&handle.0)
                .unwrap()
                .base_color_texture
                .is_none()
            {
                continue;
            }
            let mesh = meshes.get(&world.get::<Mesh3d>(*child).unwrap().0).unwrap();
            let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
                mesh.attribute(Mesh::ATTRIBUTE_UV_0)
            else {
                panic!("Missing UVs for {kind:?}")
            };
            assert!(
                uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
                "Clamped UVs for {kind:?}"
            );
            textured |= uvs.windows(2).any(|p| p[0] != p[1]);
        }
        assert!(textured, "Missing texture for {kind:?}");
    }
}
