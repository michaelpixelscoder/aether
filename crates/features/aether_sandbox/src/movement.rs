use super::*;
use aether_voxels::BLOCKS_PER_METRE as B;
use bevy::input::mouse::MouseMotion;
#[derive(Component, Default, Clone)]
pub struct Motion {
    // Velocity is in m/s. Eye height and tether endpoints are in grid units.
    pub(crate) velocity: Vec3,
    flying: bool,
    grounded: bool,
    last_jump: Option<f32>,
    pub eye: f32,
    pub tether: Option<(Vec3, f32)>,
}

pub const STAND: f32 = 1.62 * B;
const RADIUS: f32 = 0.29 * B;
const HEAD: f32 = 0.18 * B;

pub fn overlaps(camera: Vec3, eye: f32, cell: IVec3) -> bool {
    let delta = camera - cell.as_vec3();
    delta.x.abs() < (0.5 + RADIUS)
        && delta.z.abs() < (0.5 + RADIUS)
        && delta.y < eye + 0.4999
        && delta.y > -(0.5 + HEAD)
}
pub fn intersects_grid(p: Vec3, height: f32, cells: &grid::Cells) -> bool {
    let lo = (p - Vec3::new(RADIUS, height, RADIUS)).round().as_ivec3();
    let hi = (p + Vec3::new(RADIUS, HEAD, RADIUS)).round().as_ivec3();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let cell = IVec3::new(x, y, z);
                if overlaps(p, height, cell)
                    && cells
                        .get(&cell)
                        .is_some_and(|b| !aether_voxels::water::liquid(b))
                {
                    return true;
                }
            }
        }
    }
    false
}
fn blocked(
    p: Vec3,
    height: f32,
    bodies: &Query<(&Grid, &Transform), Without<FirstPersonPlayer>>,
) -> bool {
    for (g, t) in bodies.iter() {
        let p = t.rotation.inverse() * (p - t.translation);
        if intersects_grid(p, height, &g.cells) {
            return true;
        }
    }
    false
}
pub fn drive(
    waters: Query<(&Grid, &Transform, &aether_voxels::water::Field), Without<FirstPersonPlayer>>,
    time: Res<Time>,
    mut b: ResMut<Build>,
    keys: Res<ButtonInput<KeyCode>>,
    mut motion: MessageReader<MouseMotion>,
    touches: Res<bevy::input::touch::Touches>,
    mut touch_events: MessageReader<bevy::input::touch::TouchInput>,
    mut player: Single<(&mut Transform, &mut FirstPersonPlayer, &mut Motion)>,
    bodies: Query<(&Grid, &Transform), Without<FirstPersonPlayer>>,
) {
    let _time = crate::profile::scope("player.move");
    let mouse_delta = motion.read().map(|m| m.delta).sum::<Vec2>();
    let touch_moved = touch_events.read().fold(false, |moved, event| {
        moved || event.phase == bevy::input::touch::TouchPhase::Moved
    });
    let delta = if b.touch && touch_moved {
        touches.iter().map(|touch| touch.delta()).sum()
    } else if !b.touch {
        mouse_delta
    } else {
        Vec2::ZERO
    };
    let (tr, ctrl, m) = &mut *player;
    let m = &mut **m;
    if m.eye == 0. {
        m.eye = STAND;
    }
    if b.pilot.station.is_some() {
        return;
    }
    if !b.active || b.skip {
        m.tether = None;
        return;
    }
    ctrl.yaw -= delta.x * ctrl.mouse_sensitivity;
    ctrl.pitch = (ctrl.pitch - delta.y * ctrl.mouse_sensitivity).clamp(-1.54, 1.54);
    tr.rotation = Quat::from_euler(EulerRot::YXZ, ctrl.yaw, ctrl.pitch, 0.);
    let held = |k| keys.pressed(k);
    let axis = |a, c| (held(a) as i32 - held(c) as i32) as f32;
    let input = Quat::from_rotation_y(ctrl.yaw)
        * Vec3::new(
            axis(KeyCode::KeyD, KeyCode::KeyA),
            0.,
            axis(KeyCode::KeyS, KeyCode::KeyW),
        )
        .normalize_or_zero();
    let jump = keys.just_pressed(KeyCode::Space);
    let now = time.elapsed_secs();
    if jump {
        if m.last_jump.is_some_and(|t| now - t < 0.33) {
            m.flying = !m.flying;
            m.last_jump = None;
            m.velocity.y = 0.;
        } else {
            m.last_jump = Some(now);
            if m.grounded {
                m.velocity.y = 8.;
                m.grounded = false;
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyF) {
        m.tether = bodies
            .iter()
            .filter_map(|(g, t)| {
                aether_voxels::trace_filtered(
                    t.rotation.inverse() * (tr.translation - t.translation),
                    t.rotation.inverse() * *tr.forward(),
                    &g.cells,
                    36. * B,
                    |b| !aether_voxels::water::liquid(b),
                )
            })
            .map(|(d, _)| d)
            .min_by(f32::total_cmp)
            .map(|d| (tr.translation + *tr.forward() * d, d));
        if m.tether.is_some() {
            m.flying = false;
            m.velocity += *tr.forward() * 4. + Vec3::Y * 4.;
        }
    }
    if !held(KeyCode::KeyF) {
        m.tether = None;
    }
    let mut current = Vec3::ZERO;
    let mut wet = 0;
    for (grid, pose, water) in &waters {
        let inv = pose.compute_affine().inverse();
        for f in [0.1, 0.5, 0.9] {
            let q = inv.transform_point3(tr.translation - Vec3::Y * m.eye * f);
            let p = q.round().as_ivec3();
            if grid.cells.get(&p).is_some_and(aether_voxels::water::liquid)
                || water.fill(p, now) > q.y - p.y as f32 + 0.5
            {
                wet += 1;
                current += pose.rotation * water.current(p, now);
            }
        }
    }
    let swimming = wet >= 2 && !m.flying && m.tether.is_none();
    current /= 3.;
    let crouch = held(KeyCode::KeyC) && !swimming;
    let run = held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight);
    let height = if crouch && !m.flying { 1.08 * B } else { STAND };
    let raised = tr.translation + Vec3::Y * (height - m.eye);
    if !blocked(raised, height, &bodies) {
        tr.translation = raised;
        m.eye = height;
    }
    let glide =
        held(KeyCode::Space) && m.velocity.y < 0. && !m.grounded && !m.flying && m.tether.is_none();
    b.mode = if swimming {
        "Swim"
    } else if m.tether.is_some() {
        "Swing"
    } else if m.flying {
        "Fly"
    } else if glide {
        "Glide"
    } else if crouch {
        "Crouch"
    } else if run {
        "Run"
    } else {
        "Walk"
    };
    let dt = time.delta_secs().min(0.12);
    // Resolve at 120 Hz, subdividing faster motion to stay below half a cell.
    let speed_bound = if m.flying {
        16.
    } else {
        (m.velocity.length() + 32. * dt).max(8.).min(32.)
    };
    let steps = (dt * (speed_bound * B * 2.).max(120.)).ceil().max(1.) as usize;
    let step = dt / steps as f32;
    for _ in 0..steps {
        if swimming {
            let swim = input + Vec3::Y * axis(KeyCode::Space, KeyCode::KeyC);
            let goal = swim.normalize_or_zero() * if run { 4. } else { 2.3 } + current;
            m.velocity += (goal - m.velocity) * (6. * step).min(1.);
        } else if m.flying {
            m.velocity = (input + Vec3::Y * axis(KeyCode::Space, KeyCode::KeyC))
                * if run { 16. } else { 8. };
        } else {
            m.velocity.y = (m.velocity.y - 22. * step).max(if glide { -2.4 } else { -30. });
            if let Some((point, length)) = &mut m.tether {
                *length = (*length - step * 4. * B).max(2. * B);
                let radial = (tr.translation - *point).normalize_or_zero();
                m.velocity += input * step * 10.;
                let excess = tr.translation.distance(*point) - *length;
                if excess > 0. {
                    let pull = (m.velocity.dot(radial) + excess / B * 12.).max(0.);
                    m.velocity -= radial * pull;
                }
            } else {
                let speed = if glide {
                    10.
                } else if crouch {
                    2.
                } else if run {
                    ctrl.speed
                } else {
                    4.6
                };
                let target = if glide && input == Vec3::ZERO {
                    Quat::from_rotation_y(ctrl.yaw) * Vec3::NEG_Z
                } else {
                    input
                };
                let horizontal = m.velocity * Vec3::new(1., 0., 1.);
                m.velocity += (target * speed + current - horizontal)
                    * (step * if m.grounded { 24. } else { 5. }).min(1.);
            }
        }
        m.grounded = false;
        m.velocity = m.velocity.clamp_length_max(32.);
        for i in [0, 2, 1] {
            if m.velocity[i] == 0. {
                continue;
            }
            let mut next = tr.translation;
            next[i] += m.velocity[i] * step * B;
            if blocked(next, m.eye, &bodies) {
                if i == 1 && m.velocity.y < 0. {
                    m.grounded = true;
                    // Refine the contact even for a fractional, tilted deck.
                    let mut lo = next.y;
                    while tr.translation.y - lo > 0.0005 {
                        let mid = 0.5 * (tr.translation.y + lo);
                        if mid == lo || mid == tr.translation.y {
                            break;
                        }
                        if blocked(next.with_y(mid), m.eye, &bodies) {
                            lo = mid;
                        } else {
                            tr.translation.y = mid;
                        }
                    }
                }
                m.velocity[i] = 0.;
            } else {
                tr.translation = next;
            }
        }
    }
    if tr.translation.y < -84. {
        tr.translation = b.spawn;
        *m = Motion {
            eye: STAND,
            flying: true,
            ..default()
        };
    }
}

#[test]
fn touch_look_only_moves_when_a_finger_moves() {
    use bevy::input::touch::{TouchInput, TouchPhase, Touches, touch_screen_input_system};

    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Touches>()
        .insert_resource(Build {
            active: true,
            touch: true,
            ..default()
        })
        .add_message::<MouseMotion>()
        .add_message::<TouchInput>()
        .add_systems(PreUpdate, touch_screen_input_system)
        .add_systems(Update, drive);
    let window = app.world_mut().spawn_empty().id();
    let player = app
        .world_mut()
        .spawn((
            Transform::default(),
            FirstPersonPlayer::default(),
            Motion::default(),
        ))
        .id();
    let event = |phase, position| TouchInput {
        phase,
        position,
        window,
        force: None,
        id: 1,
    };
    app.world_mut()
        .write_message(event(TouchPhase::Started, Vec2::ZERO));
    app.update();
    app.world_mut()
        .write_message(event(TouchPhase::Moved, Vec2::new(30., 10.)));
    app.update();
    let yaw = app.world().get::<FirstPersonPlayer>(player).unwrap().yaw;
    assert!(yaw < 0.);
    app.update();
    assert_eq!(
        app.world().get::<FirstPersonPlayer>(player).unwrap().yaw,
        yaw
    );
}

#[test]
fn standing_jumping_and_gliding_land_on_the_same_floor() {
    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_secs_f32(1. / 60.));
    app.insert_resource(time)
        .insert_resource(Build {
            active: true,
            ..default()
        })
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<bevy::input::touch::Touches>()
        .add_message::<MouseMotion>()
        .add_message::<bevy::input::touch::TouchInput>()
        .add_systems(Update, drive);
    app.world_mut().spawn(grid::meadow());
    let id = app
        .world_mut()
        .spawn((
            FirstPersonPlayer::default(),
            Motion::default(),
            Transform::from_xyz(0., 0.5 + STAND, 6.),
        ))
        .id();
    app.update();
    assert!(app.world().get::<Motion>(id).unwrap().grounded);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    for _ in 0..28 {
        app.update();
    }
    assert_eq!(app.world().resource::<Build>().mode, "Glide");
    assert!(app.world().get::<Transform>(id).unwrap().translation.y > STAND + B);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::Space);
    for _ in 0..55 {
        app.update();
    }
    assert!(app.world().get::<Motion>(id).unwrap().grounded);
    assert!(
        (app.world().get::<Transform>(id).unwrap().translation.y - (0.5 + STAND)).abs() < 0.001
    );
}

#[test]
fn swimmer_drifts_with_rotated_water_grid() {
    use bevy::input::touch::{TouchInput, Touches};
    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_secs_f32(0.05));
    app.insert_resource(time)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Touches>()
        .insert_resource(Build {
            active: true,
            ..default()
        })
        .add_message::<MouseMotion>()
        .add_message::<TouchInput>()
        .add_systems(Update, drive);
    let mut water = aether_voxels::water::Water::default();
    let mut cells = grid::Cells::default();
    for y in -8..=0 {
        let p = IVec3::Y * y;
        cells.insert(p, BlockKind::Water.into());
        water.currents.insert(p, Vec3::X);
    }
    app.world_mut().spawn((
        Grid {
            cells,
            source: IVec3::ZERO,
        },
        Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        aether_voxels::water::Field(water.into()),
    ));
    let player = app
        .world_mut()
        .spawn((
            Transform::default(),
            FirstPersonPlayer::default(),
            Motion::default(),
        ))
        .id();
    app.update();
    assert_eq!(app.world().resource::<Build>().mode(), "Swim");
    assert!(app.world().get::<Transform>(player).unwrap().translation.z < 0.);
}
