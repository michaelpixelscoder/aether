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
    quiet: f32,
    pub sleeping: bool,
    rest_pose: Transform,
    pub distant: bool,
    grounded: bool,
    sway: f32,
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
            quiet: 0.,
            sleeping: false,
            rest_pose: Transform::IDENTITY,
            distant: false,
            grounded: false,
            sway: 0.,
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
    radius: f32,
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
            radius: cells
                .keys()
                .map(|p| p.as_vec3().length_squared())
                .fold(0., f32::max)
                .sqrt()
                + 1.,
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
        let _scope = crate::profile::scope("vehicles.scan");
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
    on_ground: bool,
    traction: f32,
    grip: [f32; 2],
    buoyancy: f32,
    drift: Vec3,
}
impl Demand {
    fn support(
        &mut self,
        bus: &Bus,
        hull: &Cells,
        cells: &Cells,
        relative: bevy::math::Affine3A,
        water: Option<&aether_voxels::water::Water>,
        rotation: Quat,
        now: f32,
    ) {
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
                if !self.on_ground && (bus.lift > 0. || self.buoyancy > 0.) {
                    self.on_ground = cells
                        .get(&(q - 0.55 * Vec3::Y).round().as_ivec3())
                        .is_some_and(|b| !aether_voxels::water::liquid(b));
                }
                let height = if cells.get(&cell).is_some_and(aether_voxels::water::liquid) {
                    1.
                } else {
                    water.map_or(0., |w| w.fill(cell, now))
                };
                if height > 0. {
                    let fraction = (cell.y as f32 + height - q.y).clamp(0., 1.);
                    let displaced = fraction * 2.7 / bus.mass;
                    self.buoyancy += displaced;
                    if let Some(w) = water {
                        self.drift += rotation * w.current(cell, now) * displaced;
                    }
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
    // Render-space motion only. Never feed this back into collision or ropes.
    pub fn bob(&self, t: f32, seed: f32) -> Vec3 {
        let a = t * 1.41 + seed;
        let b = t * 2.37 - seed;
        self.sway
            * Vec3::new(
                0.023 * b.sin(),
                0.085 * a.sin() + 0.031 * b.cos(),
                0.022 * (a * 0.71).sin(),
            )
    }
    fn settle(&mut self, bus: &Bus, demand: &Demand, dt: f32, piloted: bool) {
        let afloat = demand.buoyancy > 0.;
        let flying = bus.lift >= bus.mass;
        let grounded = self.grounded || demand.on_ground || demand.traction > 0.;
        let goal = if grounded {
            0.
        } else if afloat {
            1.
        } else if flying {
            0.62
        } else {
            0.
        };
        self.sway += (goal - self.sway) * (dt * 5.).min(1.);
        if !piloted
            && (grounded || afloat || flying)
            && self.velocity.length_squared() < 0.015 * 0.015
            && self.yaw_rate.abs() < 0.005
            && demand.drift.length_squared() < 0.0001
        {
            self.quiet += dt;
        } else {
            self.quiet = 0.;
        }
        self.sleeping = self.quiet >= 0.6;
        if self.sleeping {
            self.velocity = Vec3::ZERO;
            self.yaw_rate = 0.;
            self.remainder = 0.;
        }
    }

    // The new centre of mass needs its own altitude reference.
    pub fn detached(self) -> Self {
        Self {
            altitude: None,
            remainder: 0.,
            quiet: 0.,
            sleeping: false,
            rest_pose: Transform::IDENTITY,
            distant: false,
            grounded: false,
            sway: 0.,
            ..self
        }
    }
    pub fn hover(
        &mut self,
        water: Option<&aether_voxels::water::Water>,
        rotation: Quat,
        now: f32,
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
        demand.support(
            bus,
            hull,
            ground,
            inv * pose.compute_affine(),
            water,
            rotation,
            now,
        );
        self.advance(pose, bus, &demand, gravity, dt, blocked);
        self.settle(bus, &demand, dt, false);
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
        self.grounded = false;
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
            let flow = d.drift / d.buoyancy;
            force += bus.mass * (flow - self.velocity).with_y(0.) * 0.65;
            force.y += bus.mass * flow.y * 5.;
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
                self.grounded |= i == 1 && self.velocity.y < 0.;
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
#[derive(Default)]
pub struct Neighborhood {
    poses: std::collections::HashMap<Entity, Transform>,
    gravity: Option<f32>,
    last_time: f32,
}
pub fn update(
    mut neighborhood: Local<Neighborhood>,
    changed: Query<(), Or<(Changed<Grid>, Changed<aether_voxels::water::Field>)>>,
    fields: Query<&aether_voxels::water::Field>,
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
    let _time = crate::profile::scope("physics.vehicles");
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
    let now = time.elapsed_secs();
    let mut disturbances = Vec::new();
    let gravity_changed = neighborhood.gravity.replace(b.gravity) != Some(b.gravity);

    let mut current = std::collections::HashMap::new();
    for (id, g, pose, bus, _) in grids.iter() {
        current.insert(id, *pose);

        if changed.contains(id) || neighborhood.poses.get(&id) != Some(pose) {
            let radius = bus.map_or_else(
                || {
                    if g.cells.len() > 50000 {
                        f32::INFINITY
                    } else {
                        g.cells
                            .keys()
                            .map(|p| p.as_vec3().length_squared())
                            .fold(0., f32::max)
                            .sqrt()
                            + 1.
                    }
                },
                |b| b.radius,
            );
            let owner = (!changed.contains(id)).then_some(id);
            disturbances.push((owner, pose.translation, radius));
            if let Some(old) = neighborhood.poses.get(&id) {
                disturbances.push((owner, old.translation, radius));
            }
        }
        if let Ok(field) = fields.get(id) {
            for (&p, &at) in &field.arrival {
                if at > neighborhood.last_time && at <= now {
                    disturbances.push((None, pose.transform_point(p.as_vec3()), 1.));
                }
            }
        }
    }
    let removed = neighborhood
        .poses
        .keys()
        .any(|id| !current.contains_key(id));
    neighborhood.poses = current;
    neighborhood.last_time = now;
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
        let disturbed = gravity_changed
            || removed
            || disturbances.iter().any(|(owner, p, r)| {
                (*owner != Some(id)
                    || (state.sleeping
                        && !pose
                            .translation
                            .abs_diff_eq(state.rest_pose.translation, 0.0001))
                    || (state.sleeping
                        && !pose.rotation.abs_diff_eq(state.rest_pose.rotation, 0.00001)))
                    && !owner.is_some_and(|other| carried.get(other).is_ok_and(|c| c.0 == id))
                    && pose.translation.distance_squared(*p) < (bus.radius + r + 4.).powi(2)
            });
        let far = pose.translation.distance(eye.translation) > bus.radius + 120. * B;
        let suspend = far && pilot.is_none() && !disturbed;
        if suspend {
            if !state.distant {
                state.distant = true;
                updates.push((id, pose, state));
            }
            continue;
        }
        let disturbed = disturbed || state.distant;
        state.distant = false;
        if pilot.is_none() && !disturbed && state.sleeping && state.velocity.length_squared() < 1e-8
        {
            continue;
        }
        if state.sleeping || pilot.is_some() {
            state.quiet = 0.;
            state.sleeping = false;
        }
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
            .filter(|(other, _, t, other_bus, ..)| {
                other_bus.is_none_or(|o| {
                    pose.translation.distance_squared(t.translation)
                        < (o.radius + bus.radius + 14.).powi(2)
                }) && *other != id
                    && !carried.get(*other).is_ok_and(|parent| parent.0 == id)
            })
            .map(|(other_id, other, t, _, _)| {
                (
                    &other.cells,
                    t.compute_affine().inverse(),
                    fields.get(other_id).ok().map(|f| f.0.as_ref()),
                    t.rotation,
                )
            })
            .collect();
        // Sample contacts in each other grid's frame. Only submerged cells displace water.
        let support_scope = crate::profile::scope("vehicles.support");
        for (cells, inv, water, rotation) in &obstacles {
            let relative = *inv * pose.compute_affine();
            demand.support(
                bus,
                &g.cells,
                cells,
                relative,
                *water,
                *rotation,
                time.elapsed_secs(),
            );
        }
        drop(support_scope);
        let step_scope = crate::profile::scope("vehicles.step");
        let blocked = |candidate: Transform| {
            obstacles.iter().any(|(cells, inv, ..)| {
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
        drop(step_scope);
        state.settle(bus, &demand, time.delta_secs(), pilot.is_some());
        if state.sleeping {
            state.rest_pose = pose;
        }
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
        if *tr != pose {
            *tr = pose;
        }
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
    fn sleeping_craft_wakes_on_proximity_edits_and_incoming_water() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<Build>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (scan, update).chain());
        let ship = app
            .world_mut()
            .spawn(Grid {
                cells: machines::skiff(),
                source: IVec3::ZERO,
            })
            .id();
        let other = app
            .world_mut()
            .spawn((
                Grid {
                    cells: Cells::from([(IVec3::ZERO, Stone.into())]),
                    source: IVec3::ZERO,
                },
                Fixed,
                Transform::from_xyz(0., -50., 0.),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                FirstPersonPlayer::default(),
                movement::Motion::default(),
                Transform::from_xyz(0., 10., 0.),
            ))
            .id();
        let tick = |app: &mut App, n| {
            for _ in 0..n {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(std::time::Duration::from_secs_f32(1. / 60.));
                app.update();
            }
        };
        let state = |app: &App| *app.world().get::<State>(ship).unwrap();
        tick(&mut app, 55);
        assert!(state(&app).sleeping);
        assert_ne!(state(&app).bob(1., 0.), state(&app).bob(2., 0.));
        app.world_mut()
            .get_mut::<Transform>(other)
            .unwrap()
            .translation
            .y = -8.;
        tick(&mut app, 1);
        assert!(!state(&app).sleeping);
        tick(&mut app, 50);
        assert!(state(&app).sleeping);
        app.world_mut()
            .get_mut::<Grid>(other)
            .unwrap()
            .cells
            .insert(IVec3::X, Stone.into());
        tick(&mut app, 1);
        assert!(!state(&app).sleeping);
        let mut field = aether_voxels::water::Water::default();
        field.arrival.insert(
            IVec3::Y * 8,
            app.world().resource::<Time>().elapsed_secs() + 1.,
        );
        app.world_mut()
            .entity_mut(other)
            .insert(aether_voxels::water::Field(field.into()));
        tick(&mut app, 55);
        assert!(state(&app).sleeping);
        tick(&mut app, 7);
        assert!(!state(&app).sleeping);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = 800.;
        tick(&mut app, 2);
        assert!(state(&app).distant);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = 0.;
        tick(&mut app, 1);
        assert!(!state(&app).distant);
    }
    #[test]
    fn generated_flow_pushes_hull_only_after_arrival() {
        let hull = Cells::from([(IVec3::X, WoodenPlank.into())]);
        let bus = Bus::inspect(&hull);
        let cells = Cells::from([(IVec3::ZERO, Water.into()), (IVec3::NEG_Y, Stone.into())]);
        let mut water = aether_voxels::water::Water::default();
        water.solve(&cells, |_| 1, |p| p.abs().max_element() < 4, 0.);
        let mut demand = Demand::default();
        for now in [0., 1.] {
            demand.support(
                &bus,
                &hull,
                &cells,
                bevy::math::Affine3A::from_translation(Vec3::Y * 0.1),
                Some(&water),
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                now,
            );
            if now == 0. {
                assert_eq!(demand.buoyancy, 0.);
            }
        }
        assert!(demand.buoyancy > 0. && demand.drift.z < 0.);
    }
    #[test]
    fn berth_has_clearance_for_takeoff() {
        let island = aether_voxels::harbor::island().0;
        let mut water = aether_voxels::water::Water::default();
        water.solve(&island.blocks, |_| 1, aether_voxels::harbor::inside, 0.);
        assert_eq!(
            water.current(machines::LAKE.as_ivec3().with_y(19), 10.),
            Vec3::ZERO
        );
        assert!(
            water
                .currents
                .iter()
                .any(|(p, v)| p.z > -78 && p.z < 0 && p.x.abs() < 25 && v.z > 0.5)
        );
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
    assert_eq!(bus.devices.len(), 33);
    for sign in [-1, 1] {
        assert_eq!(
            bus.devices
                .iter()
                .filter(|m| m.kind == Kind::Propeller && m.face == IVec3::Z * sign)
                .count(),
            2
        );
        let mut state = State {
            velocity: Vec3::Z * sign as f32,
            ..default()
        };
        state.advance(
            &mut Transform::IDENTITY.clone(),
            &bus,
            &Demand::default(),
            9.81,
            0.1,
            |_| false,
        );
        assert!(state.velocity.z.abs() < 0.95);
    }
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
