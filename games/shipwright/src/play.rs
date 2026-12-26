//! Play uses the same controls and collision grids as standalone Sandbox.
//! Editor bodies stay authoritative for rendering, water and rig simulation.
use super::*;
use aether_sandbox::flight::{Fixed, State};
use aether_sandbox::{Build, FirstPersonPlayer, Grid, Line, SplitFrom, Target, movement::Motion};

struct Snapshot {
    bodies: Vec<(Entity, Body, Transform)>,
    selection: Selection,
    simulation: rig::Simulation,
    water: water::Water,
    orbit: OrbitCamera,
    views: objects::EditViews,
    daylight: (f32, bool),
    island: bool,
    time: f32,
}
#[derive(Resource, Default)]
pub(super) struct Session {
    pub start: bool,
    pub reset: bool,
    pub running: bool,
    snapshot: Option<Snapshot>,
    player: Option<Entity>,
    last_station: Option<(Entity, usize)>,
    view: Option<(Transform, Projection, DebugState)>,
}
impl Session {
    pub fn has_snapshot(&self) -> bool {
        self.snapshot.is_some()
    }
}
pub(super) fn playing(s: Res<Session>) -> bool {
    s.running
}
pub(super) fn editing(s: Res<Session>) -> bool {
    !s.running
}

#[derive(Component, Clone, Copy)]
pub(super) struct Link {
    body: Entity,
    node: Option<usize>,
}
impl Link {
    fn pose(self, b: &Body, root: Transform) -> Transform {
        self.node
            .map_or(root, |i| root * b.editor.tree.local_pose(i))
    }
}
pub(super) fn markers(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    aether_sandbox::markers(&mut commands, &mut meshes, &mut materials);
}
fn source(cells: &HashMap<IVec3, Block>) -> IVec3 {
    if cells.contains_key(&IVec3::ZERO) {
        IVec3::ZERO
    } else {
        cells
            .keys()
            .min_by_key(|p| p.length_squared())
            .copied()
            .unwrap_or_default()
    }
}
// Only face-connected cells on a dynamic grid can share commands.
// Keep the largest component in the original node so its identity survives.
fn separate_machines(editor: &mut EditorState) {
    let tree = &mut editor.tree;
    for i in 0..tree.nodes.len() {
        let Some(part) = tree.nodes[i].part.as_ref() else {
            continue;
        };
        if !part.dynamic || part.voxels.is_empty() {
            continue;
        }
        let cells = part.voxels.iter().copied().collect();
        if aether_sandbox::machines::detect(&cells).is_empty() {
            continue;
        }
        let mut grid = Grid {
            source: source(&cells),
            cells,
        };
        let mut pieces = grid.separate();
        if pieces.is_empty() {
            continue;
        }
        for piece in &mut pieces {
            if piece.cells.len() > grid.cells.len() {
                std::mem::swap(piece, &mut grid);
            }
        }
        let parent = tree.nodes[i].parent.unwrap();
        let original = tree.nodes[i].part.as_mut().unwrap();
        original.voxels = grid.cells.into_iter().collect();
        let pose = original.pose;
        let velocity = original.velocity;
        let flight = original.flight.map(State::detached);
        original.flight = flight;
        for piece in pieces {
            let child = tree.add(parent, "Detached voxels", false);
            tree.nodes[child].part = Some(Box::new(rig::Part {
                dynamic: true,
                pose,
                velocity,
                flight,
                voxels: piece.cells.into_iter().collect(),
                ..default()
            }));
        }
        editor.undo.clear();
        editor.redo.clear();
    }
}

pub(super) fn transition(
    mut commands: Commands,
    mut session: ResMut<Session>,
    mut studio: ResMut<studio::Studio>,
    mut views: ResMut<objects::EditViews>,
    mut build: ResMut<Build>,
    scenes: Res<harbor::Scenes>,
    mut selection: ResMut<Selection>,
    mut bodies: Query<(Entity, &mut Body, &mut Transform), Without<OrbitCamera>>,
    mut camera: Single<(&mut Camera, &mut OrbitCamera, &Transform, &mut Projection)>,
    mut sim: ResMut<rig::Simulation>,
    mut water: ResMut<water::Water>,
    mut debug: ResMut<DebugState>,
    mut ghost: Single<&mut Visibility, With<HoverGhost>>,
    mut status: ResMut<BlueprintStatus>,
    time: Res<Time>,
) {
    let _time = aether_sandbox::profile::scope("play.transition");
    if session.running {
        return;
    }
    let switched = session
        .snapshot
        .as_ref()
        .is_some_and(|s| s.island != scenes.island);
    if std::mem::take(&mut session.reset) || switched {
        if let Some(player) = session.player.take() {
            commands.entity(player).despawn();
        }
        *build = default();
        if let Some(saved) = session.snapshot.take()
            && !switched
        {
            for (id, mut original, pose) in saved.bodies {
                let (_, mut body, mut tr) = bodies.get_mut(id).unwrap();
                // Both voxel mesh caches key off revision, including after a reset.
                original.world.revision = body.world.revision + 1;
                *body = original;
                *tr = pose;
            }
            *selection = saved.selection;
            *sim = saved.simulation;
            *water = saved.water;
            if saved.island {
                water.resume(
                    bodies.get(selection.island).unwrap().1.world.revision,
                    time.elapsed_secs() - saved.time,
                );
            }
            *camera.1 = saved.orbit;
            *views = saved.views;
            (studio.hour, studio.cycle) = saved.daylight;
            status.0 = "Restored pre-play scene".into();
        }
        return;
    }
    if !std::mem::take(&mut session.start) {
        return;
    }
    if session.snapshot.is_none() {
        session.snapshot = Some(Snapshot {
            bodies: bodies
                .iter()
                .filter(|(id, _, _)| scenes.island || *id == selection.ship)
                .map(|(id, b, t)| (id, b.clone(), *t))
                .collect(),
            selection: selection.clone(),
            simulation: sim.clone(),
            water: water.clone(),
            orbit: *camera.1,
            views: views.clone(),
            daylight: (studio.hour, studio.cycle),
            island: scenes.island,
            time: time.elapsed_secs(),
        });
    }
    for (id, mut body, _) in &mut bodies {
        if scenes.island || id == selection.ship {
            separate_machines(&mut body.editor);
        }
    }
    let (_, body, root) = bodies
        .get(if scenes.island {
            selection.island
        } else {
            selection.ship
        })
        .unwrap();
    let mut local = if scenes.island {
        aether_sandbox::grid::SPAWN
    } else {
        Vec3::new(0., 19.5 + aether_sandbox::movement::STAND, 6.)
    };
    // A custom blueprint may have no deck at the default spawn.
    let below = local.round().as_ivec3();
    if !(1..=12).any(|i| {
        body.world
            .blocks
            .get(&(below - IVec3::Y * i))
            .is_some_and(|b| !water::liquid(b))
    }) && let Some((cell, _)) = body
        .world
        .blocks
        .iter()
        .filter(|(_, b)| !water::liquid(b))
        .min_by_key(|(cell, _)| (**cell - below).length_squared())
    {
        local = cell.as_vec3() + Vec3::Y * (0.5 + aether_sandbox::movement::STAND);
    }
    // Prefer the pier or deck, moving up if it has been built over.
    for _ in 0..128 {
        if !aether_sandbox::movement::intersects_grid(
            local,
            aether_sandbox::movement::STAND,
            &body.world.blocks,
        ) {
            break;
        }
        local.y += 1.;
    }
    let spawn = root.transform_point(local);
    let active = selection.active;
    let station = bodies
        .iter()
        .filter(|(id, _, _)| scenes.island || *id == selection.ship)
        .flat_map(|(id, b, t)| {
            b.editor
                .tree
                .nodes
                .iter()
                .enumerate()
                .filter_map(move |(i, n)| {
                    let part = n.part.as_ref()?;
                    if !part.dynamic || part.voxels.is_empty() {
                        return None;
                    }
                    let cells = part.voxels.iter().copied().collect();
                    let station =
                        aether_sandbox::machines::detect(&cells)
                            .into_iter()
                            .find(|m| {
                                matches!(
                                    m.kind,
                                    aether_sandbox::machines::Kind::Helm
                                        | aether_sandbox::machines::Kind::Seat
                                )
                            })?;
                    let frame = *t * b.editor.tree.local_pose(i);
                    let f = station.face.as_vec3();
                    let pos = station.base.as_vec3() - f * 5.
                        + Vec3::Y * (0.51 + aether_sandbox::movement::STAND);
                    Some((
                        id == active && b.editor.tree.focus == i,
                        frame.transform_point(pos),
                        frame.rotation * f,
                    ))
                })
        })
        .find(|s| s.0)
        .or_else(|| {
            if active != selection.ship {
                return None;
            }
            let (_, ship, frame) = bodies.get(selection.ship).ok()?;
            let helm = aether_sandbox::flight::Bus::inspect(&ship.world.blocks).station()?;
            let f = helm.face.as_vec3();
            let pos =
                helm.base.as_vec3() - 5. * f + Vec3::Y * (aether_sandbox::movement::STAND - 0.49);
            Some((true, frame.transform_point(pos), frame.rotation * f))
        });
    let spawn = station.map_or(spawn, |s| s.1);
    build.gravity = sim.gravity;
    build.enter(spawn);
    // Resuming keeps the player in place unless a different vehicle was selected.
    let target = station.map(|_| (active, bodies.get(active).unwrap().1.editor.tree.focus));
    if target.is_some()
        && target != session.last_station
        && let Some(old) = session.player.take()
    {
        commands.entity(old).despawn();
    }
    session.last_station = target;
    if session.player.is_none() {
        let heading = if scenes.island { Vec3::X } else { Vec3::NEG_X };
        let forward = station.map_or(root.rotation * heading, |s| s.2);
        let yaw = (-forward.x).atan2(-forward.z);
        let ctrl = FirstPersonPlayer {
            yaw,
            pitch: -0.08,
            ..default()
        };
        let tr = Transform::from_translation(spawn).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            yaw,
            ctrl.pitch,
            0.,
        ));
        session.player = Some(commands.spawn((ctrl, Motion::default(), tr)).id());
    }
    for (id, b, root) in bodies.iter() {
        if !scenes.island && id != selection.ship {
            continue;
        }
        let mut main = commands.spawn((
            Link {
                body: id,
                node: None,
            },
            *root,
            Grid {
                source: source(&b.world.blocks),
                cells: default(),
            },
        ));
        if id == selection.island {
            main.insert(Fixed);
        } else if let Some(state) = b.editor.flight {
            main.insert(state);
        }
        let main_id = main.id();
        for (i, n) in b.editor.tree.nodes.iter().enumerate() {
            let Some(p) = &n.part else { continue };
            if p.voxels.is_empty() {
                continue;
            }
            let link = Link {
                body: id,
                node: Some(i),
            };
            let cells = p.voxels.iter().copied().collect();
            let mut proxy = commands.spawn((
                link,
                link.pose(b, *root),
                Grid {
                    source: source(&cells),
                    cells,
                },
            ));
            if id == selection.ship {
                proxy.insert(aether_sandbox::flight::CarriedBy(main_id));
            }
            if !p.dynamic {
                proxy.insert(Fixed);
            } else if let Some(state) = p.flight {
                proxy.insert(state);
            }
        }
    }
    session.view = Some((*camera.2, camera.3.clone(), *debug));
    camera.0.viewport = None;
    *camera.3 = Projection::Perspective(PerspectiveProjection::default());
    *debug = default();
    **ghost = Visibility::Hidden;
    sim.running = true;
    session.running = true;
}

// Lend the actual grid to the Sandbox systems until apply hands it back.
// The island proxy also shares the solver field without copying the terrain.
// The swap itself is not a gameplay edit.
pub(super) fn follow(
    water: Res<water::Water>,
    mut commands: Commands,
    selection: Res<Selection>,
    mut bodies: Query<(&mut Body, &Transform), Without<Grid>>,
    mut proxies: Query<
        (
            Entity,
            &Link,
            &mut Grid,
            &mut Transform,
            Option<&mut State>,
            Option<&aether_voxels::water::Field>,
        ),
        Without<Body>,
    >,
) {
    for (id, link, mut grid, mut tr, state, field) in &mut proxies {
        if link.body == selection.island
            && link.node.is_none()
            && field.is_none_or(|f| !std::sync::Arc::ptr_eq(&f.0, &water.field.0))
        {
            commands.entity(id).insert(water.field.clone());
        }
        let (mut body, root) = bodies.get_mut(link.body).unwrap();
        *tr.bypass_change_detection() = link.pose(&body, *root);
        // Rope constraints can change velocity after the last flight step.
        if let (Some(i), Some(mut state)) = (link.node, state)
            && let Some(part) = &body.editor.tree.nodes[i].part
        {
            state.velocity = root.rotation * part.velocity / aether_voxels::BLOCKS_PER_METRE;
        }
        if link.node.is_none() {
            std::mem::swap(
                &mut grid.bypass_change_detection().cells,
                &mut body.bypass_change_detection().world.blocks,
            );
        }
    }
}
pub(super) fn apply(
    mut commands: Commands,
    build: Res<Build>,
    flights: Query<&State>,
    mut bodies: Query<(&mut Body, &mut Transform), Without<Grid>>,
    mut grids: Query<(Entity, &mut Grid, Ref<Transform>, &Link)>,
    splits: Query<(Entity, &Grid, &Transform, &SplitFrom), Without<Link>>,
) {
    let _time = aether_sandbox::profile::scope("play.writeback");
    if let Some((vehicle, _)) = build.pilot.station
        && let Ok((_, _, _, link)) = grids.get(vehicle)
        && link.node.is_none()
    {
        for (mut body, _) in &mut bodies {
            let tree = &mut body.editor.tree;
            for i in 0..tree.nodes.len() {
                let n = &tree.nodes[i];
                if matches!(n.name.as_str(), "Bow mooring" | "Stern mooring")
                    && n.part
                        .as_ref()
                        .is_some_and(|p| p.pins[1].is_some_and(|pin| pin.body == link.body))
                {
                    tree.bind(i, 1, None);
                }
            }
        }
    }
    for (id, mut grid, tr, link) in &mut grids {
        let (mut body, mut root) = bodies.get_mut(link.body).unwrap();
        if link.node.is_none() {
            std::mem::swap(
                &mut grid.bypass_change_detection().cells,
                &mut body.bypass_change_detection().world.blocks,
            );
        }
        if let Some(i) = link.node {
            let frame = *root
                * body
                    .editor
                    .tree
                    .local_pose(body.editor.tree.nodes[i].parent.unwrap());
            let part = body.editor.tree.nodes[i].part.as_mut().unwrap();
            part.flight = flights.get(id).ok().copied();
            if let Some(state) = part.flight {
                part.velocity =
                    root.rotation.inverse() * state.velocity * aether_voxels::BLOCKS_PER_METRE;
            }
            if tr.is_changed() && (!tr.is_added() || part.flight.is_some()) {
                part.pose.translation =
                    frame.rotation.inverse() * (tr.translation - frame.translation);
                part.pose.rotation = (frame.rotation.inverse() * tr.rotation).normalize();
            }
        } else {
            body.editor.flight = flights.get(id).ok().copied();
            if tr.is_changed() {
                *root = *tr;
            }
        }
        if !grid.is_changed() || grid.is_added() {
            continue;
        }
        let Body { world, editor, .. } = &mut *body;
        // Pre-play history remains in the snapshot. Old cell edits cannot
        // safely be replayed across a sandbox split.
        editor.undo.clear();
        editor.redo.clear();
        let tree = &mut editor.tree;
        tree.clear();
        if let Some(i) = link.node {
            if grid.cells.is_empty() {
                tree.nodes[i].part = None;
                if tree.focus == i {
                    tree.deselect();
                }
                commands.entity(id).despawn();
            } else {
                tree.nodes[i].part.as_mut().unwrap().voxels =
                    grid.cells.iter().map(|(&p, &b)| (p, b)).collect();
            }
        } else {
            if let Some((placed, p, base)) = build.placed
                && placed == id
            {
                tree.owners.insert(p, tree.owner(base));
            } else {
                tree.owners.retain(|p, _| world.blocks.contains_key(p));
            }
            world.revision += 1;
            tree.refresh(world);
        }
    }
    for (id, grid, tr, source) in &splits {
        let Ok((_, _, _, link)) = grids.get(source.0) else {
            continue;
        };
        let (mut body, root) = bodies.get_mut(link.body).unwrap();
        let tree = &mut body.editor.tree;
        let parent = link.node.and_then(|i| tree.nodes[i].part.as_ref());
        let dynamic = parent.is_some_and(|p| p.dynamic);
        let velocity = parent.map_or(Vec3::ZERO, |p| p.velocity);
        let i = tree.add(0, "Detached voxels", false);
        tree.nodes[i].part = Some(Box::new(rig::Part {
            dynamic,
            velocity,
            flight: flights.get(id).ok().copied(),
            pose: Transform::from_translation(
                root.rotation.inverse() * (tr.translation - root.translation),
            )
            .with_rotation(root.rotation.inverse() * tr.rotation),
            voxels: grid.cells.iter().map(|(&p, &b)| (p, b)).collect(),
            ..default()
        }));
        if !dynamic {
            commands.entity(id).insert(Fixed);
        }
        commands.entity(id).remove::<SplitFrom>().insert(Link {
            body: link.body,
            node: Some(i),
        });
    }
}
pub(super) fn finish(
    mut commands: Commands,
    mut session: ResMut<Session>,
    build: Res<Build>,
    player: Single<&Transform, With<FirstPersonPlayer>>,
    mut camera: Single<
        (&mut Transform, &mut Projection),
        (With<OrbitCamera>, Without<FirstPersonPlayer>),
    >,
    proxies: Query<Entity, With<Grid>>,
    mut markers: Query<&mut Visibility, Or<(With<Target>, With<Line>)>>,
    mut sim: ResMut<rig::Simulation>,
    mut debug: ResMut<DebugState>,
) {
    if !build.exit {
        *camera.0 = **player;
        return;
    }
    for id in &proxies {
        commands.entity(id).despawn();
    }
    for mut v in &mut markers {
        *v = Visibility::Hidden;
    }
    let (pose, projection, prior) = session.view.take().unwrap();
    *camera.0 = pose;
    *camera.1 = projection;
    *debug = prior;
    sim.running = false;
    session.running = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    include!("harbor_profile.rs");
    fn scene() -> (App, Entity, Entity, Transform) {
        let mut app = App::new();
        app.init_resource::<Session>()
            .init_resource::<studio::Studio>()
            .init_resource::<objects::EditViews>()
            .init_resource::<Build>()
            .init_resource::<Time>()
            .init_resource::<harbor::Scenes>()
            .init_resource::<water::Water>()
            .init_resource::<rig::Simulation>()
            .init_resource::<DebugState>()
            .init_resource::<BlueprintStatus>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<bevy::input::touch::Touches>()
            .add_message::<bevy::input::touch::TouchInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<MouseWheel>()
            .add_message::<MouseMotion>()
            .add_systems(
                Update,
                (
                    transition,
                    (
                        aether_sandbox::controls,
                        follow,
                        aether_sandbox::flight::scan,
                        aether_sandbox::flight::update,
                        aether_sandbox::movement::drive,
                        aether_sandbox::edit,
                        aether_sandbox::indicators,
                        apply,
                        finish,
                    )
                        .chain()
                        .run_if(playing),
                )
                    .chain(),
            );
        let w = app.world_mut();
        w.spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ));
        w.spawn((HoverGhost, Visibility::Hidden));
        w.spawn((Target, Transform::default(), Visibility::Hidden));
        w.spawn((Line, Transform::default(), Visibility::Hidden));
        let orbit = Transform::from_xyz(31., 32., 33.);
        let camera = w
            .spawn((
                Camera::default(),
                Projection::default(),
                OrbitCamera {
                    yaw: 0.,
                    pitch: 0.,
                    radius: 50.,
                    center: Vec3::ZERO,
                    target_radius: 50.,
                },
                orbit,
            ))
            .id();
        let mut body = Body {
            world: VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into()),
            editor: EditorState {
                tree: hierarchy::Tree::new("Ship", "Deck"),
                ..default()
            },
            palette: &BlockKind::ALL,
        };
        body.world
            .blocks
            .insert(IVec3::X, BlockKind::WoodenPlank.into());
        let p = IVec3::new(0, 0, -2);
        body.world.blocks.insert(p, BlockKind::Iron.into());
        body.world
            .blocks
            .insert(IVec3::NEG_Z, BlockKind::Stone.into());
        let ship = w.spawn((body, Transform::IDENTITY)).id();
        w.insert_resource(Selection {
            ship,
            island: Entity::PLACEHOLDER,
            active: ship,
            hovered: None,
            editing: false,
        });
        (app, ship, camera, orbit)
    }

    #[test]
    fn disconnected_engine_cannot_lift_the_helm() {
        use aether_sandbox::{flight::Bus, machines::Kind};
        let (mut app, ship, _, _) = scene();
        let mut body = app.world_mut().get_mut::<Body>(ship).unwrap();
        let mut voxels = Kind::Helm.footprint(IVec3::ZERO, IVec3::X);
        voxels.extend(Kind::Gravity.footprint(IVec3::X * 8, IVec3::X));
        body.editor.tree.attach(
            "Pieces",
            rig::Part {
                dynamic: true,
                voxels,
                ..default()
            },
            false,
        );
        separate_machines(&mut body.editor);
        let parts: Vec<_> = body
            .editor
            .tree
            .nodes
            .iter()
            .filter_map(|n| n.part.as_ref())
            .collect();
        assert_eq!(parts.len(), 2);
        for part in parts {
            let bus = Bus::inspect(&part.voxels.iter().copied().collect());
            assert_eq!(bus.station().is_some(), bus.lift == 0.);
        }
    }

    #[test]
    fn cloudrunner_can_launch_from_its_own_helm() {
        let (mut app, ship, _, _) = scene();
        let w = app.world_mut();
        let (world, tree) = cloudrunner::build();
        let mut hull = w.get_mut::<Body>(ship).unwrap();
        hull.world = world;
        hull.editor.tree = tree;
        w.resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
        w.resource_mut::<Session>().start = true;
        app.update();
        assert!(app.world().resource::<Build>().pilot.nearby.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<Build>().pilot.station.is_some());
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        input.press(KeyCode::Space);
        input.press(KeyCode::KeyW);
        for _ in 0..40 {
            app.update();
        }
        let pose = app.world().get::<Transform>(ship).unwrap();
        assert!(
            pose.translation.y > 1. && pose.translation.x < -0.2,
            "{pose:?}"
        );
    }

    #[test]
    fn fly_escape_resume_and_reset() {
        let (mut app, ship, _, _) = scene();
        let start = Vec3::new(0., 30., 50.);
        let w = app.world_mut();
        w.get_mut::<Body>(ship).unwrap().editor.tree.attach(
            "Skiff",
            rig::Part {
                dynamic: true,
                pose: Transform::from_translation(start),
                voxels: aether_sandbox::machines::skiff().into_iter().collect(),
                ..default()
            },
            false,
        );
        w.resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
        w.resource_mut::<Session>().start = true;
        app.update();
        assert!(app.world().resource::<Build>().pilot.nearby.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key)
        };
        press(&mut app, KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<Build>().pilot.station.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        press(&mut app, KeyCode::Space);
        press(&mut app, KeyCode::KeyW);
        for _ in 0..40 {
            app.update();
        }
        press(&mut app, KeyCode::Escape);
        app.update();
        let position = |app: &App| {
            app.world()
                .get::<Body>(ship)
                .unwrap()
                .editor
                .tree
                .nodes
                .last()
                .unwrap()
                .part
                .as_ref()
                .unwrap()
                .pose
                .translation
        };
        let end = position(&app);
        assert!(end.x > start.x + 1. && end.y > start.y + 1., "{end}");
        assert!(!app.world().resource::<Session>().running);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().resource_mut::<Session>().start = true;
        app.update();
        assert!(position(&app).distance(end) < 1.);
        press(&mut app, KeyCode::Escape);
        app.update();
        app.world_mut().resource_mut::<Session>().reset = true;
        app.update();
        assert_eq!(position(&app), start);
    }

    #[test]
    fn play_edit_escape_resume_and_reset() {
        let (mut app, ship, camera, orbit) = scene();
        app.world_mut().resource_mut::<Session>().start = true;
        app.update();
        let player = app.world().resource::<Session>().player.unwrap();
        assert!(app.world().resource::<Session>().running);
        let eye = Transform::from_xyz(0., 0., 4.);
        *app.world_mut().get_mut::<Transform>(player).unwrap() = eye;
        app.world_mut()
            .get_mut::<FirstPersonPlayer>(player)
            .unwrap()
            .yaw = 0.;
        let click = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
            app.update();
        };
        click(&mut app);
        click(&mut app);
        assert!(
            !app.world()
                .get::<Body>(ship)
                .unwrap()
                .world
                .blocks
                .contains_key(&IVec3::ZERO)
        );
        assert_eq!(
            app.world()
                .get::<Body>(ship)
                .unwrap()
                .editor
                .tree
                .nodes
                .len(),
            3
        );
        let escape = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            assert!(!app.world().resource::<Session>().running);
        };
        escape(&mut app);
        assert_eq!(
            app.world().get::<Transform>(camera).unwrap().translation,
            orbit.translation
        );
        assert!(
            !app.world()
                .get::<Body>(ship)
                .unwrap()
                .world
                .blocks
                .contains_key(&IVec3::ZERO)
        );
        app.world_mut().resource_mut::<Session>().start = true;
        app.update();
        assert_eq!(app.world().resource::<Session>().player, Some(player));
        assert_eq!(
            app.world().get::<Transform>(camera).unwrap().translation,
            eye.translation
        );
        escape(&mut app);
        app.world_mut().resource_mut::<Session>().reset = true;
        app.update();
        assert!(
            app.world()
                .get::<Body>(ship)
                .unwrap()
                .world
                .blocks
                .contains_key(&IVec3::ZERO)
        );
        assert_eq!(
            app.world()
                .get::<Body>(ship)
                .unwrap()
                .editor
                .tree
                .nodes
                .len(),
            2
        );
        assert!(!app.world().resource::<Session>().has_snapshot());
        assert!(app.world().get::<FirstPersonPlayer>(player).is_none());
    }
}
