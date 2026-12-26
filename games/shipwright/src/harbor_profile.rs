/// Exercise the real Bevy Update systems without a window or GPU. Keep this
/// isolated from parallel tests, which also run the instrumented systems.
#[test]
#[ignore = "writes a gameplay trace via scripts/profile-harbor.sh"]
fn harbor_profile() {
    use aether_sandbox::{machines, profile};
    use serde_json::json;
    use std::{
        io::Write,
        time::{Duration, Instant},
    };
    let mut out = std::fs::File::create(std::env::var("AETHER_TRACE").unwrap()).unwrap();
    let (mut app, ship, _, _) = scene();
    app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>();
    let maps = fittings::Maps::new(&mut app.world_mut().resource_mut::<Assets<Image>>());
    app.insert_resource(maps).add_systems(
        PostUpdate,
        (
            water::update,
            harbor::load,
            water::render::animate,
            sync_voxel_scene,
            rig::render,
            rig::rigid_meshes,
            rig::spin_rotors,
            rig::bob,
        )
            .chain(),
    );
    profile::capture(true);
    let start = Instant::now();
    let w = app.world_mut();
    let (world, tree) = cloudrunner::build();
    let mut hull = w.get_mut::<Body>(ship).unwrap();
    hull.world = world;
    hull.editor.tree = tree;
    let frame = harbor::transform();
    let island = w.spawn((harbor::body(), frame)).id();
    w.resource_mut::<harbor::Scenes>().island = true;
    w.resource_mut::<Selection>().island = island;
    let launch = w
        .get::<Body>(island)
        .unwrap()
        .editor
        .tree
        .nodes
        .iter()
        .position(|n| n.name == "Lake launch")
        .unwrap();
    writeln!(out,"{}",json!({"phase":"generate","ms":start.elapsed().as_secs_f64()*1000.,"cpu":profile::take(),"cells":w.get::<Body>(island).unwrap().world.blocks.len(),"profile":"native-headless","fixed_hz":60})).unwrap();
    let mut tick = 0;
    let mut run = |app: &mut App,
                   phase: &str,
                   count: usize,
                   keys: &[KeyCode],
                   mouse: Option<MouseButton>| {
        for i in 0..count {
            let w = app.world_mut();
            w.resource_mut::<Time>()
                .advance_by(Duration::from_secs_f64(1. / 60.));
            let mut input = w.resource_mut::<ButtonInput<KeyCode>>();
            if i == 0 {
                input.reset_all();
                for key in keys {
                    input.press(*key)
                }
            } else {
                input.clear()
            }
            let mut buttons = w.resource_mut::<ButtonInput<MouseButton>>();
            buttons.reset_all();
            if i == 0
                && let Some(b) = mouse
            {
                buttons.press(b)
            }
            let started = Instant::now();
            app.update();
            let ms = started.elapsed().as_secs_f64() * 1000.;
            let w = app.world();
            let build = w.resource::<Build>();
            let body = w.get::<Body>(island).unwrap();
            let pose = w.get::<Transform>(ship).unwrap();
            let eye = w
                .resource::<Session>()
                .player
                .and_then(|id| w.get::<Transform>(id))
                .map(|tr| tr.translation.to_array());
            let row = json!({
                "tick": tick,
                "phase": phase,
                "ms": ms,
                "cpu": profile::take(),
                "mode": build.mode(),
                "piloting": build.pilot.station.is_some(),
                "eye": eye,
                "ship": pose.translation.to_array(),
                "ship_asleep": w.get::<Body>(ship).unwrap().editor.flight.is_some_and(|s| s.sleeping),
                "boat": body.editor.tree.local_pose(launch).translation.to_array(),
                "boat_asleep": body.editor.tree.nodes[launch].part.as_ref().unwrap().flight.is_some_and(|s| s.sleeping),
                "revision": body.world.revision,
                "flows": w.resource::<water::Water>().flows.len(),
                "meshes": w.resource::<Assets<Mesh>>().len()
            });
            writeln!(out, "{row}").unwrap();
            tick += 1;
        }
    };
    use KeyCode::*;
    run(&mut app, "load", 1, &[], None);
    run(&mut app, "idle", 8, &[], None);
    app.world_mut().resource_mut::<Session>().start = true;
    run(&mut app, "play", 1, &[], Some(MouseButton::Left));
    run(&mut app, "parked", 60, &[], None);
    assert!(
        app.world()
            .get::<Body>(ship)
            .unwrap()
            .editor
            .flight
            .unwrap()
            .sleeping
    );
    run(&mut app, "board", 1, &[KeyE], None);
    assert!(app.world().resource::<Build>().pilot.station.is_some());
    run(&mut app, "fly", 20, &[KeyW, Space], None);
    assert!(app.world().get::<Transform>(ship).unwrap().translation.y > 0.);
    run(&mut app, "leave", 1, &[KeyE], None);
    let player = app.world().resource::<Session>().player.unwrap();
    let teleport = |app: &mut App, pos: Vec3, pitch: f32| {
        let w = app.world_mut();
        *w.get_mut::<Motion>(player).unwrap() = default();
        w.get_mut::<Transform>(player).unwrap().translation = frame.transform_point(pos);
        let mut ctrl = w.get_mut::<FirstPersonPlayer>(player).unwrap();
        ctrl.yaw = harbor::YAW - std::f32::consts::FRAC_PI_2;
        ctrl.pitch = pitch;
    };
    teleport(&mut app, aether_sandbox::grid::SPAWN, 0.);
    run(&mut app, "walk", 12, &[KeyW], None);
    run(&mut app, "settle", 210, &[], None);
    teleport(&mut app, aether_sandbox::grid::SPAWN, 0.);
    run(&mut app, "walk_rest", 40, &[KeyW], None);
    run(&mut app, "jump", 1, &[Space], None);
    run(&mut app, "jump", 2, &[], None);
    run(&mut app, "jump", 1, &[Space], None);
    run(&mut app, "solo_flight", 40, &[KeyW, Space], None);
    assert_eq!(app.world().resource::<Build>().mode(), "Fly");
    assert!(
        app.world()
            .get::<Body>(ship)
            .unwrap()
            .editor
            .flight
            .unwrap()
            .sleeping
    );
    teleport(&mut app, machines::LAKE + Vec3::new(0., 0., 12.), 0.);
    run(&mut app, "swim", 12, &[KeyW], None);
    assert_eq!(app.world().resource::<Build>().mode(), "Swim");
    teleport(&mut app, machines::LAKE + Vec3::new(-3., 7., 0.), 0.);
    run(&mut app, "approach", 1, &[], None);
    run(&mut app, "board", 1, &[KeyE], None);
    assert!(app.world().resource::<Build>().pilot.station.is_some());
    run(&mut app, "sail", 20, &[KeyW], None);
    assert!(
        app.world()
            .get::<Body>(island)
            .unwrap()
            .editor
            .tree
            .local_pose(launch)
            .translation
            .x
            > machines::LAKE.x
    );
    run(&mut app, "leave", 1, &[KeyE], None);
    run(&mut app, "editor", 1, &[Escape], None);
    let src = IVec3::new(135, 30, 4);
    for (phase, pos, add) in [
        ("source_add", src, true),
        ("source_move", src + IVec3::X * 4, true),
        ("source_remove", src + IVec3::X * 4, false),
    ] {
        let mut b = app.world_mut().get_mut::<Body>(island).unwrap();
        let Body { world, editor, .. } = &mut *b;
        let mut edits = vec![];
        if phase != "source_add" {
            let p = if add { src } else { pos };
            edits.push(hierarchy::Change {
                pos: p,
                before: Some((world.blocks[&p], editor.tree.owner(p))),
                after: None,
            });
        }
        if add {
            assert!(!world.blocks.contains_key(&pos));
            edits.push(hierarchy::Change {
                pos,
                before: None,
                after: Some((BlockKind::Water.into(), 1)),
            });
        }
        hierarchy::commit(world, editor, edits);
        drop(b);
        run(&mut app, phase, 1, &[], None);
        let water = app.world().resource::<water::Water>();
        assert_eq!(water.flows.contains_key(&(pos - IVec3::Y)), add);
        if phase == "source_move" {
            assert!(!water.flows.contains_key(&(src - IVec3::Y)));
        }
    }
    // A solid edit on a column boundary must leave distant water and terrain alive.
    let p = IVec3::new(20, 66, 24);
    let unchanged = |app: &mut App| {
        let w = app.world_mut();
        w.query::<(Entity, &harbor::Chunk)>()
            .iter(w)
            .filter(|(_, c)| {
                matches!(
                    c,
                    harbor::Chunk::Liquid(_) | harbor::Chunk::Terrain(IVec2 { x: 0..=2, .. })
                )
            })
            .map(|(id, _)| id)
            .collect::<std::collections::HashSet<_>>()
    };
    let before = unchanged(&mut app);
    assert!(!before.is_empty());
    for phase in ["stone_add", "stone_undo"] {
        let mut b = app.world_mut().get_mut::<Body>(island).unwrap();
        let Body { world, editor, .. } = &mut *b;
        if phase == "stone_add" {
            assert!(!world.blocks.contains_key(&p));
            hierarchy::commit(
                world,
                editor,
                vec![hierarchy::Change {
                    pos: p,
                    before: None,
                    after: Some((BlockKind::Stone.into(), 1)),
                }],
            );
        } else {
            crate::undo(world, editor);
        }
        drop(b);
        run(&mut app, phase, 1, &[], None);
        assert_eq!(before, unchanged(&mut app));
    }
    profile::capture(false);
}
