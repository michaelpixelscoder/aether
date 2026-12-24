//! Unit cubes. Momentum and velocity live in the enclosing grid frame.
use super::*;

fn weight(kind: BlockKind) -> f32 {
    use BlockKind::*;
    match kind {
        Iron => 7.85,
        Brass => 8.5,
        Stone | Glass | Crystal => 2.5,
        StoneWall => 2.2,
        ReinforcedStone => 3.,
        ReinforcedWood => 1.2,
        Dirt | Grass | Path | BrickWall | Plaster => 1.7,
        Leaf | Bush | Flower | Foam | Canvas => 0.1,
        Rope | WoodenPlank | Trunk | Branch | Fir | Oak => 0.65,
        Lantern | Water | Roof => 1.,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Mass {
    pub total: f32,
    pub center: Vec3,
    inverse: Mat3,
    radius: f32,
}
impl Mass {
    pub fn from_cells<'a>(
        cells: impl Iterator<Item = (&'a IVec3, &'a Block)> + Clone,
    ) -> Option<Self> {
        let mut total = 0.;
        let mut center = Vec3::ZERO;
        for (p, b) in cells.clone() {
            let m = weight(b.kind);
            center += m * p.as_vec3();
            total += m;
        }
        if total == 0. {
            return None;
        }
        center /= total;
        // Parallel axis theorem plus the inertia of each solid unit cube.
        let mut tensor = Mat3::IDENTITY * (total / 6.);
        let mut radius = 0f32;
        for (p, b) in cells {
            let r = p.as_vec3() - center;
            radius = radius.max(r.length());
            tensor += (Mat3::IDENTITY * r.length_squared()
                - Mat3::from_cols(r * r.x, r * r.y, r * r.z))
                * weight(b.kind);
        }
        Some(Self {
            total,
            center,
            inverse: tensor.inverse(),
            radius: radius + 0.87,
        })
    }
    pub fn spin(self, q: Quat, momentum: Vec3) -> Vec3 {
        q * (self.inverse * (q.inverse() * momentum))
    }
    // Linear and angular response per unit impulse at a given lever arm.
    pub fn response(self, q: Quat, r: Vec3, n: Vec3) -> (f32, Vec3) {
        let torque = r.cross(n);
        let turn = self.spin(q, torque);
        (1. / self.total + turn.dot(torque), turn)
    }
    pub fn shift(self, pose: &mut Transform, travel: Vec3, turn: Vec3) {
        let pivot = pose.transform_point(self.center);
        pose.rotation =
            (Quat::from_scaled_axis(turn.clamp_length_max(0.35)) * pose.rotation).normalize();
        pose.translation = pivot + travel - pose.rotation * self.center;
    }
}

pub(crate) fn rotate_to(pose: &mut Transform, pivot: Vec3, q: Quat) {
    pose.translation += pose.rotation * pivot - q * pivot;
    pose.rotation = q;
}

impl Tree {
    // Pivot in the selected entity's own coordinates. Groups and flexible
    // parts use their visible bounds when no rigid mass is available.
    pub fn pivot(&self) -> Vec3 {
        if self.focus == 0 {
            return self
                .hull_mass
                .map_or_else(|| self.nodes[0].bounds.center(), |m| m.center);
        }
        if let Some(m) = self.nodes[self.focus].part.as_ref().and_then(|p| p.mass()) {
            return m.center;
        }
        let frame = self.local_pose(self.focus);
        frame.rotation.inverse() * (self.bounds().center() - frame.translation)
    }
}

impl Part {
    pub fn mass(&self) -> Option<Mass> {
        Mass::from_cells(self.voxels.iter().map(|(p, b)| (p, b)))
    }
    pub(super) fn integrate(
        &mut self,
        frame: Transform,
        gravity: Vec3,
        grid: Option<&Grid>,
        dt: f32,
    ) {
        let Some(m) = self.mass() else { return };
        let mut pose = frame * self.pose;
        let speed = self.velocity.length()
            + gravity.length() * dt
            + m.radius * m.spin(pose.rotation, self.momentum).length();
        let steps = (dt * (speed / 0.22).max(120.)).ceil().clamp(1., 64.) as usize;
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.velocity += gravity * h;
            self.momentum *= (-0.15 * h).exp();
            let turn = m.spin(pose.rotation, self.momentum) * h;
            m.shift(&mut pose, self.velocity * h, turn);
            let Some(grid) = grid else { continue };
            // Sample inset corners, using a small contact radius to round the edges.
            let mut contacts = Vec::new();
            for (p, _) in &self.voxels {
                for i in 0..8 {
                    let sign = |bit| if i & bit == 0 { -0.42 } else { 0.42 };
                    let corner =
                        pose.transform_point(p.as_vec3() + Vec3::new(sign(1), sign(2), sign(4)));
                    let push = grid.resolve(corner, 0.08) - corner;
                    if push.length_squared() > 1e-12 {
                        let n = push.normalize();
                        contacts.push((
                            corner - pose.transform_point(m.center) - n * 0.08,
                            n,
                            push.length(),
                        ));
                    }
                }
            }
            if contacts.is_empty() {
                continue;
            }
            // Split positional correction from impact impulses to avoid adding energy.
            let mut dx = Vec3::ZERO;
            let mut dr = Vec3::ZERO;
            for _ in 0..6 {
                for &(r, n, depth) in &contacts {
                    let (k, turn) = m.response(pose.rotation, r, n);
                    let correction = (depth - n.dot(dx + dr.cross(r))).max(0.) / k;
                    dx += n * (correction / m.total);
                    dr += turn * correction;
                    let v = self.velocity + m.spin(pose.rotation, self.momentum).cross(r);
                    let j = (-v.dot(n) / k).max(0.);
                    if j <= 0. {
                        continue;
                    }
                    self.velocity += n * (j / m.total);
                    self.momentum += r.cross(n) * j;
                    let v = self.velocity + m.spin(pose.rotation, self.momentum).cross(r);
                    let tangent = (v - n * v.dot(n)).normalize_or_zero();
                    let friction = -tangent
                        * (v.dot(tangent) / m.response(pose.rotation, r, tangent).0).min(0.55 * j);
                    self.velocity += friction / m.total;
                    self.momentum += r.cross(friction);
                }
            }
            m.shift(&mut pose, dx, dr);
        }
        self.pose.translation = frame.rotation.inverse() * (pose.translation - frame.translation);
        self.pose.rotation = (frame.rotation.inverse() * pose.rotation).normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iron_end_is_heavier_and_rotation_preserves_center() {
        let mut p = Part {
            voxels: vec![
                (IVec3::ZERO, BlockKind::WoodenPlank.into()),
                (IVec3::X, BlockKind::Iron.into()),
            ],
            ..default()
        };
        let m = p.mass().unwrap();
        assert!(m.center.x > 0.9 && m.center.x < 1.);
        rotate_to(&mut p.pose, m.center, Quat::from_rotation_z(1.));
        assert!(p.pose.transform_point(m.center).distance(m.center) < 1e-5);
        p.momentum = Vec3::Y;
        for _ in 0..120 {
            p.integrate(Transform::IDENTITY, Vec3::ZERO, None, 1. / 60.);
        }
        assert!(p.pose.rotation.is_normalized());
        assert!(p.pose.transform_point(m.center).distance(m.center) < 1e-4);
        p.freeze();
        assert_eq!(p.momentum, Vec3::ZERO);
    }
    #[test]
    fn suspended_load_turns_only_on_offset_pull() {
        for x in [0., 0.5] {
            let mut t = Tree::new("Ship", "Deck");
            t.attach(
                "Line",
                Part::span(Vec3::Y * 4., Vec3::ZERO, Pattern::new(8, 1)),
                false,
            );
            let line = t.focus;
            t.attach(
                "Load",
                Part {
                    pose: Transform::from_xyz(-x, -0.5, 0.),
                    dynamic: true,
                    voxels: vec![(IVec3::ZERO, BlockKind::Iron.into())],
                    ..default()
                },
                false,
            );
            let id = t.focus;
            let pin = Pin {
                body: Entity::PLACEHOLDER,
                target: Some(id),
                point: Vec3::new(x, 0.5, 0.),
            };
            t.bind(line, 1, Some(pin));
            let mut peak = 0f32;
            for _ in 0..600 {
                t.nodes[id].part.as_mut().unwrap().integrate(
                    Transform::IDENTITY,
                    Vec3::NEG_Y * 9.81,
                    None,
                    1. / 60.,
                );
                t.constrain_loads();
                assert!(t.pin_position(pin).unwrap().distance(Vec3::Y * 4.) < 4.321);
                let load = t.nodes[id].part.as_ref().unwrap();
                peak = peak.max(load.momentum.length());
                assert!(load.pose.rotation.is_normalized());
                assert!(load.pose.translation.y < -0.45);
            }
            if x == 0. {
                assert_eq!(peak, 0.)
            } else {
                assert!(peak > 0.5);
            }
        }
    }
    #[test]
    fn falling_tilted_cube_tips_and_settles() {
        let mut world = VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into());
        for x in -5..=5 {
            for z in -5..=5 {
                world
                    .blocks
                    .insert(IVec3::new(x, 0, z), BlockKind::Stone.into());
            }
        }
        let owners = HashMap::new();
        let grid = Grid {
            world: &world,
            owners: &owners,
            solid: &[true, true],
        };
        let mut p = Part {
            pose: Transform::from_xyz(0., 2., 0.).with_rotation(Quat::from_rotation_z(0.35)),
            voxels: vec![(IVec3::ZERO, BlockKind::Iron.into())],
            ..default()
        };
        let mut peak = 0f32;
        for _ in 0..180 {
            p.integrate(
                Transform::IDENTITY,
                Vec3::NEG_Y * 9.81,
                Some(&grid),
                1. / 60.,
            );
            peak = peak.max(p.momentum.length());
        }
        assert!(peak > 1.);
        assert!((p.pose.translation.y - 1.).abs() < 0.01, "{:?}", p.pose);
        assert!(p.velocity.length() < 0.05, "{:?}", p.velocity);
    }
}
