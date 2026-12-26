use bevy::{input::touch::Touches, prelude::*};
mod explorer;
mod islands;
mod pendulum;
const LANE_WIDTH: f32 = 2.6;
const LANE_COUNT: i32 = 3;

const RUN_SPEED: f32 = 9.0;
const GROUND_Y: f32 = 0.5;

const JUMP_SPEED: f32 = 10.0;
const GRAVITY: f32 = 20.0;
const GLIDE_SPEED: f32 = 12.0;
const GLIDE_GRAVITY: f32 = 4.5;
const GLIDE_MAX_FALL_SPEED: f32 = 3.25;
const GLIDE_DEPLOY_LIFT: f32 = 2.4;
const ROPE_RANGE: f32 = 15.0;
const ROPE_GRAVITY: f32 = 18.0;
const ROPE_DRAG: f32 = 0.18;
const ROUTE_LENGTH: f32 = 238.0;

const KNOT_DISTANCE: f32 = 24.0;

// Authored control points for a Catmull-Rom spline. Z progresses forward while X
// creates readable bends; gameplay, camera, islands and scenery all sample it.
const SPLINE_X: [f32; 13] = [
    0.0, 0.0, 4.0, 11.0, 8.0, -2.0, -11.0, -8.0, 2.0, 12.0, 7.0, -4.0, -4.0,
];

// Each tuple is one island's supported path interval. The spaces are real void.
const ISLAND_SPANS: [(f32, f32); 6] = [
    (0.0, 41.0),
    (47.0, 80.0),
    (86.0, 123.0),
    (129.0, 167.0),
    (173.0, 210.0),
    (216.0, ROUTE_LENGTH),
];

pub struct RunnerPlugin;

impl Plugin for RunnerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(aether_voxels::wind::WindPlugin)
            .add_plugins(aether_voxels::water::TilePlugin)
            .add_systems(
                PostUpdate,
                aether_voxels::filtering::filter_voxel_textures
                    .after(bevy::asset::AssetEventSystems),
            )
            .init_resource::<ActorIntent>()
            .init_resource::<SwipeGesture>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    read_local_input,
                    drive_actor,
                    sync_rope_visual,
                    sync_glider_visual,
                    follow_actor,
                    explorer::animate,
                    explorer::simulate_cape,
                    islands::sway,
                    aether_voxels::water::animate,
                    pendulum::swing,
                    islands::collect,
                )
                    .chain(),
            );
    }
}

#[derive(Resource, Default)]
pub struct ActorIntent {
    lane_delta: i32,
    jump_pressed: bool,
    rope_held: bool,
}

#[derive(Resource, Default)]
struct SwipeGesture {
    start: Option<(u64, Vec2)>,
}

#[derive(Component)]
pub struct RunnerActor {
    distance: f32,
    lane: i32,
    lane_offset: f32,
    vertical_speed: f32,
    airborne: bool,
    gliding: bool,
    forward_speed: f32,
    rope: Option<RopeSwing>,
}

#[derive(Clone, Copy)]
struct RopeSwing {
    anchor_distance: f32,
    anchor_height: f32,
    length: f32,
    angle: f32,
    angular_speed: f32,
}

#[derive(Component)]
struct RunnerCamera;

#[derive(Component)]
struct GliderVisual;

#[derive(Component)]
struct RopeAnchor {
    distance: f32,
    height: f32,
}

#[derive(Component)]
struct RopeVisual;

fn setup(
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(ClearColor(Color::srgb(0.18, 0.32, 0.48)));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.72, 0.82, 1.0),
        brightness: 510.0,
        ..default()
    });

    let actor = commands
        .spawn((
            RunnerActor {
                distance: 3.0,
                lane: 0,
                lane_offset: 0.0,
                vertical_speed: 0.0,
                airborne: false,
                gliding: false,
                forward_speed: RUN_SPEED,
                rope: None,
            },
            Transform::from_xyz(0.0, GROUND_Y, -3.0),
            Visibility::default(),
        ))
        .id();
    explorer::spawn(&mut commands, actor, &mut meshes, &mut materials);
    commands.spawn((
        RopeVisual,
        Mesh3d(meshes.add(Cylinder::new(0.055, 1.0).mesh().resolution(8))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.96, 0.82, 0.48),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
    ));

    let anchor_mesh = meshes.add(Sphere::new(0.48).mesh().ico(2).unwrap());
    let anchor_material = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.72, 0.12),
        emissive: LinearRgba::rgb(5.0, 2.0, 0.15),
        ..default()
    });
    for distance in ISLAND_SPANS.windows(2).map(|p| (p[0].1 + p[1].0) * 0.5) {
        let (position, _) = sample_route(distance);
        let height = 10.0;
        commands.spawn((
            RopeAnchor { distance, height },
            Mesh3d(anchor_mesh.clone()),
            MeshMaterial3d(anchor_material.clone()),
            Transform::from_translation(position + Vec3::Y * height),
        ));
    }

    let (start, _) = sample_route(3.0);
    commands.spawn((
        RunnerCamera,
        aether_app::skybox::CloudSky::load(&asset_server),
        Camera3d::default(),
        DistanceFog {
            color: Color::srgb(0.64, 0.77, 0.96),
            falloff: FogFalloff::Linear {
                start: 22.,
                end: 102.,
            },
            ..default()
        },
        Transform::from_translation(start + Vec3::new(0.0, 5.0, 9.0))
            .looking_at(start + Vec3::new(0.0, 1.0, -7.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 10_500.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.9, -0.45, 0.0)),
    ));

    islands::spawn(
        &mut images,
        &mut commands,
        &mut meshes,
        &mut materials,
        &asset_server,
    );
    pendulum::spawn(&mut commands, &mut meshes, &mut materials, &asset_server);
}

fn sample_route(distance: f32) -> (Vec3, Vec3) {
    let max_segment = SPLINE_X.len() as i32 - 3;
    let scaled = (distance.max(0.0) / KNOT_DISTANCE).min(max_segment as f32 - 0.001);
    let segment = scaled.floor() as usize;
    let t = scaled.fract();
    let point =
        |index: usize| Vec3::new(SPLINE_X[index], 0.0, -(index as f32 - 1.0) * KNOT_DISTANCE);
    let p0 = point(segment);
    let p1 = point(segment + 1);
    let p2 = point(segment + 2);
    let p3 = point(segment + 3);
    let t2 = t * t;
    let t3 = t2 * t;
    let position = 0.5
        * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
    let tangent = (0.5
        * ((-p0 + p2)
            + 2.0 * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t
            + 3.0 * (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t2))
        .normalize_or_zero();
    (position, tangent)
}

fn route_rotation(tangent: Vec3) -> Quat {
    Quat::from_rotation_y((-tangent.x).atan2(-tangent.z))
}

fn floor_height(distance: f32) -> Option<f32> {
    ISLAND_SPANS
        .iter()
        .any(|&(a, b)| distance >= a - 0.5 && distance <= b + 0.5)
        .then_some(GROUND_Y)
}

fn read_local_input(
    keyboard: Res<ButtonInput<KeyCode>>,
    touches: Res<Touches>,
    mut swipe: ResMut<SwipeGesture>,
    mut intent: ResMut<ActorIntent>,
) {
    intent.lane_delta = 0;
    intent.jump_pressed = keyboard.just_pressed(KeyCode::Space);
    intent.rope_held = keyboard.pressed(KeyCode::KeyF)
        || keyboard.pressed(KeyCode::KeyE)
        || touches.iter().next().is_some();
    if keyboard.just_pressed(KeyCode::ArrowLeft) || keyboard.just_pressed(KeyCode::KeyA) {
        intent.lane_delta = -1;
    }
    if keyboard.just_pressed(KeyCode::ArrowRight) || keyboard.just_pressed(KeyCode::KeyD) {
        intent.lane_delta = 1;
    }
    for touch in touches.iter_just_pressed() {
        swipe.start = Some((touch.id(), touch.position()));
    }
    for touch in touches.iter_just_released() {
        if let Some((_, start)) = swipe.start.take().filter(|(id, _)| *id == touch.id()) {
            let delta = touch.position() - start;
            if delta.length() > 45.0 {
                if delta.x.abs() > delta.y.abs() {
                    intent.lane_delta = if delta.x < 0.0 { -1 } else { 1 };
                } else if delta.y < 0.0 {
                    intent.jump_pressed = true;
                }
            }
        }
    }
}

fn drive_actor(
    time: Res<Time>,
    intent: Res<ActorIntent>,
    hazards: Query<&pendulum::Swing>,
    anchors: Query<&RopeAnchor>,
    mut actors: Query<(&mut RunnerActor, &mut Transform)>,
) {
    for (mut actor, mut transform) in &mut actors {
        actor.lane = (actor.lane + intent.lane_delta).clamp(-(LANE_COUNT / 2), LANE_COUNT / 2);
        if !intent.rope_held && actor.rope.is_some() {
            release_rope(&mut actor);
        }
        if intent.rope_held && actor.airborne && actor.rope.is_none() {
            let nearest = anchors
                .iter()
                .filter(|anchor| anchor.distance >= actor.distance - 2.0)
                .min_by(|a, b| {
                    (a.distance - actor.distance)
                        .abs()
                        .total_cmp(&(b.distance - actor.distance).abs())
                });
            if let Some(anchor) = nearest
                && (anchor.distance - actor.distance).abs() <= ROPE_RANGE
            {
                let dx = actor.distance - anchor.distance;
                let dy = transform.translation.y - anchor.height;
                let length = (dx * dx + dy * dy).sqrt().clamp(5.5, ROPE_RANGE);
                let angle = dx.atan2(-dy);
                let tangent_factor = (length * angle.cos()).abs().max(1.0);
                actor.rope = Some(RopeSwing {
                    anchor_distance: anchor.distance,
                    anchor_height: anchor.height,
                    length,
                    angle,
                    angular_speed: actor.forward_speed / tangent_factor,
                });
                actor.gliding = false;
            }
        }
        if intent.jump_pressed && !actor.airborne && floor_height(actor.distance).is_some() {
            actor.airborne = true;
            actor.vertical_speed = JUMP_SPEED;
        } else if intent.jump_pressed && actor.airborne {
            actor.gliding = !actor.gliding;
            if actor.gliding {
                actor.vertical_speed = actor.vertical_speed.min(GLIDE_DEPLOY_LIFT);
            }
        }
        let forward_speed = if actor.gliding {
            GLIDE_SPEED
        } else {
            actor.forward_speed
        };
        if let Some(mut rope) = actor.rope {
            let dt = time.delta_secs();
            let acceleration = -(ROPE_GRAVITY / rope.length) * rope.angle.sin();
            rope.angular_speed += acceleration * dt;
            rope.angular_speed *= (-ROPE_DRAG * dt).exp();
            rope.angle += rope.angular_speed * dt;
            actor.distance = rope.anchor_distance + rope.length * rope.angle.sin();
            transform.translation.y = rope.anchor_height - rope.length * rope.angle.cos();
            actor.rope = Some(rope);
        } else {
            actor.distance += forward_speed * time.delta_secs();
            actor.forward_speed +=
                (RUN_SPEED - actor.forward_speed) * (2.2 * time.delta_secs()).min(1.0);
        }
        actor.lane_offset += (actor.lane as f32 * LANE_WIDTH - actor.lane_offset)
            * (12.0 * time.delta_secs()).min(1.0);

        let (center, tangent) = sample_route(actor.distance);
        let horizontal = center + Vec3::X * actor.lane_offset;
        transform.translation.x = horizontal.x;
        transform.translation.z = horizontal.z;
        transform.rotation = route_rotation(tangent);

        let landing_height = floor_height(actor.distance);
        if let Some(height) = landing_height
            && let Some(rope) = actor.rope
            && transform.translation.y <= height
            && rope.angle.sin() * rope.angular_speed <= 0.0
        {
            actor.rope = None;
            actor.airborne = false;
            actor.gliding = false;
            actor.vertical_speed = 0.0;
            actor.forward_speed = RUN_SPEED;
            transform.translation.y = height;
        }
        if landing_height.is_none() && !actor.airborne {
            actor.airborne = true;
            // Automatic takeoff keeps all five crossings playable on touch.
            actor.vertical_speed = JUMP_SPEED;
        } else if let Some(height) = landing_height
            && !actor.airborne
        {
            transform.translation.y = height;
        }
        if actor.airborne && actor.rope.is_none() {
            let previous_y = transform.translation.y;
            if actor.gliding {
                actor.vertical_speed = (actor.vertical_speed - GLIDE_GRAVITY * time.delta_secs())
                    .max(-GLIDE_MAX_FALL_SPEED);
            } else {
                actor.vertical_speed -= GRAVITY * time.delta_secs();
            }
            transform.translation.y += actor.vertical_speed * time.delta_secs();
            if let Some(height) = landing_height
                && transform.translation.y <= height
                && previous_y >= height
                && actor.vertical_speed <= 0.0
            {
                transform.translation.y = height;
                actor.vertical_speed = 0.0;
                actor.airborne = false;
                actor.gliding = false;
                actor.forward_speed = actor.forward_speed.max(RUN_SPEED);
            }
        }
        let finished = actor.distance >= ROUTE_LENGTH - 1.;
        if finished
            || transform.translation.y < -12.
            || hazards.iter().any(|h| h.hits(transform.translation))
        {
            actor.distance = if finished {
                3.
            } else {
                ISLAND_SPANS
                    .iter()
                    .rev()
                    .find(|&&(a, _)| actor.distance >= a)
                    .map_or(0., |p| p.0)
                    + 2.
            };
            actor.lane = 0;
            actor.lane_offset = 0.0;
            actor.vertical_speed = 0.0;
            actor.airborne = false;
            actor.gliding = false;
            actor.forward_speed = RUN_SPEED;
            actor.rope = None;
            let (reset, reset_tangent) = sample_route(actor.distance);
            transform.translation = reset + Vec3::Y * GROUND_Y;
            transform.rotation = route_rotation(reset_tangent);
        }
    }
}

fn release_rope(actor: &mut RunnerActor) {
    if let Some(rope) = actor.rope.take() {
        actor.forward_speed = (rope.length * rope.angle.cos() * rope.angular_speed)
            .max(RUN_SPEED * 0.65)
            .min(18.0);
        actor.vertical_speed = rope.length * rope.angle.sin() * rope.angular_speed;
    }
}

fn sync_rope_visual(
    actors: Query<(&RunnerActor, &Transform)>,
    mut visuals: Query<(&mut Transform, &mut Visibility), (With<RopeVisual>, Without<RunnerActor>)>,
) {
    let Ok((actor, transform)) = actors.single() else {
        return;
    };
    let Ok((mut rope_transform, mut visibility)) = visuals.single_mut() else {
        return;
    };
    if let Some(rope) = actor.rope {
        let (anchor, _) = sample_route(rope.anchor_distance);
        let start = transform.translation + Vec3::Y * 1.35;
        let end = anchor + Vec3::Y * rope.anchor_height;
        let delta = end - start;
        rope_transform.translation = (start + end) * 0.5;
        rope_transform.rotation = Quat::from_rotation_arc(Vec3::Y, delta.normalize_or_zero());
        rope_transform.scale = Vec3::new(1.0, delta.length(), 1.0);
        *visibility = Visibility::Visible;
    } else {
        *visibility = Visibility::Hidden;
    }
}

fn sync_glider_visual(
    actors: Query<&RunnerActor>,
    mut visuals: Query<&mut Visibility, With<GliderVisual>>,
) {
    let Ok(actor) = actors.single() else {
        return;
    };
    let visibility = if actor.gliding {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut visual in &mut visuals {
        *visual = visibility;
    }
}

fn follow_actor(
    actors: Query<(&RunnerActor, &Transform), (With<RunnerActor>, Without<RunnerCamera>)>,
    mut cameras: Query<&mut Transform, (With<RunnerCamera>, Without<RunnerActor>)>,
) {
    let Ok((actor, transform)) = actors.single() else {
        return;
    };
    let (_, tangent) = sample_route(actor.distance);
    let desired = transform.translation - tangent * 6.7 + Vec3::Y * 3.6;
    let focus = transform.translation + tangent * 7.0 - Vec3::Y * 0.65;
    for mut camera in &mut cameras {
        camera.translation = desired;
        camera.look_at(focus, Vec3::Y);
    }
}

#[test]
fn automatic_jumps_cross_each_gap_and_land_on_turf() {
    for hz in [4., 30., 60.] {
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(1. / hz));
        app.insert_resource(time)
            .init_resource::<ActorIntent>()
            .add_systems(Update, drive_actor);
        let id = app
            .world_mut()
            .spawn((
                RunnerActor {
                    distance: 3.,
                    lane: 0,
                    lane_offset: 0.,
                    vertical_speed: 0.,
                    airborne: false,
                    gliding: false,
                    forward_speed: RUN_SPEED,
                    rope: None,
                },
                Transform::from_xyz(0., GROUND_Y, -3.),
            ))
            .id();
        let mut jumps = 0;
        let mut last = 3.;
        let mut flying = false;
        for _ in 0..(hz * 28.) as usize {
            app.update();
            let e = app.world().entity(id);
            let a = e.get::<RunnerActor>().unwrap();
            let p = e.get::<Transform>().unwrap().translation;
            assert!(p.y >= GROUND_Y - 0.01);
            if a.distance < last {
                assert!(last > 234.);
                break;
            }
            if !flying && a.airborne {
                jumps += 1;
            }
            if flying && !a.airborne {
                assert!(a.distance >= ISLAND_SPANS[jumps].0 - 0.5);
            }
            last = a.distance;
            flying = a.airborne;
        }
        assert_eq!(jumps, 5);
        assert!(!flying);
    }
}
