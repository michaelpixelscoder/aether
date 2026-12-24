//! Play uses the same controls and collision grids as standalone Sandbox.
//! Editor bodies stay authoritative for rendering, water and rig simulation.
use super::*;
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
    running: bool,
    snapshot: Option<Snapshot>,
    player: Option<Entity>,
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
    build.enter(spawn);
    if session.player.is_none() {
        let heading = if scenes.island { Vec3::X } else { Vec3::NEG_X };
        let forward = root.rotation * heading;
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
        commands.spawn((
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
            commands.spawn((
                link,
                link.pose(b, *root),
                Grid {
                    source: source(&cells),
                    cells,
                },
            ));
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
// This keeps newly arrived water cells visible and avoids a second island copy.
// The swap itself is not a gameplay edit.
pub(super) fn follow(
    mut bodies: Query<(&mut Body, &Transform), Without<Grid>>,
    mut proxies: Query<(&Link, &mut Grid, &mut Transform), Without<Body>>,
) {
    for (link, mut grid, mut tr) in &mut proxies {
        let (mut body, root) = bodies.get_mut(link.body).unwrap();
        *tr.bypass_change_detection() = link.pose(&body, *root);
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
    mut bodies: Query<(&mut Body, &mut Transform), Without<Grid>>,
    mut grids: Query<(Entity, &mut Grid, Ref<Transform>, &Link)>,
    splits: Query<(Entity, &Grid, &Transform, &SplitFrom), Without<Link>>,
) {
    for (id, mut grid, tr, link) in &mut grids {
        let (mut body, mut root) = bodies.get_mut(link.body).unwrap();
        if link.node.is_none() {
            std::mem::swap(
                &mut grid.bypass_change_detection().cells,
                &mut body.bypass_change_detection().world.blocks,
            );
        }
        // Only a Sandbox grab writes this transform with change detection.
        if tr.is_changed() && !tr.is_added() {
            if let Some(i) = link.node {
                let delta = tr.translation - link.pose(&body, *root).translation;
                let tree = &mut body.editor.tree;
                let parent = tree.local_pose(tree.nodes[i].parent.unwrap());
                tree.nodes[i].part.as_mut().unwrap().pose.translation +=
                    parent.rotation.inverse() * (root.rotation.inverse() * delta);
            } else {
                root.translation = tr.translation;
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
        let i = tree.add(0, "Detached voxels", false);
        tree.nodes[i].part = Some(Box::new(rig::Part {
            pose: Transform::from_translation(
                root.rotation.inverse() * (tr.translation - root.translation),
            )
            .with_rotation(root.rotation.inverse() * tr.rotation),
            voxels: grid.cells.iter().map(|(&p, &b)| (p, b)).collect(),
            ..default()
        }));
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
    #[test]
    fn play_edit_escape_resume_and_reset() {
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
        w.resource_mut::<Session>().start = true;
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
