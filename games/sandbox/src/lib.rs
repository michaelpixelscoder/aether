mod grid;
mod movement;
mod render;
mod ui;
use aether_app::AetherAppPlugin;
use aether_first_person::FirstPersonPlayer;
use aether_voxels::{
    Block, BlockKind, BlockKind::*, surface::GrainAxis, terrain, wind::WindPlugin,
};
use bevy::{
    input::mouse::MouseWheel,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};
use grid::Grid;

pub fn configure(app: &mut App) {
    app.add_plugins(AetherAppPlugin {
        title: "Aether Isles — Skyforge",
    })
    .add_plugins((EguiPlugin::default(), WindPlugin))
    .init_resource::<Build>()
    .add_systems(Update, aether_voxels::water::animate.after(render::rebuild))
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            controls,
            movement::drive,
            edit,
            render::rebuild,
            render::moorings,
            render::indicators,
        )
            .chain(),
    )
    .add_systems(EguiPrimaryContextPass, ui::draw)
    .add_systems(
        PostUpdate,
        aether_voxels::filtering::filter_voxel_textures.after(bevy::asset::AssetEventSystems),
    );
}

const ITEMS: [BlockKind; 27] = [
    Grass,
    Dirt,
    Stone,
    WoodenPlank,
    Trunk,
    StoneWall,
    BrickWall,
    Iron,
    Glass,
    Branch,
    ReinforcedWood,
    ReinforcedStone,
    Path,
    Oak,
    Fir,
    Bush,
    Brass,
    Crystal,
    Water,
    Foam,
    Roof,
    Plaster,
    Lantern,
    Canvas,
    Rope,
    Flower,
    Leaf,
];
#[derive(Resource)]
struct Build {
    slots: [BlockKind; 9],
    slot: usize,
    inventory: bool,
    active: bool,
    focus: Option<BlockKind>,
    count: usize,
    objects: usize,
    mode: &'static str,
    skip: bool,
    #[cfg(target_arch = "wasm32")]
    locked: bool,
}
impl Default for Build {
    fn default() -> Self {
        Self {
            slots: ITEMS[..9].try_into().unwrap(),
            slot: 3,
            inventory: false,
            active: false,
            focus: None,
            count: 0,
            objects: 1,
            mode: "Walk",
            skip: false,
            #[cfg(target_arch = "wasm32")]
            locked: false,
        }
    }
}
fn setup(
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut player = FirstPersonPlayer::default();
    player.pitch = 0.075;
    player.yaw = -std::f32::consts::FRAC_PI_2;
    commands.spawn((
        Camera3d::default(),
        aether_app::skybox::CloudSky::load(&assets),
        Transform::from_translation(grid::SPAWN).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            player.yaw,
            player.pitch,
            0.,
        )),
        player,
        movement::Motion::default(),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 11500.,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.97, -0.48, 0.)),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 560.,
        color: Color::srgb(0.82, 0.89, 1.),
        ..default()
    });
    grid::harbor(&mut commands);
    render::setup(
        &mut images,
        &mut commands,
        &assets,
        &mut meshes,
        &mut materials,
    );
}
fn controls(
    mut b: ResMut<Build>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    b.skip = false;
    #[cfg(target_arch = "wasm32")]
    {
        // Escape can be consumed by the browser before Bevy sees the key.
        let locked = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|doc| doc.pointer_lock_element().is_some());
        if b.locked && !locked {
            b.active = false;
        }
        b.locked = locked;
    }
    if !window.focused || keys.just_pressed(KeyCode::Escape) {
        b.active = false;
        b.inventory = false;
    } else if keys.just_pressed(KeyCode::KeyE) {
        b.inventory = !b.inventory;
        b.active = false;
    } else if !b.inventory && !b.active && mouse.just_pressed(MouseButton::Left) {
        b.active = true;
        b.skip = true;
    }
    let grab = if b.active {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    if cursor.grab_mode != grab {
        cursor.grab_mode = grab;
        cursor.visible = !b.active;
    }
    for (i, &key) in BlockKind::KEYS[..9].iter().enumerate() {
        if keys.just_pressed(key) {
            b.slot = i;
        }
    }
    for event in wheel.read() {
        if event.y != 0. && !b.inventory {
            b.slot = (b.slot as i32 - event.y.signum() as i32).rem_euclid(9) as usize;
        }
    }
}

fn edit(
    mut commands: Commands,
    mut build: ResMut<Build>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    player: Single<(&Transform, &movement::Motion), With<FirstPersonPlayer>>,
    mut bodies: Query<(Entity, &mut Grid, &mut Transform), Without<FirstPersonPlayer>>,
    mut marker: Single<
        (&mut Transform, &mut Visibility),
        (
            With<render::Target>,
            Without<Grid>,
            Without<FirstPersonPlayer>,
        ),
    >,
) {
    let (cam, motion) = *player;
    let hit = bodies
        .iter()
        .filter_map(|(id, g, t)| {
            aether_voxels::trace_filtered(
                t.rotation.inverse() * (cam.translation - t.translation),
                t.rotation.inverse() * *cam.forward(),
                &g.cells,
                8.,
                |b| !mouse.just_pressed(MouseButton::Right) || !aether_voxels::water::liquid(b),
            )
            .map(|(d, h)| (d, id, h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    build.objects = bodies.iter().count();
    build.focus = None;
    *marker.1 = Visibility::Hidden;
    let Some((_, id, h)) = hit else { return };
    let (_, g, tr) = bodies.get(id).unwrap();
    let p = h.cell;
    let block = g.cells[&h.cell];
    build.focus = Some(block.kind);
    build.count = g.cells.len();
    marker.0.translation = tr.transform_point(p.as_vec3());
    marker.0.rotation = tr.rotation;
    *marker.1 = Visibility::Visible;
    if !build.active || build.skip {
        return;
    }
    let occupied = |q: IVec3| {
        bodies.iter().any(|(other, body, t)| {
            other != id
                && body.cells.contains_key(
                    &(t.rotation.inverse() * (tr.transform_point(q.as_vec3()) - t.translation))
                        .round()
                        .as_ivec3(),
                )
        })
    };
    let intersects = |q: IVec3| {
        movement::overlaps(
            tr.rotation.inverse() * (cam.translation - tr.translation),
            motion.eye,
            q,
        )
    };
    if mouse.just_pressed(MouseButton::Middle) {
        let index = build.slot;
        build.slots[index] = block.kind;
    } else if mouse.just_pressed(MouseButton::Left) {
        let (_, mut g, tr) = bodies.get_mut(id).unwrap();
        for part in g.remove(h.cell) {
            commands.spawn((part, *tr));
        }
        if g.cells.is_empty() {
            commands.entity(id).despawn();
        }
        *marker.1 = Visibility::Hidden;
    } else if mouse.just_pressed(MouseButton::Right) {
        let dest = p + h.normal;
        if occupied(dest) || intersects(dest) {
            return;
        }
        let kind = build.slots[build.slot];
        let axis = if block.kind == kind {
            block.axis
        } else if h.normal.y != 0 {
            GrainAxis::Y
        } else if h.normal.z != 0 {
            GrainAxis::Z
        } else {
            GrainAxis::X
        };
        bodies
            .get_mut(id)
            .unwrap()
            .1
            .cells
            .insert(h.cell + h.normal, Block { kind, axis });
    } else if keys.just_pressed(KeyCode::KeyG) {
        let shift = if keys.pressed(KeyCode::ShiftLeft) {
            -h.normal
        } else {
            h.normal
        };
        if g.cells.keys().any(|c| {
            let q = *c + shift;
            occupied(q) || intersects(q)
        }) {
            return;
        }
        let delta = tr.rotation * shift.as_vec3();
        bodies.get_mut(id).unwrap().2.translation += delta;
    }
}
pub fn run() {
    let mut app = App::new();
    configure(&mut app);
    app.run();
}

#[cfg(not(target_arch = "wasm32"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aether_register_game(app: *mut App) {
    let app = unsafe { app.as_mut() }.expect("game loader passed a null app pointer");
    configure(app);
}

#[test]
fn detached_brick_moves_and_accepts_new_blocks_independently() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(Build {
            active: true,
            ..default()
        })
        .add_systems(Update, edit);
    let ground = app.world_mut().spawn(grid::meadow()).id();
    let eye = app
        .world_mut()
        .spawn((
            FirstPersonPlayer::default(),
            movement::Motion::default(),
            Transform::from_xyz(0., 2., 6.),
        ))
        .id();
    app.world_mut()
        .spawn((render::Target, Visibility::Hidden, Transform::default()));
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    app.world_mut()
        .get_mut::<Transform>(eye)
        .unwrap()
        .translation
        .y = 3.;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyG);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    let world = app.world_mut();
    let mut q = world.query::<(Entity, &Grid, &Transform)>();
    assert_eq!(q.iter(world).count(), 2);
    let (_, piece, tr) = q.iter(world).find(|(id, _, _)| *id != ground).unwrap();
    assert_eq!(tr.translation, Vec3::Z);
    assert_eq!(piece.cells.len(), 2);
    assert_eq!(piece.cells[&IVec3::new(0, 3, 1)].kind, WoodenPlank);
    assert_eq!(
        world.get::<Transform>(ground).unwrap().translation,
        Vec3::ZERO
    );
}

#[test]
fn inventory_is_the_union_of_both_editor_palettes() {
    use std::collections::HashSet;
    let items = HashSet::from(ITEMS);
    assert_eq!(items.len(), ITEMS.len());
    assert_eq!(
        items,
        BlockKind::ALL
            .into_iter()
            .chain(aether_voxels::harbor::PALETTE)
            .collect()
    );
}
