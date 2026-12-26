use super::*;
use aether_voxels::detail::Detail;
use aether_voxels::water;
use aether_voxels::{surface::*, wind::Bend};
#[derive(Component, Clone)]
pub struct Layer;
#[derive(Resource)]
pub struct Palette {
    water: water::Maps,
    details: std::collections::HashMap<BlockKind, Handle<StandardMaterial>>,
    sail: Handle<StandardMaterial>,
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
    aether_sandbox::markers(cmd, meshes, m);
    let texture = |path: &'static str| StandardMaterial {
        base_color_texture: Some(assets.load(path)),
        ..default()
    };
    let water = water::Maps::new(images);
    let sail = m.add(StandardMaterial {
        base_color_texture: Some(water.cloth.clone()),
        cull_mode: None,
        ..default()
    });
    let mut details = std::collections::HashMap::new();
    for (kind, detail) in [
        (Plaster, Detail::Plaster),
        (Lantern, Detail::Lantern),
        (Rope, Detail::Rope),
        (Flower, Detail::Flower),
    ] {
        let map = images.add(detail.image());
        details.insert(
            kind,
            m.add(StandardMaterial {
                base_color_texture: Some(map.clone()),
                base_color: kind.color(),
                emissive_texture: (kind == Lantern).then_some(map),
                emissive: if kind == Lantern {
                    LinearRgba::rgb(1.3, 0.36, 0.035)
                } else {
                    LinearRgba::BLACK
                },
                cull_mode: None,
                ..default()
            }),
        );
    }
    details.insert(
        Canvas,
        m.add(StandardMaterial {
            base_color_texture: Some(water.cloth.clone()),
            base_color: Canvas.color(),
            ..default()
        }),
    );
    cmd.insert_resource(Palette {
        water,
        details,
        sail,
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
use aether_sandbox::flight::{Bus, Rotor, State};
use water::Field as FlowState;
// Keep presentation offsets out of the grid transform and physics queries.
pub fn bob(
    time: Res<Time>,
    states: Query<&State>,
    mut layers: Query<(Entity, &ChildOf, &mut Transform), With<Layer>>,
    mut bases: Local<std::collections::HashMap<Entity, Vec3>>,
) {
    bases.retain(|id, _| layers.contains(*id));
    for (id, parent, mut tr) in &mut layers {
        let Ok(state) = states.get(parent.parent()) else {
            continue;
        };
        let base = *bases.entry(id).or_insert(tr.translation);
        let offset = state.bob(time.elapsed_secs(), parent.parent().index_u32() as f32);
        if tr.translation != base + offset {
            tr.translation = base + offset;
        }
    }
}

pub fn spin_rotors(states: Query<&State>, mut rotors: Query<(&ChildOf, &Rotor, &mut Transform)>) {
    for (parent, rotor, mut tr) in &mut rotors {
        if let Ok(state) = states.get(parent.parent()) {
            tr.rotation = rotor.rotation(state);
        }
    }
}

pub fn rebuild(
    mut cmd: Commands,
    mut grids: Query<
        (
            Entity,
            &Grid,
            Has<grid::Cloudrunner>,
            Option<&Bus>,
            Option<&mut FlowState>,
        ),
        Changed<Grid>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
    old: Query<(Entity, &ChildOf), With<Layer>>,
    palette: Res<Palette>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let _time = aether_sandbox::profile::scope("mesh.sandbox");
    let p = &*palette;
    for (id, g, ship, bus, state) in &mut grids {
        for (child, parent) in &old {
            if parent.parent() == id {
                cmd.entity(child).despawn();
            }
        }
        if g.cells.values().any(water::liquid) {
            let mut initial = FlowState::default();
            let mut state = state;
            let flow =
                std::sync::Arc::make_mut(&mut state.as_deref_mut().unwrap_or(&mut initial).0);
            {
                let _scope = aether_sandbox::profile::scope("water.solve");
                flow.solve(&g.cells, |_| 1, |_| true, time.elapsed_secs());
            }
            water::Sheet::from_grid(&g.cells, flow).spawn(
                &mut cmd,
                id,
                &mut meshes,
                &mut materials,
                &p.water,
                Layer,
            );
            if state.is_none() {
                cmd.entity(id).insert(initial);
            }
        } else if state.is_some() {
            cmd.entity(id).remove::<FlowState>();
        }
        let modeled = bus.map(|bus| {
            let mut cells = g.cells.clone();
            for entity in aether_sandbox::models::spawn(
                &mut cmd,
                id,
                &mut cells,
                &bus.devices,
                &mut meshes,
                &mut materials,
            ) {
                cmd.entity(entity).insert(Layer);
            }
            cells
        });
        let mut draw = |id: Entity, cells: &grid::Cells, ship: bool, cmd: &mut Commands| {
            let mut add =
                |batch: SurfaceBatch, mat: &Handle<StandardMaterial>, wind: Option<Bend>| {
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
            if ship {
                let (sail, ropes) = rigging();
                add(sail, &p.sail, None);
                add(ropes, &p.details[&Rope], None);
            }
            let data = terrain::surfaces(cells, false);
            add(data.faces, &p.atlas, None);
            let bend = Bend::canopy(&data.foliage, 0.095);
            add(data.foliage, &p.atlas, Some(bend));
            add(data.plates, &p.iron, None);
            add(data.iron, &p.iron, None);
            for kind in [WoodenPlank, ReinforcedWood] {
                let boards = board_surfaces(cells, kind, WOOD);
                add(boards.grain, &p.wood, None);
                add(boards.cuts, &p.end, None);
                add(boards.borders, &p.edge, None);
                add(boards.pins, &p.brass, None);
            }
            for part in aether_voxels::greedy_mesh_filtered(
                cells,
                |b| !water::liquid(&b),
                |m| matches!(m.kind, Glass | Crystal | Brass) || p.details.contains_key(&m.kind),
            ) {
                let mat = match part.material.kind {
                    Glass => &p.glass,
                    Crystal => &p.crystal,
                    Brass => &p.brass,
                    k => &p.details[&k],
                };
                add(SurfaceBatch::clamped(part), mat, None);
            }
            let mut herbs = SurfaceBatch::default();
            for (&pos, b) in cells {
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
        };
        if let Some(cells) = modeled {
            draw(id, &cells, ship, &mut cmd);
        } else {
            draw(id, &g.cells, ship, &mut cmd);
        }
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
            if let Some(surface) = world.get::<water::TileSurface>(*child) {
                assert!(world.resource::<Assets<Image>>().contains(&surface.0));
            } else {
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

// Sample the same rest shape and embroidered pattern as the editor rig.
fn rigging() -> (SurfaceBatch, SurfaceBatch) {
    use aether_voxels::harbor;
    let mut sail = SurfaceBatch::default();
    for h in -11..=11 {
        for z in -17..=17 {
            let (x, [r, g, b]) = harbor::sail_tile(h, z);
            let edge = |dy: i32| (x + harbor::sail_tile((h + dy).clamp(-11, 11), z).0) * 0.5;
            sail.quad(
                Vec3::new(-6. + edge(-1), 26.5 + h as f32, z as f32 - 0.5),
                Vec3::Z,
                Vec3::new(edge(1) - edge(-1), 1., 0.),
                [0., 0., 1., 1.],
                Color::srgb_u8(r, g, b).to_linear().to_f32_array(),
            );
        }
    }
    let mut ropes = SurfaceBatch::default();
    harbor::rigging(|_, a, b, sag| line(&mut ropes, a, b, sag));
    for p in &mut sail.positions {
        *p = p.map(|x| x * 2.);
    }
    (sail, ropes)
}
fn line(ropes: &mut SurfaceBatch, a: Vec3, b: Vec3, sag: f32) {
    let point = |u: f32| a.lerp(b, u) - Vec3::Y * (4. * u * (1. - u) * sag);
    for i in 0..24 {
        let start = point(i as f32 / 24.);
        let delta = point((i + 1) as f32 / 24.) - start;
        let (u, v) = delta.normalize().any_orthonormal_pair();
        for side in [u, v] {
            ropes.quad(
                start - side * 0.1,
                side * 0.2,
                delta,
                [0., 0., 1., 1.],
                [1.; 4],
            );
        }
    }
}

#[derive(Component)]
pub struct Mooring;
pub fn moorings(
    mut cmd: Commands,
    ships: Query<(Ref<Grid>, Ref<Transform>), With<grid::Cloudrunner>>,
    islands: Query<(Entity, Ref<Transform>), With<grid::Island>>,
    old: Query<Entity, With<Mooring>>,
    palette: Res<Palette>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok((id, island)) = islands.single() else {
        return;
    };
    let Ok((ship, pose)) = ships.single() else {
        for entity in &old {
            cmd.entity(entity).despawn();
        }
        return;
    };
    if !ship.is_changed() && !pose.is_changed() && !island.is_changed() {
        return;
    }
    for entity in &old {
        cmd.entity(entity).despawn();
    }
    if island
        .compute_affine()
        .inverse()
        .transform_point3(pose.translation)
        .distance(
            aether_voxels::harbor::transform()
                .compute_affine()
                .inverse()
                .transform_point3(Vec3::ZERO),
        )
        > 2.
    {
        return;
    }
    let mut batch = SurfaceBatch::default();
    for (a, b) in aether_voxels::harbor::moorings(&ship.cells, &pose, &island) {
        line(&mut batch, a, b, 3.);
    }
    if !batch.positions.is_empty() {
        cmd.spawn((
            ChildOf(id),
            Mooring,
            Mesh3d(meshes.add(batch.into_mesh())),
            MeshMaterial3d(palette.details[&Rope].clone()),
        ));
    }
}

pub fn immersion(
    mut commands: Commands,
    mut state: ResMut<aether_voxels::immersion::Immersion>,
    camera: Single<(Entity, &Transform), With<FirstPersonPlayer>>,
    grids: Query<(&Grid, &Transform, &FlowState)>,
    time: Res<Time>,
) {
    let (id, cam) = *camera;
    let depth = grids
        .iter()
        .map(|(grid, pose, flow)| {
            let eye = pose
                .compute_affine()
                .inverse()
                .transform_point3(cam.translation);
            water::depth(&grid.cells, &flow.0, eye, time.elapsed_secs())
        })
        .fold(0., f32::max);
    state.update(&mut commands, id, depth);
}

#[test]
fn camera_crossing_transformed_waterline_toggles_fog() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<aether_voxels::immersion::Immersion>()
        .add_systems(Update, immersion);
    let pose = Transform::from_xyz(5., 2., -3.).with_rotation(Quat::from_rotation_y(0.7));
    app.world_mut().spawn((
        Grid {
            cells: [(IVec3::ZERO, BlockKind::Water.into())].into(),
            source: IVec3::ZERO,
        },
        pose,
        FlowState::default(),
    ));
    let eye = app
        .world_mut()
        .spawn((FirstPersonPlayer::default(), Transform::default()))
        .id();
    for (height, wet) in [(1., false), (-0.2, true), (1., false)] {
        app.world_mut()
            .get_mut::<Transform>(eye)
            .unwrap()
            .translation = pose.transform_point(Vec3::Y * height);
        app.update();
        assert_eq!(app.world().get::<DistanceFog>(eye).is_some(), wet);
    }
}
