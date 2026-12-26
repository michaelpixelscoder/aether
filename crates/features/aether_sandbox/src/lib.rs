//! First-person controls, block editing and HUD shared by Sandbox and Shipwright.
pub mod flight;
pub mod grid;
pub use aether_voxels::machines;
mod markers;
pub mod models;
pub mod movement;
pub mod profile;
pub mod ui;
pub use aether_first_person::FirstPersonPlayer;
use aether_voxels::{Block, BlockKind, BlockKind::*, surface::GrainAxis};
use bevy::{
    input::mouse::MouseWheel,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
pub use grid::Grid;
pub use markers::*;
#[derive(Component)]
pub struct SplitFrom(pub Entity);
pub const ITEMS: [BlockKind; 27] = [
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
#[derive(Resource, Clone)]
pub struct Build {
    pub pilot: flight::Pilot,
    pub gravity: f32,
    pub embedded: bool,
    pub exit: bool,
    pub spawn: Vec3,
    /// Placed cell and supporting face, for editors with ownership metadata.
    pub placed: Option<(Entity, IVec3, IVec3)>,
    slots: [BlockKind; 9],
    slot: usize,
    inventory: bool,
    active: bool,
    focus: Option<(BlockKind, IVec3)>,
    count: usize,
    objects: usize,
    mode: &'static str,
    skip: bool,
    touch: bool,
    #[cfg(target_arch = "wasm32")]
    locked: bool,
}
impl Default for Build {
    fn default() -> Self {
        Self {
            pilot: default(),
            gravity: 9.81,
            embedded: false,
            exit: false,
            spawn: grid::SPAWN,
            placed: None,
            slots: ITEMS[..9].try_into().unwrap(),
            slot: 3,
            inventory: false,
            active: false,
            focus: None,
            count: 0,
            objects: 1,
            mode: "Walk",
            skip: false,
            touch: false,
            #[cfg(target_arch = "wasm32")]
            locked: false,
        }
    }
}
pub fn controls(
    mut b: ResMut<Build>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<bevy::input::touch::Touches>,
    mut wheel: MessageReader<MouseWheel>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    b.skip = false;
    if !b.embedded && (touches.any_just_pressed() || keys.just_pressed(KeyCode::F13)) {
        b.touch = true;
        if !b.inventory {
            b.active = true;
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        // Escape can be consumed by the browser before Bevy sees the key.
        let locked = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|doc| doc.pointer_lock_element().is_some());
        if !b.touch && b.locked && !locked {
            b.exit = b.embedded && b.active && !b.inventory && window.focused;
            b.active = false;
        }
        b.locked = locked;
    }
    b.exit |= b.embedded && keys.just_pressed(KeyCode::Escape);
    if !window.focused || b.exit || keys.just_pressed(KeyCode::Escape) {
        b.active = false;
        b.inventory = false;
    } else if keys.just_pressed(KeyCode::KeyE)
        && (b.inventory || b.pilot.station.is_none() && b.pilot.nearby.is_none())
    {
        b.inventory = !b.inventory;
        b.active = b.touch && !b.inventory;
    } else if !b.inventory && !b.active && mouse.just_pressed(MouseButton::Left) {
        b.active = true;
        b.skip = true;
    }
    // E can also board a helm. Mirror the actual inventory state on touch.
    #[cfg(target_arch = "wasm32")]
    if b.touch
        && (keys.just_pressed(KeyCode::KeyE) || keys.just_pressed(KeyCode::Escape))
        && let Some(pad) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|doc| doc.get_element_by_id("touch-controls"))
    {
        let _ = pad.set_attribute(
            "data-inventory",
            if b.inventory { "open" } else { "closed" },
        );
    }
    let grab = if b.active && !b.touch {
        CursorGrabMode::Locked
    } else {
        CursorGrabMode::None
    };
    if cursor.grab_mode != grab {
        cursor.grab_mode = grab;
        cursor.visible = !b.active || b.touch;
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

pub fn edit(
    mut commands: Commands,
    mut build: ResMut<Build>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    player: Single<(&Transform, &movement::Motion), With<FirstPersonPlayer>>,
    states: Query<&flight::State>,
    mut bodies: Query<(Entity, &mut Grid, &mut Transform), Without<FirstPersonPlayer>>,
    mut marker: Single<
        (&mut Transform, &mut Visibility),
        (With<Target>, Without<Grid>, Without<FirstPersonPlayer>),
    >,
) {
    let _time = crate::profile::scope("player.edit");
    build.placed = None;
    if build.pilot.station.is_some() {
        *marker.1 = Visibility::Hidden;
        return;
    }
    let remove = (!build.touch && mouse.just_pressed(MouseButton::Left))
        || (build.touch && keys.just_pressed(KeyCode::KeyZ));
    let place = (!build.touch && mouse.just_pressed(MouseButton::Right))
        || (build.touch && keys.just_pressed(KeyCode::KeyX));
    let pick = (!build.touch && mouse.just_pressed(MouseButton::Middle))
        || (build.touch && keys.just_pressed(KeyCode::KeyP));
    let (cam, motion) = *player;
    let hit = bodies
        .iter()
        .filter_map(|(id, g, t)| {
            aether_voxels::trace_filtered(
                t.rotation.inverse() * (cam.translation - t.translation),
                t.rotation.inverse() * *cam.forward(),
                &g.cells,
                8. * aether_voxels::BLOCKS_PER_METRE,
                |b| !place || !aether_voxels::water::liquid(b),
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
    build.focus = Some((block.kind, p));
    build.count = g.cells.len();
    *marker.0 = machines::highlight(&g.cells, p, *tr);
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
    if pick {
        let index = build.slot;
        build.slots[index] = block.kind;
    } else if remove {
        let (_, mut g, tr) = bodies.get_mut(id).unwrap();
        for part in g.remove(h.cell) {
            let mut child = commands.spawn((part, *tr));
            if let Ok(state) = states.get(id) {
                child.insert(state.detached());
            }
            if build.embedded {
                child.insert(SplitFrom(id));
            }
        }
        if g.cells.is_empty() && !build.embedded {
            commands.entity(id).despawn();
        }
        *marker.1 = Visibility::Hidden;
    } else if place {
        let dest = p + h.normal;
        if occupied(dest) || intersects(dest) {
            return;
        }
        build.placed = Some((id, dest, p));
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
        let shift = if keys.pressed(KeyCode::AltLeft) {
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
#[test]
fn touch_controls_activate_without_grabbing_and_reopen_inventory() {
    let mut app = App::new();
    app.init_resource::<Build>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<bevy::input::touch::Touches>()
        .add_message::<MouseWheel>()
        .add_systems(Update, controls);
    let window = app
        .world_mut()
        .spawn((Window::default(), CursorOptions::default(), PrimaryWindow))
        .id();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::F13);
    app.update();
    assert!(app.world().resource::<Build>().active);
    assert_eq!(
        app.world().get::<CursorOptions>(window).unwrap().grab_mode,
        CursorGrabMode::None
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    assert!(app.world().resource::<Build>().inventory);
    assert!(!app.world().resource::<Build>().active);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    assert!(!app.world().resource::<Build>().inventory);
    assert!(app.world().resource::<Build>().active);
}

#[test]
fn touch_build_actions_do_not_use_ui_mouse_clicks() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(Build {
            active: true,
            touch: true,
            ..default()
        })
        .add_systems(Update, edit);
    let ground = app.world_mut().spawn(grid::meadow()).id();
    app.world_mut().spawn((
        FirstPersonPlayer::default(),
        movement::Motion::default(),
        Transform::from_xyz(0., 2., 6.),
    ));
    app.world_mut()
        .spawn((Target, Visibility::Hidden, Transform::default()));
    let count = app.world().get::<Grid>(ground).unwrap().cells.len();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    assert_eq!(app.world().get::<Grid>(ground).unwrap().cells.len(), count);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyZ);
    app.update();
    assert!(app.world().get::<Grid>(ground).unwrap().cells.len() < count);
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
        .spawn((Target, Visibility::Hidden, Transform::default()));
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

impl Build {
    pub fn mode(&self) -> &str {
        self.mode
    }
    pub fn enter(&mut self, spawn: Vec3) {
        self.pilot = default();
        self.embedded = true;
        self.spawn = spawn;
        self.active = false;
        self.inventory = false;
        self.exit = false;
        #[cfg(target_arch = "wasm32")]
        {
            self.locked = false;
        }
    }
}
