//! Construct-local control bus. Positions use grid units, velocities m/s.
use super::*;
use aether_voxels::BLOCKS_PER_METRE as B;
use grid::Cells;
use machines::{Kind, Machine};
const H: f32 = 1. / 120.;
pub const CAPACITY: f32 = 1300.;
#[derive(Component)]
pub struct Fixed;
#[derive(Component)]
pub struct CarriedBy(pub Entity);
#[derive(Clone, Copy, Component)]
pub struct State {
    pub velocity: Vec3,
    pub level: bool,
    pub brake: bool,
    yaw_rate: f32,
    angles: [f32; 4],
    wheel_angle: [f32; 2],
    altitude: Option<f32>,
    remainder: f32,
}
impl Default for State {
    fn default() -> Self {
        Self {
            velocity: Vec3::ZERO,
            level: true,
            brake: true,
            yaw_rate: 0.,
            angles: [0.; 4],
            wheel_angle: [0.; 2],
            altitude: None,
            remainder: 0.,
        }
    }
}
#[derive(Component)]
pub struct Bus {
    pub devices: Vec<Machine>,
    pub mass: f32,
    center: Vec3,
    pub lift: f32,
    thrust: [f32; 4],
}
impl Bus {
    pub fn inspect(cells: &Cells) -> Self {
        let devices = machines::detect(cells);
        let mut mass = 0.;
        let mut center = Vec3::ZERO;
        for (p, b) in cells {
            let m = machines::weight(b.kind);
            mass += m;
            center += m * p.as_vec3();
        }
        let mut thrust = [0.; 4];
        let mut lift = 0.;
        for m in &devices {
            match m.kind {
                Kind::Gravity => lift += CAPACITY,
                Kind::Propeller => {
                    thrust[machines::FACES.iter().position(|f| *f == m.face).unwrap()] += 12500.
                }
                _ => {}
            }
        }
        Self {
            devices,
            mass,
            center: center / mass.max(0.01),
            lift,
            thrust,
        }
    }
    pub fn station(&self) -> Option<Machine> {
        self.devices
            .iter()
            .copied()
            .find(|m| matches!(m.kind, Kind::Seat | Kind::Helm))
    }
}
#[derive(Default, Clone)]
pub struct Pilot {
    pub station: Option<(Entity, Machine)>,
    pub nearby: Option<(Entity, Machine)>,
    pub chase: bool,
    pub telemetry: String,
    pub airborne_controls: bool,
}
/// Only the visual mesh rotates. Edits and collisions use the mounted footprint.
#[derive(Component)]
pub struct Rotor(pub IVec3, pub bool);
impl Rotor {
    pub fn rotation(&self, state: &State) -> Quat {
        if self.1 {
            return if self.0.x != 0 {
                Quat::from_rotation_z(-state.wheel_angle[0])
            } else {
                Quat::from_rotation_x(state.wheel_angle[1])
            };
        }
        let i = machines::FACES.iter().position(|f| *f == self.0).unwrap();
        Quat::from_axis_angle(self.0.as_vec3(), state.angles[i])
    }
}

pub fn scan(
    mut cmd: Commands,
    changed: Query<
        (Entity, &Grid, Option<&State>),
        (Changed<Grid>, Without<Fixed>, Without<grid::Island>),
    >,
) {
    for (id, g, state) in &changed {
        let bus = Bus::inspect(&g.cells);
        if bus.devices.is_empty() && state.is_none() {
            continue;
        }
        if state.is_none() {
            cmd.entity(id).insert(State::default());
        }
        cmd.entity(id).insert(bus);
    }
}
#[derive(Default)]
struct Demand {
    forward: Vec3,
    turn: f32,
    climb: f32,
    boost: bool,
    stop: bool,
    traction: f32,
    grip: [f32; 2],
    buoyancy: f32,
}
impl Demand {
    fn support(&mut self, bus: &Bus, hull: &Cells, cells: &Cells, relative: bevy::math::Affine3A) {
        let at = |p: Vec3| cells.get(&relative.transform_point3(p).round().as_ivec3());
        for wheel in bus.devices.iter().filter(|m| m.kind == Kind::Wheel) {
            let hub = wheel.base + wheel.face.cross(IVec3::Y);
            if at(hub.as_vec3() - 1.96 * Vec3::Y).is_some_and(|b| !aether_voxels::water::liquid(b))
            {
                self.grip[(wheel.face.x == 0) as usize] += 0.25;
                self.traction = (self.traction + 0.25).min(1.);
            }
        }
        {
            for p in hull.keys() {
                let q = relative.transform_point3(p.as_vec3());
                let cell = (q - 0.5 * Vec3::Y).round().as_ivec3();
                if cells.get(&cell).is_some_and(aether_voxels::water::liquid) {
                    let fraction = if cells
                        .get(&(cell + IVec3::Y))
                        .is_some_and(aether_voxels::water::liquid)
                    {
                        1.
                    } else {
                        (cell.y as f32 + 1. - q.y).clamp(0., 1.)
                    };
                    self.buoyancy += fraction * 2.7 / bus.mass;
                }
            }
        }
    }
    fn read(keys: &ButtonInput<KeyCode>, station: Machine) -> Self {
        use KeyCode::*;
        let axis = |a, b| keys.pressed(a) as i32 as f32 - keys.pressed(b) as i32 as f32;
        let f = station.face.as_vec3();
        Self {
            forward: (f * axis(KeyW, KeyS) + f.cross(Vec3::Y) * axis(KeyR, KeyQ))
                .normalize_or_zero(),
            turn: axis(KeyA, KeyD),
            climb: axis(Space, KeyC),
            boost: keys.any_pressed([ShiftLeft, ShiftRight]),
            stop: keys.pressed(KeyX),
            ..default()
        }
    }
}
impl State {
    // The new centre of mass needs its own altitude reference.
    pub fn detached(self) -> Self {
        Self {
            altitude: None,
            remainder: 0.,
            ..self
        }
    }
    pub fn hover(
        &mut self,
        hull: &Cells,
        ground: &Cells,
        inv: bevy::math::Affine3A,
        pose: &mut Transform,
        bus: &Bus,
        gravity: f32,
        dt: f32,
        blocked: impl Fn(Transform) -> bool,
    ) {
        let mut demand = Demand::default();
        demand.support(bus, hull, ground, inv * pose.compute_affine());
        self.advance(pose, bus, &demand, gravity, dt, blocked);
    }
    fn advance(
        &mut self,
        pose: &mut Transform,
        bus: &Bus,
        demand: &Demand,
        gravity: f32,
        dt: f32,
        blocked: impl Fn(Transform) -> bool,
    ) {
        self.remainder += dt.min(0.125);
        while self.remainder >= H {
            self.step(pose, bus, demand, gravity, &blocked);
            self.remainder -= H;
        }
    }

    fn step(
        &mut self,
        pose: &mut Transform,
        bus: &Bus,
        d: &Demand,
        gravity: f32,
        blocked: &impl Fn(Transform) -> bool,
    ) {
        let pivot = pose.transform_point(bus.center);
        let yaw = pose.rotation.to_euler(EulerRot::YXZ).0;
        let power = (bus.lift / bus.mass).min(1.);
        let steering = power.max(d.traction).max(d.buoyancy.min(1.));
        let goal = d.turn * 1.35 * steering;
        if d.turn != 0. || self.level || d.stop {
            self.yaw_rate += (goal - self.yaw_rate).clamp(-4. * steering * H, 4. * steering * H);
        }
        let yaw = Quat::from_rotation_y(yaw + self.yaw_rate * H);
        let mut next = *pose;
        let drive = yaw * d.forward;
        let tilt = (drive * 0.085 + drive.cross(Vec3::Y) * d.turn * 0.13) * power;
        let target = Quat::from_rotation_arc(Vec3::Y, (Vec3::Y + tilt).normalize()) * yaw;
        next.rotation = if self.level || tilt != Vec3::ZERO {
            (Quat::from_rotation_y(self.yaw_rate * H) * pose.rotation)
                .slerp(target, 5. * H * power)
                .normalize()
        } else {
            Quat::from_rotation_y(self.yaw_rate * H) * pose.rotation
        };
        next.translation = pivot - next.rotation * bus.center;
        if next.rotation == pose.rotation || !blocked(next) {
            *pose = next;
        } else {
            self.yaw_rate = 0.;
        }
        // Infinite aether for now. Each face can push only in its positive direction.
        let speed = if bus.lift > 0. {
            8.
        } else if d.buoyancy > 0. {
            3.
        } else {
            4.
        } * if d.boost { 2. } else { 1. };
        let mut force = Vec3::ZERO;
        for (i, (face, max)) in machines::FACES.into_iter().zip(bus.thrust).enumerate() {
            if max == 0. {
                continue;
            }
            let axis = yaw * face.as_vec3();
            let wanted = if d.stop { 0. } else { drive.dot(axis) * speed };
            let speed = self.velocity.dot(axis);
            if wanted > 0. || self.brake || d.stop {
                let thrust = ((wanted - speed) * bus.mass * 2.).clamp(0., max);
                force += axis * thrust;
                self.angles[i] =
                    (self.angles[i] + H * 18. * (thrust / max).sqrt()) % std::f32::consts::TAU;
            }
        }
        for (i, direction) in [Vec3::X, Vec3::Z].into_iter().enumerate() {
            if d.grip[i] == 0. {
                continue;
            }
            let axis = yaw * direction;
            let speed_now = self.velocity.dot(axis);
            let target = if d.stop { 0. } else { drive.dot(axis) * speed };
            let slip = self.velocity.with_y(0.) - axis * speed_now;
            force += bus.mass
                * d.grip[i].min(1.)
                * (axis * ((target - speed_now) * 3.).clamp(-9., 9.) - slip * 9.);
            self.wheel_angle[i] =
                (self.wheel_angle[i] + speed_now * B * H / 1.5) % std::f32::consts::TAU;
        }
        if d.buoyancy > 0. {
            force -= bus.mass * self.velocity.with_y(0.) * 0.65;
            force.y += bus.mass * (gravity * d.buoyancy - self.velocity.y * 5.);
        }
        let height = pivot.y / B;
        let vertical = if d.climb != 0. {
            self.altitude = None;
            (d.climb * speed * 0.55 - self.velocity.y) * 3.
        } else if self.level || d.stop {
            let h = *self.altitude.get_or_insert(height);
            (h - height) * 5. - self.velocity.y * 4.
        } else {
            self.altitude = None;
            0.
        };
        // Gravity engines oppose world gravity, independently of bank angle.
        let lift =
            (gravity * (1. - d.buoyancy).max(0.) + vertical).clamp(0., 9.81 * bus.lift / bus.mass);
        self.velocity += (force / bus.mass + Vec3::Y * (lift - gravity)) * H;
        self.velocity *= 1. - 0.045 * H;
        self.velocity = self.velocity.clamp_length_max(24.);
        for i in [1, 0, 2] {
            let mut next = *pose;
            next.translation[i] += self.velocity[i] * B * H;
            if next.translation[i] == pose.translation[i] {
                continue;
            }
            if blocked(next) {
                self.velocity[i] = 0.;
                if i == 1 {
                    self.altitude = None;
                }
            } else {
                *pose = next;
            }
        }
    }
}

fn station_point(m: Machine) -> Vec3 {
    m.base.as_vec3() + Vec3::Y * 3.
}
pub fn update(
    carried: Query<&CarriedBy>,
    mut b: ResMut<Build>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut player: Single<
        (
            &mut Transform,
            &mut FirstPersonPlayer,
            &mut movement::Motion,
        ),
        Without<Grid>,
    >,
    mut grids: Query<
        (
            Entity,
            &Grid,
            &mut Transform,
            Option<&Bus>,
            Option<&mut State>,
        ),
        Without<FirstPersonPlayer>,
    >,
) {
    let (eye, ctrl, motion) = &mut *player;
    let nearest = grids
        .iter()
        .filter_map(|(id, _, pose, bus, _)| {
            bus?.devices
                .iter()
                .copied()
                .filter(|m| matches!(m.kind, Kind::Seat | Kind::Helm))
                .map(|m| {
                    let v = pose.transform_point(station_point(m)) - eye.translation;
                    (v.length(), id, m)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|v| v.0 < 3. * B)
        .map(|(_, id, m)| (id, m));
    b.pilot.nearby = nearest;
    let interact =
        keys.just_pressed(KeyCode::KeyE) && b.active && !b.skip && !b.exit && !b.inventory;
    if b.pilot.station.is_none() && interact && nearest.is_some() {
        b.pilot.station = nearest;
        b.pilot.chase = true;
        **motion = default();
    } else if let Some((id, m)) = b.pilot.station
        && (interact
            || b.exit
            || !grids.get(id).is_ok_and(|(_, _, _, bus, _)| {
                bus.is_some_and(|bus| {
                    bus.devices
                        .iter()
                        .any(|a| a.base == m.base && a.kind == m.kind)
                })
            }))
    {
        if let Ok((_, _, tr, _, state)) = grids.get(id) {
            let mut exit = None;
            let f = m.face.as_vec3();
            for offset in [
                -f * 5.,
                f * 4.,
                f.cross(Vec3::Y) * 4.,
                -f.cross(Vec3::Y) * 4.,
                Vec3::Y * 6.,
            ] {
                let p = tr.transform_point(
                    m.base.as_vec3() + offset + Vec3::Y * (movement::STAND - 0.49),
                );
                if !grids.iter().any(|(_, g, t, _, _)| {
                    movement::intersects_grid(
                        t.rotation.inverse() * (p - t.translation),
                        movement::STAND,
                        &g.cells,
                    )
                }) {
                    exit = Some(p);
                    break;
                }
            }
            eye.translation = exit.unwrap_or(b.spawn);
            let dir = tr.rotation * f;
            ctrl.yaw = (-dir.x).atan2(-dir.z);
            ctrl.pitch = -0.1;
            motion.velocity = state.map_or(Vec3::ZERO, |s| s.velocity);
        }
        b.pilot.station = None;
    }
    if b.pilot.station.is_some() && keys.just_pressed(KeyCode::KeyV) {
        b.pilot.chase = !b.pilot.chase;
    }
    let mut updates = vec![];
    for (id, g, tr, bus, state) in grids.iter() {
        let (Some(bus), Some(state)) = (bus, state) else {
            continue;
        };
        if g.cells.is_empty() {
            continue;
        }
        let mut state = *state;
        let mut pose = *tr;
        let pilot = b.pilot.station.filter(|(e, _)| *e == id);
        let mut demand = Demand::default();
        if let Some((_, station)) = pilot
            && b.active
            && !b.exit
        {
            demand = Demand::read(&keys, station);
            if keys.just_pressed(KeyCode::KeyZ) {
                state.level = !state.level;
                state.altitude = None;
            }
            if keys.just_pressed(KeyCode::KeyB) {
                state.brake = !state.brake;
            }
        }
        let obstacles: Vec<_> = grids
            .iter()
            .filter(|(other, ..)| {
                *other != id && !carried.get(*other).is_ok_and(|parent| parent.0 == id)
            })
            .map(|(_, other, t, _, _)| (&other.cells, t.compute_affine().inverse()))
            .collect();
        // Sample contacts in each other grid's frame. Only submerged cells displace water.
        for (cells, inv) in &obstacles {
            let relative = *inv * pose.compute_affine();
            demand.support(bus, &g.cells, cells, relative);
        }
        let blocked = |candidate: Transform| {
            obstacles.iter().any(|(cells, inv)| {
                let relative = *inv * candidate.compute_affine();
                g.cells.keys().any(|p| {
                    cells
                        .get(&relative.transform_point3(p.as_vec3()).round().as_ivec3())
                        .is_some_and(|b| !aether_voxels::water::liquid(b))
                })
            })
        };
        state.advance(
            &mut pose,
            bus,
            &demand,
            b.gravity,
            time.delta_secs(),
            blocked,
        );
        if let Some((_, station)) = pilot {
            let f = (pose.rotation * station.face.as_vec3())
                .with_y(0.)
                .normalize_or(Vec3::X);
            let helm = pose.transform_point(station_point(station));
            let (pos, aim) = if b.pilot.chase {
                let target = pose.transform_point(bus.center) + Vec3::Y * 3.;
                let zoom = if g.cells.len() > 2000 { 3.4 } else { 1. };
                (
                    target - f * (35. * zoom) + Vec3::Y * (16. * zoom),
                    target + f * 6.,
                )
            } else {
                let pos =
                    helm - f * 2. + Vec3::Y * if station.kind == Kind::Seat { 2.2 } else { 3. };
                (pos, pos + f * 10. - Vec3::Y)
            };
            **eye = Transform::from_translation(pos).looking_at(aim, Vec3::Y);
            b.pilot.airborne_controls = bus.lift > 0.;
            b.pilot.telemetry = if bus.lift == 0. {
                format!(
                    "{}   {:.1} m/s   {}",
                    station.kind.name(),
                    state.velocity.length(),
                    if demand.traction > 0. {
                        "Ground contact"
                    } else if demand.buoyancy > 0. {
                        "Afloat"
                    } else {
                        "Unsupported"
                    }
                )
            } else {
                format!(
                    "{}    {:.1} m/s    {:.1} m\nLift {:.0}%   Z Level {}   B Brake {}",
                    station.kind.name(),
                    state.velocity.length(),
                    pose.transform_point(bus.center).y / B,
                    100. * bus.lift / bus.mass,
                    if state.level { "on" } else { "off" },
                    if state.brake { "on" } else { "off" }
                )
            };
        } else if b.pilot.station.is_none() {
            let local = tr.rotation.inverse() * (eye.translation - tr.translation);
            if movement::intersects_grid(local - Vec3::Y * 0.13, motion.eye, &g.cells)
                && !movement::intersects_grid(local, motion.eye, &g.cells)
            {
                eye.translation = pose.transform_point(local);
                ctrl.yaw += (pose.rotation * tr.rotation.inverse())
                    .to_euler(EulerRot::YXZ)
                    .0;
            }
        }
        updates.push((id, pose, state));
    }
    for (id, pose, state) in updates {
        let (_, _, mut tr, _, s) = grids.get_mut(id).unwrap();
        *tr = pose;
        *s.unwrap() = state;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flight_capacity_and_orientation_survive_rebuilding() {
        let mut cells = machines::skiff();
        let bus = Bus::inspect(&cells);
        assert_eq!(bus.devices.len(), 9, "{:?}", bus.devices);
        assert!(bus.lift > bus.mass, "{} {}", bus.lift, bus.mass);
        let mut s = State::default();
        let mut pose = Transform::IDENTITY;
        let input = Demand {
            forward: Vec3::X,
            climb: 1.,
            ..default()
        };
        for _ in 0..240 {
            s.step(&mut pose, &bus, &input, 9.81, &|_| false);
        }
        assert!(
            pose.translation.x > 10. && pose.translation.y > 6.,
            "{pose:?}"
        );
        let h = pose.transform_point(bus.center).y;
        for _ in 0..600 {
            s.step(&mut pose, &bus, &default(), 9.81, &|_| false);
        }
        assert!(s.velocity.length() < 0.02);
        assert!((h - pose.transform_point(bus.center).y).abs() < 0.1);
        for m in &bus.devices {
            if m.kind == Kind::Gravity {
                cells.remove(&m.base);
            }
        }
        let damaged = Bus::inspect(&cells);
        assert_eq!(damaged.lift, 0.);
        s.step(&mut pose, &damaged, &input, 9.81, &|_| false);
        assert!(s.velocity.y < 0.);
        for face in machines::FACES {
            for k in Kind::ALL {
                let cells = k
                    .footprint(IVec3::new(1, 2, -3), face)
                    .into_iter()
                    .collect();
                let found = machines::detect(&cells);
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].kind, k);
                if k != Kind::Gravity {
                    assert_eq!(found[0].face, face);
                }
            }
        }
    }
    #[test]
    fn berth_has_clearance_for_takeoff() {
        let island = aether_voxels::harbor::island().0;
        let ship = aether_voxels::harbor::cloudrunner().0;
        let to_ship = aether_voxels::harbor::transform();
        let to_island = to_ship.compute_affine().inverse();
        for p in ship.blocks.keys() {
            let q = to_island.transform_point3(p.as_vec3()).round().as_ivec3();
            assert!(!island.blocks.contains_key(&q), "ship intersects {q}");
        }
        for (hull, origin) in [
            (machines::rover(), machines::ROAD),
            (machines::launch(), machines::LAKE),
        ] {
            for p in hull.keys() {
                let q = *p + origin.as_ivec3();
                assert!(
                    !island
                        .blocks
                        .get(&q)
                        .is_some_and(|b| !aether_voxels::water::liquid(b)),
                    "vehicle intersects {q}"
                );
            }
            let surface = if origin == machines::ROAD { 21 } else { 19 };
            let mut underneath = origin.as_ivec3();
            underneath.y = surface;
            assert_eq!(
                island.blocks[&underneath].kind,
                if origin == machines::ROAD {
                    WoodenPlank
                } else {
                    Water
                }
            );
        }
        for p in machines::skiff().keys() {
            for y in 0..=18 {
                let q = *p + machines::BERTH.as_ivec3() + IVec3::Y * y;
                assert!(!island.blocks.contains_key(&q), "island {q}");
                assert!(
                    !ship
                        .blocks
                        .contains_key(&to_ship.transform_point(q.as_vec3()).round().as_ivec3()),
                    "ship {q}"
                );
            }
        }
    }

    #[test]
    fn overloaded_construct_lands_and_can_take_off_after_unloading() {
        let mut bus = Bus::inspect(&machines::skiff());
        let unloaded = bus.mass;
        bus.mass = bus.lift * 2.;
        let mut pose = Transform::from_xyz(0., 8., 0.);
        let mut state = State::default();
        let climb = Demand {
            climb: 1.,
            ..default()
        };
        let ground = |t: Transform| t.translation.y < 0.;
        for _ in 0..240 {
            state.step(&mut pose, &bus, &climb, 9.81, &ground);
        }
        assert!((0.0..0.2).contains(&pose.translation.y));
        assert_eq!(state.velocity.y, 0.);
        bus.mass = unloaded;
        for _ in 0..120 {
            state.step(&mut pose, &bus, &climb, 9.81, &ground);
        }
        assert!(pose.translation.y > 1.);
    }

    #[test]
    fn forward_key_does_not_fire_a_sideways_motor() {
        let mut g: Cells = Kind::Propeller
            .footprint(IVec3::ZERO, IVec3::Z)
            .into_iter()
            .collect();
        g.extend(Kind::Gravity.footprint(IVec3::X * 5, IVec3::X));
        let bus = Bus::inspect(&g);
        let mut s = State::default();
        let mut tr = Transform::IDENTITY;
        for dir in [Vec3::X, Vec3::NEG_Z, Vec3::Z] {
            s.step(
                &mut tr,
                &bus,
                &Demand {
                    forward: dir,
                    ..default()
                },
                9.81,
                &|_| false,
            );
            assert_eq!(s.velocity.z > 0., dir == Vec3::Z);
            assert_eq!(s.angles[1] > 0., dir == Vec3::Z);
        }
    }
    #[test]
    fn board_turn_boost_land_leave() {
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(1. / 60.));
        app.insert_resource(time)
            .insert_resource(Build {
                active: true,
                ..default()
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (scan, update).chain());
        let ship = app
            .world_mut()
            .spawn(Grid {
                cells: machines::skiff(),
                source: IVec3::ZERO,
            })
            .id();
        let player = app
            .world_mut()
            .spawn((
                FirstPersonPlayer::default(),
                movement::Motion::default(),
                Transform::from_xyz(-1., 7., 0.),
            ))
            .id();
        let mut step = |keys: &[KeyCode], frames: usize| {
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.reset_all();
            for k in keys {
                input.press(*k);
            }
            for _ in 0..frames {
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .clear();
            }
            (
                *app.world().get::<Transform>(ship).unwrap(),
                *app.world().get::<State>(ship).unwrap(),
                app.world().resource::<Build>().pilot.station.is_some(),
            )
        };
        use KeyCode::*;
        assert!(step(&[KeyE], 1).2);
        let (a, s, _) = step(&[Space, KeyW, ShiftLeft], 180);
        assert!(s.velocity.x > 8. && a.translation.y > 10.);
        let (b, _, _) = step(&[KeyA, KeyC], 90);
        assert!(b.rotation.angle_between(a.rotation) > 0.5);
        let (c, _, _) = step(&[KeyC], 100);
        assert!(c.translation.y < b.translation.y);
        let (_, s, _) = step(&[KeyZ, KeyB], 1);
        assert!(!s.level && !s.brake);
        assert!(!step(&[KeyE], 1).2);
        assert!(
            app.world()
                .get::<Transform>(player)
                .unwrap()
                .translation
                .distance(c.translation)
                < 12.
        );
    }
}

#[test]
fn harbor_vehicles_move_on_their_own_support() {
    use aether_voxels::harbor;
    let ship = harbor::cloudrunner().0;
    let bus = Bus::inspect(&ship.blocks);
    for cells in [ship.blocks, machines::rover(), machines::launch()] {
        let mut grid = Grid {
            cells,
            source: IVec3::ZERO,
        };
        let pieces = grid.separate();
        assert!(
            pieces.is_empty(),
            "{:?}",
            pieces
                .iter()
                .map(|g| (g.source, g.cells.len()))
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(bus.devices.len(), 29);
    assert!(bus.mass < bus.lift, "{} vs {}", bus.mass, bus.lift);
    for (cells, water) in [(machines::rover(), false), (machines::launch(), true)] {
        let bus = Bus::inspect(&cells);
        assert_eq!(bus.devices.len(), if water { 3 } else { 5 });
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(1. / 60.));
        app.insert_resource(time)
            .insert_resource(Build {
                active: true,
                ..default()
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (scan, update).chain());
        let h = if water { 0. } else { 3. };
        let id = app
            .world_mut()
            .spawn((
                Grid {
                    cells,
                    source: IVec3::ZERO,
                },
                Transform::from_xyz(0., h, 0.),
            ))
            .id();
        let mut floor = Cells::new();
        for x in -18..=62 {
            for z in -15..=15 {
                for y in (if water { -6 } else { 0 })..=0 {
                    floor.insert(
                        IVec3::new(x, y, z),
                        if water { Water } else { Stone }.into(),
                    );
                }
            }
        }
        app.world_mut().spawn((
            Grid {
                cells: floor,
                source: IVec3::ZERO,
            },
            Fixed,
        ));
        app.world_mut().spawn((
            FirstPersonPlayer::default(),
            movement::Motion::default(),
            Transform::from_xyz(0., h + 6., 0.),
        ));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyE);
        app.update();
        assert!(app.world().resource::<Build>().pilot.station.is_some());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        for _ in 0..80 {
            app.update();
        }
        let pose = app.world().get::<Transform>(id).unwrap();
        assert!(
            pose.translation.x > 8. && pose.translation.y > -3. && pose.translation.y < 3.,
            "{water} {pose:?}"
        );
    }
}
