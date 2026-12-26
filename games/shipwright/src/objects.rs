//! Object identity, selection, and local-space picking. No voxel data is
//! moved or duplicated when the user changes selection.
use super::*;

#[derive(Component, Clone)]
pub(super) struct Body {
    pub world: VoxelWorld,
    pub editor: EditorState,
    pub palette: &'static [BlockKind],
}

#[derive(Resource, Clone)]
pub(super) struct Selection {
    pub ship: Entity,
    pub island: Entity,
    pub active: Entity,
    pub editing: bool,
    pub hovered: Option<Entity>,
}

pub(super) fn spawn(mut commands: Commands) {
    let (world, tree) = cloudrunner::build();
    let ship = commands
        .spawn((
            Body {
                world,
                editor: EditorState { tree, ..default() },

                palette: &BlockKind::ALL,
            },
            Visibility::Inherited,
            Transform::IDENTITY,
        ))
        .id();
    // Materialize the island only on the first visit to the harbor.
    let island = commands
        .spawn((Visibility::Inherited, harbor::transform()))
        .id();
    commands.insert_resource(Selection {
        ship,
        island,
        active: ship,
        editing: true,
        hovered: None,
    });
}

pub(super) fn mode(
    mut studio: ResMut<studio::Studio>,
    scenes: Res<harbor::Scenes>,
    mut selection: ResMut<Selection>,
    mut debug: ResMut<DebugState>,
    mut commands: Commands,
    bodies: Query<(&Body, &Transform)>,
    mut views: ResMut<EditViews>,
    mut camera: Query<&mut OrbitCamera>,
    mut status: ResMut<BlueprintStatus>,
) {
    if scenes.is_changed() {
        if scenes.island && bodies.get(selection.island).is_err() {
            commands.entity(selection.island).insert(harbor::body());
        }
        selection.active = if scenes.island {
            selection.island
        } else {
            selection.ship
        };
        selection.editing = !scenes.island;
        selection.hovered = None;
        status.0.clear();
        return;
    }
    if std::mem::take(&mut studio.toggle) {
        let machine = studio.machine;
        studio.cancel();
        selection.editing = !selection.editing;
        if selection.editing {
            studio.machine = machine;
        }
        selection.hovered = None;
        if scenes.island
            && let Ok(mut orbit) = camera.single_mut()
        {
            if selection.editing {
                let (body, pose) = bodies.get(selection.active).unwrap();
                views.enter(selection.active, body, pose, &mut orbit);
                if body.editor.tree.focus != 0 {
                    studio.focus_edit();
                }
            } else {
                views.leave(&mut orbit);
            }
        }
        if !selection.editing {
            debug.samples = false;
        }
    }
}

// Grid traversal for unit cubes centered at integer coordinates. The local
// transforms are rigid, so distances remain comparable between entities.
#[cfg(test)]
pub(super) use aether_voxels::trace;
pub(super) fn pick<'a>(
    origin: Vec3,
    direction: Vec3,
    objects: impl Iterator<Item = (Entity, &'a Body, &'a Transform)>,
    through_water: bool,
) -> Option<(Entity, Hit)> {
    objects
        .filter_map(|(id, body, t)| {
            let inverse = t.rotation.inverse();
            aether_voxels::trace_filtered(
                inverse * (origin - t.translation),
                inverse * direction,
                &body.world.blocks,
                2000.,
                |b| !through_water || !water::liquid(b),
            )
            .map(|(d, h)| (d, id, h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id, h)| (id, h))
}

// Harbor object mode has an overview independent of each body's editing view.
#[derive(Resource, Default, Clone)]
pub(super) struct EditViews {
    overview: Option<(Entity, OrbitCamera)>,
    views: HashMap<Entity, OrbitCamera>,
}
impl EditViews {
    pub fn leave(&mut self, camera: &mut OrbitCamera) {
        if let Some((id, overview)) = self.overview.take() {
            self.views.insert(id, std::mem::replace(camera, overview));
        }
    }

    fn enter(&mut self, id: Entity, body: &Body, transform: &Transform, camera: &mut OrbitCamera) {
        let view = self.views.remove(&id).unwrap_or_else(|| {
            let mut view = *camera;
            view.frame(&body.world, transform);
            view
        });
        self.overview = Some((id, std::mem::replace(camera, view)));
    }
}

impl OrbitCamera {
    pub fn frame(&mut self, world: &VoxelWorld, transform: &Transform) {
        let (mut lo, mut hi) = (IVec3::MAX, IVec3::MIN);
        for &p in world.blocks.keys() {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        self.center = transform.transform_point((lo + hi).as_vec3() * 0.5);
        self.radius = ((hi - lo).as_vec3().length() * 1.46).clamp(12., 600.);
        self.target_radius = self.radius;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(_name: &'static str) -> Body {
        Body {
            world: VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into()),
            editor: default(),

            palette: &BlockKind::ALL,
        }
    }

    #[test]
    fn tab_preserves_each_edit_camera_and_restores_overview() {
        let mut ecs = World::new();
        let ship = ecs.spawn_empty().id();
        let island = ecs.spawn_empty().id();
        let mut views = EditViews::default();
        let mut camera = OrbitCamera {
            yaw: 0.,
            pitch: -0.5,
            radius: 200.,
            target_radius: 200.,
            center: Vec3::Y,
        };
        let pose = harbor::transform();
        views.enter(island, &sample("Island"), &pose, &mut camera);
        assert_eq!(camera.center, pose.translation);
        camera.center = Vec3::X;
        views.leave(&mut camera);
        assert_eq!(camera.center, Vec3::Y);
        views.enter(ship, &sample("Ship"), &Transform::IDENTITY, &mut camera);
        assert_eq!(camera.center, Vec3::ZERO);
        views.leave(&mut camera);
        views.enter(island, &sample("Island"), &pose, &mut camera);
        assert_eq!(camera.center, Vec3::X);
    }

    #[test]
    fn nearest_visible_body_wins_and_hit_normal_is_local() {
        let mut ecs = World::new();
        let a = ecs.spawn_empty().id();
        let b = ecs.spawn_empty().id();
        let front = sample("front");
        let back = sample("back");
        let pose = harbor::transform();
        let forward = pose.rotation * Vec3::Z;
        let far = Transform::from_translation(pose.translation - forward * 5.);
        let (id, hit) = pick(
            pose.translation + forward * 15.,
            -forward,
            [(b, &back, &far), (a, &front, &pose)].into_iter(),
            false,
        )
        .unwrap();
        assert_eq!(id, a);
        assert_eq!(hit.cell, IVec3::ZERO);
        assert_eq!(hit.normal, IVec3::Z);
    }

    #[test]
    fn build_ray_crosses_water_and_undo_preserves_source_ownership() {
        let mut ecs = World::new();
        let id = ecs.spawn_empty().id();
        let mut body = sample("River");
        body.editor.tree = hierarchy::Tree::new("Island", "Ground");
        let river = body.editor.tree.add(0, "River", false);
        body.editor.tree.owners.insert(IVec3::Y, river);
        body.world.blocks.insert(IVec3::Y, BlockKind::Water.into());
        body.world
            .blocks
            .insert(IVec3::Y * 2, BlockKind::Foam.into());
        let pose = Transform::IDENTITY;
        let hit = |through| {
            pick(
                Vec3::Y * 4.,
                Vec3::NEG_Y,
                [(id, &body, &pose)].into_iter(),
                through,
            )
            .unwrap()
            .1
        };
        assert_eq!(hit(false).cell, IVec3::Y * 2);
        let bed = hit(true);
        assert_eq!(bed.cell, IVec3::ZERO);
        assert_eq!(bed.normal, IVec3::Y);
        body.editor.material = BlockKind::Iron;
        apply_click(&mut body.world, &mut body.editor, bed, false, false);
        assert_eq!(body.world.blocks[&IVec3::Y].kind, BlockKind::Iron);
        undo(&mut body.world, &mut body.editor);
        assert_eq!(body.world.blocks[&IVec3::Y].kind, BlockKind::Water);
        assert_eq!(body.editor.tree.owner(IVec3::Y), river);
        // Flow occupies empty authored space, so undo must leave the target empty.
        body.world.blocks.remove(&IVec3::Y);
        body.editor.tree.owners.remove(&IVec3::Y);
        apply_click(&mut body.world, &mut body.editor, bed, false, false);
        undo(&mut body.world, &mut body.editor);
        assert!(!body.world.blocks.contains_key(&IVec3::Y));
    }

    #[test]
    fn selected_voxels_can_be_constrained_by_clicking_the_object_first() {
        let mut app = App::new();
        let mut body = sample("Ship");
        body.editor.tree = hierarchy::Tree::new("Ship", "Hull");
        for cell in [IVec3::NEG_Y * 5, IVec3::NEG_Y * 5 + IVec3::X] {
            body.world.blocks.insert(cell, BlockKind::Iron.into());
            body.editor.tree.picked.insert(cell);
        }
        hierarchy::detach(&mut body.world, &mut body.editor, true).unwrap();
        let load = body.editor.tree.focus;
        let (_, mut face) = body
            .editor
            .tree
            .pick_pin(Entity::PLACEHOLDER, Vec3::NEG_Y * 2., Vec3::NEG_Y, 10.)
            .unwrap();
        let ship = app.world_mut().spawn(body).id();
        let island = app.world_mut().spawn_empty().id();
        let mut buttons = ButtonInput::<MouseButton>::default();
        buttons.press(MouseButton::Left);
        buttons.release(MouseButton::Left);
        app.insert_resource(buttons)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<water::Water>()
            .init_resource::<BlueprintStatus>()
            .init_resource::<studio::Studio>()
            .init_resource::<Time<Real>>()
            .insert_resource(Selection {
                ship,
                island,
                active: ship,
                hovered: Some(ship),
                editing: true,
            })
            .add_systems(Update, edit_voxels);
        let mut tools = app.world_mut().resource_mut::<studio::Studio>();
        tools.placing = Some(rig::Pattern::new(8, 1));
        face.body = ship;
        tools.hover_pin = Some(face);
        app.update();
        app.world_mut().resource_mut::<studio::Studio>().hover_pin = Some(rig::Pin {
            body: ship,
            target: None,
            point: Vec3::NEG_Y * 0.5,
        });
        app.update();
        let body = app.world().get::<Body>(ship).unwrap();
        let t = &body.editor.tree;
        assert!(t.is_rope(t.focus));
        let rope = t.nodes[t.focus].part.as_ref().unwrap();
        assert_eq!(rope.pins[0].unwrap().target, Some(load));
        assert!(rope.graph.nodes.last().unwrap().is_fixed());
        assert_eq!(body.world.blocks.len(), 1);
        assert!(t.nodes[load].part.as_ref().unwrap().dynamic);
    }

    #[test]
    fn harbor_rope_clicks_resolve_both_grids_regardless_of_active_body() {
        for reverse in [false, true] {
            let mut app = App::new();
            let spawn = |app: &mut App, name, pose| {
                let mut body = sample(name);
                body.editor.tree = hierarchy::Tree::new(name, "Base");
                app.world_mut().spawn((body, pose)).id()
            };
            let ship_pose = Transform::from_xyz(2., 3., 5.);
            let island_pose = harbor::transform();
            let ship = spawn(&mut app, "Ship", ship_pose);
            let island = spawn(&mut app, "Island", island_pose);
            let active = if reverse { ship } else { island };
            let mut buttons = ButtonInput::<MouseButton>::default();
            buttons.press(MouseButton::Left);
            buttons.release(MouseButton::Left);
            app.insert_resource(buttons)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<water::Water>()
                .init_resource::<BlueprintStatus>()
                .init_resource::<studio::Studio>()
                .init_resource::<Time<Real>>()
                .insert_resource(Selection {
                    ship,
                    island,
                    active,
                    hovered: None,
                    editing: reverse,
                })
                .add_systems(Update, edit_voxels);
            app.world_mut().resource_mut::<studio::Studio>().placing =
                Some(rig::Pattern::new(8, 1));
            let mut ends = [(ship, ship_pose), (island, island_pose)];
            if reverse {
                ends.reverse();
            }
            for (id, _) in ends {
                app.world_mut().resource_mut::<Selection>().hovered = Some(id);
                app.world_mut().resource_mut::<studio::Studio>().hover_pin = Some(rig::Pin {
                    body: id,
                    target: None,
                    point: Vec3::Y * 0.5,
                });
                app.update();
            }
            let t = &app.world().get::<Body>(active).unwrap().editor.tree;
            let line = t.nodes[t.focus].part.as_ref().unwrap();
            let pose = *app.world().get::<Transform>(active).unwrap() * t.local_pose(t.focus);
            for (end, (id, tr)) in ends.into_iter().enumerate() {
                assert_eq!(line.pins[end].unwrap().body, id);
                let actual = pose.transform_point(line.graph.nodes[end * 7].position);
                assert!(actual.distance(tr.transform_point(Vec3::Y * 0.5)) < 1e-4);
            }
        }
    }

    #[test]
    fn right_hold_removes_once_and_cancels_on_target_change() {
        let mut app = App::new();
        let mut body = sample("Ship");
        for y in 1..=2 {
            body.world
                .blocks
                .insert(IVec3::Y * y, BlockKind::Stone.into());
        }
        let hit = |y| {
            Some(Hit {
                cell: IVec3::Y * y,
                normal: IVec3::Y,
            })
        };
        body.editor.hover = hit(2);
        let ship = app.world_mut().spawn(body).id();
        let island = app.world_mut().spawn_empty().id();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<water::Water>()
            .init_resource::<BlueprintStatus>()
            .init_resource::<studio::Studio>()
            .init_resource::<Time<Real>>()
            .insert_resource(Selection {
                ship,
                island,
                active: ship,
                hovered: Some(ship),
                editing: true,
            })
            .add_systems(Update, edit_voxels);
        let tick = |app: &mut App, millis| {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_millis(millis));
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
        };
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        tick(&mut app, 20);
        tick(&mut app, 990);
        assert_eq!(app.world().get::<Body>(ship).unwrap().world.blocks.len(), 3);
        app.world_mut().get_mut::<Body>(ship).unwrap().editor.hover = hit(1);
        tick(&mut app, 100);
        assert_eq!(app.world().get::<Body>(ship).unwrap().world.blocks.len(), 3);
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(MouseButton::Right);
        buttons.press(MouseButton::Right);
        tick(&mut app, 1);
        tick(&mut app, 1001);
        app.world_mut().get_mut::<Body>(ship).unwrap().editor.hover = hit(0);
        tick(&mut app, 1100);
        assert_eq!(app.world().get::<Body>(ship).unwrap().world.blocks.len(), 2);
    }
    #[test]
    fn object_click_selects_and_edit_click_is_exclusive() {
        let mut app = App::new();
        let ship = app.world_mut().spawn(sample("Ship")).id();
        let island = app.world_mut().spawn(sample("Island")).id();
        let mut buttons = ButtonInput::<MouseButton>::default();
        buttons.press(MouseButton::Left);
        buttons.release(MouseButton::Left);
        app.insert_resource(buttons)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<water::Water>()
            .init_resource::<BlueprintStatus>()
            .init_resource::<studio::Studio>()
            .init_resource::<Time<Real>>()
            .insert_resource(Selection {
                ship,
                island,
                active: ship,
                hovered: Some(island),
                editing: false,
            })
            .add_systems(Update, edit_voxels);
        app.update();
        assert_eq!(app.world().resource::<Selection>().active, island);
        assert_eq!(
            app.world().get::<Body>(island).unwrap().world.blocks.len(),
            1
        );
        app.world_mut().resource_mut::<Selection>().editing = true;
        app.world_mut()
            .get_mut::<Body>(island)
            .unwrap()
            .editor
            .hover = Some(Hit {
            cell: IVec3::ZERO,
            normal: IVec3::Y,
        });
        app.update();
        app.world_mut().resource_mut::<Selection>().hovered = Some(ship);
        app.world_mut().get_mut::<Body>(ship).unwrap().editor.hover = Some(Hit {
            cell: IVec3::ZERO,
            normal: IVec3::Y,
        });
        app.update();
        assert_eq!(app.world().get::<Body>(ship).unwrap().world.blocks.len(), 1);
        assert!(
            app.world()
                .get::<Body>(ship)
                .unwrap()
                .editor
                .undo
                .is_empty()
        );
        let Body { world, editor, .. } = app
            .world_mut()
            .get_mut::<Body>(island)
            .unwrap()
            .into_inner();
        assert_eq!(world.blocks.len(), 2);
        undo(world, editor);
        assert_eq!(world.blocks.len(), 1);
        redo(world, editor);
        assert_eq!(world.blocks.len(), 2);
    }
}
