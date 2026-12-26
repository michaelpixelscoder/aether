//! Independent, parent-relative entities. Flexible geometry stays in its own local frame.
use super::*;
pub(super) mod rigid;
use aether_flexible::*;
use hierarchy::{Bounds, Tree};
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub struct TileMaterial {
    pub color: [u8; 3],
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Dynamics {
    pub thickness: f32,
    pub gap: f32,
    pub damping: f32,
    pub wind: f32,
    pub gravity: f32,
}
impl Default for Dynamics {
    fn default() -> Self {
        Self {
            thickness: 0.08,
            gap: 0.,
            damping: 0.015,
            wind: 1.,
            gravity: 1.,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Pattern {
    #[serde(default)]
    pub dynamics: Dynamics,
    pub width: usize,
    pub height: usize,
    pub tiles: Vec<TileMaterial>,
}
impl Pattern {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            dynamics: Dynamics {
                thickness: if height == 1 { 0.20 } else { 0.08 },
                ..default()
            },
            width,
            height,
            tiles: vec![
                TileMaterial {
                    color: if height == 1 {
                        [167, 105, 55]
                    } else {
                        [42, 82, 145]
                    }
                };
                width * height
            ],
        }
    }
    pub fn valid(&self) -> bool {
        let d = &self.dynamics;
        (0.01..=1.).contains(&d.thickness)
            && (0.0..=0.8).contains(&d.gap)
            && (0.0..=0.5).contains(&d.damping)
            && (0.0..=4.).contains(&d.wind)
            && (0.0..=4.).contains(&d.gravity)
            && (2..=64).contains(&self.width)
            && (1..=64).contains(&self.height)
            && self.tiles.len() == self.width * self.height
    }
}
#[derive(Resource, Clone)]
pub struct Simulation {
    pub running: bool,
    pub wind: f32,
    pub gravity: f32,
    elapsed: f32,
}
impl Default for Simulation {
    fn default() -> Self {
        Self {
            running: false,
            wind: 4.,
            gravity: 9.81,
            elapsed: 0.,
        }
    }
}
struct Grid<'a> {
    world: &'a VoxelWorld,
    owners: &'a HashMap<IVec3, usize>,
    solid: &'a [bool],
}
impl Grid<'_> {
    fn occupied(&self, p: IVec3) -> bool {
        self.world.blocks.get(&p).is_some_and(|b| !water::liquid(b))
            && self.solid[self.owners.get(&p).copied().unwrap_or(1)]
    }
    fn resolve(&self, p: Vec3, radius: f32) -> Vec3 {
        let mut adjusted = p;
        let base = p.round().as_ivec3();
        let extent = radius + 0.5;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let c = base + IVec3::new(dx, dy, dz);
                    let d = adjusted - c.as_vec3();
                    if d.abs().max_element() >= extent || !self.occupied(c) {
                        continue;
                    }
                    let mut best = 2.;
                    let mut push = Vec3::ZERO;
                    for axis in IVec3::AXES {
                        for normal in [axis, -axis] {
                            let depth = extent - normal.as_vec3().dot(d);
                            if depth < best && !self.occupied(c + normal) {
                                best = depth;
                                push = normal.as_vec3() * depth;
                            }
                        }
                    }
                    adjusted += push;
                }
            }
        }
        adjusted
    }
}
impl Part {
    pub fn freeze(&mut self) {
        self.velocity = Vec3::ZERO;
        self.momentum = Vec3::ZERO;
        if let Some(state) = &mut self.flight {
            let (level, brake) = (state.level, state.brake);
            *state = default();
            state.level = level;
            state.brake = brake;
        }
        for n in &mut self.graph.nodes {
            n.previous_position = n.position;
        }
    }
    pub fn line(a: Vec3, b: Vec3, segments: usize, sag: f32) -> Self {
        let mut part = Self::span(a, b, Pattern::new(segments + 1, 1));
        for (i, node) in part.graph.nodes.iter_mut().enumerate() {
            let u = i as f32 / segments as f32;
            node.position -= part.pose.rotation.inverse() * Vec3::Y * (4. * u * (1. - u) * sag);
        }
        part.set_rest_shape();
        part.dynamic = true;
        part
    }
    pub fn set_rest_shape(&mut self) {
        self.freeze();
        for c in &mut self.graph.constraints {
            let d = &mut c.distance;
            d.rest_length = self.graph.nodes[d.a]
                .position
                .distance(self.graph.nodes[d.b].position);
        }
        self.graph.invalidate_solver_cache();
    }
    fn simulate(
        &mut self,
        frame: Transform,
        gravity: Vec3,
        wind: Vec3,
        grid: Option<&Grid>,
        dt: f32,
    ) {
        if !self.dynamic || dt <= 0. {
            return;
        }
        let pose = frame * self.pose;
        if let Some(sheet) = &self.sheet {
            let d = &sheet.dynamics;
            let g = &mut self.graph;
            let acceleration = pose.rotation.inverse() * (gravity * d.gravity + wind * d.wind);
            g.step(
                dt,
                &vec![acceleration; g.nodes.len()],
                SolverConfig {
                    substeps: 2,
                    iterations: 10,
                    damping: d.damping,
                },
            );
            if let Some(grid) = grid {
                for node in &mut g.nodes {
                    if node.is_fixed() {
                        continue;
                    }
                    let p = pose.transform_point(node.position);
                    let push = grid.resolve(p, d.thickness * 0.5) - p;
                    if push.length_squared() > 0. {
                        node.position += pose.rotation.inverse() * push;
                        node.previous_position = node.position;
                    }
                }
            }
        } else if !self.voxels.is_empty() {
            self.integrate(frame, gravity, grid, dt);
        }
    }
}

/// Points are local to the target voxel entity, or body-local on the grid.
#[derive(Clone, Copy, Debug)]
pub struct Pin {
    pub body: Entity,
    pub target: Option<usize>,
    pub point: Vec3,
}

#[derive(Clone)]
pub struct Part {
    pub flight: Option<aether_sandbox::flight::State>,
    pub pins: [Option<Pin>; 2],
    pub pose: Transform,
    pub sheet: Option<Pattern>,
    pub graph: FlexibleGraph,
    pub voxels: Vec<(IVec3, Block)>,
    pub dynamic: bool,
    pub velocity: Vec3,
    pub momentum: Vec3,
}
impl Default for Part {
    fn default() -> Self {
        Self {
            flight: None,
            pins: [None; 2],
            pose: Transform::IDENTITY,
            sheet: None,
            graph: default(),
            voxels: vec![],
            dynamic: false,
            velocity: Vec3::ZERO,
            momentum: Vec3::ZERO,
        }
    }
}
impl Part {
    pub fn span(a: Vec3, b: Vec3, sheet: Pattern) -> Self {
        let (w, h) = (sheet.width, sheet.height);
        let delta = b - a;
        let spacing = delta.length() / (w - 1) as f32;
        let x = delta.normalize();
        let z = x.cross(Vec3::Y).normalize_or(Vec3::Z);
        let rotation = Quat::from_mat3(&Mat3::from_cols(x, z.cross(x).normalize(), z));
        let half = Vec3::new(delta.length(), (h - 1) as f32 * spacing, 0.) * 0.5;
        let mut graph = FlexibleGraph::default();
        let pins = if h == 1 {
            build_rope(&mut graph, -half, half, w - 1, 0.12, 8e-7);
            for edge in &mut graph.constraints {
                edge.distance.rest_length *= 1.08;
            }
            [0, w - 1]
        } else {
            let f = build_fabric(
                &mut graph,
                FabricSpec {
                    width: w,
                    height: h,
                    bottom_left: -half,
                    spacing,
                    mass_per_node: 0.18,
                    compliance: 1.5e-6,
                    include_shear: true,
                },
            );
            [f.node(0, h - 1), f.node(w - 1, h - 1)]
        };
        for i in pins {
            graph.nodes[i] = FlexibleNode::fixed(graph.nodes[i].position);
        }
        Self {
            pose: Transform::from_translation((a + b) * 0.5 - rotation * Vec3::Y * half.y)
                .with_rotation(rotation),
            sheet: Some(sheet),
            graph,
            ..default()
        }
    }
    fn boxes(&self, pose: Transform, mut visit: impl FnMut(Transform, Vec3, [u8; 3])) {
        let Some(sheet) = &self.sheet else {
            for &(p, b) in &self.voxels {
                let c = b.kind.color().to_srgba().to_u8_array();
                visit(
                    pose * Transform::from_translation(p.as_vec3()),
                    Vec3::ONE,
                    [c[0], c[1], c[2]],
                );
            }
            return;
        };
        let g = &self.graph;
        let w = sheet.width;
        let thickness = sheet.dynamics.thickness;
        let fill = 1. - sheet.dynamics.gap;
        let p = |i: usize| g.nodes[i].position;
        for (i, tile) in sheet.tiles.iter().enumerate() {
            let (tr, size) = if sheet.height == 1 {
                if i == 0 {
                    continue;
                }
                let d = p(i) - p(i - 1);
                (
                    Transform::from_translation((p(i) + p(i - 1)) * 0.5)
                        .with_rotation(Quat::from_rotation_arc(Vec3::X, d.normalize_or(Vec3::X))),
                    Vec3::new(d.length() * fill, thickness, thickness),
                )
            } else {
                let dx = p(if i % w == w - 1 { i } else { i + 1 })
                    - p(if i % w == 0 { i } else { i - 1 });
                let x = dx.normalize_or(Vec3::X);
                let y = p(if i + w >= sheet.tiles.len() { i } else { i + w })
                    - p(if i < w { i } else { i - w });
                let z = x.cross(y).normalize_or(Vec3::Z);
                (
                    Transform::from_translation(p(i))
                        .with_rotation(Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))),
                    Vec3::new(
                        dx.length() / if i % w == 0 || i % w == w - 1 { 1. } else { 2. } * fill,
                        y.length()
                            / if i < w || i + w >= sheet.tiles.len() {
                                1.
                            } else {
                                2.
                            }
                            * fill,
                        thickness,
                    ),
                )
            };
            visit(pose * tr, size, tile.color);
        }
    }
}
fn draw_box(out: &mut SurfaceBatch, pose: Transform, size: Vec3, color: [u8; 3]) {
    let c = Color::srgb_u8(color[0], color[1], color[2])
        .to_linear()
        .to_f32_array();
    let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| pose.rotation * (v * size));
    for i in 0..3 {
        for sign in [-1., 1.] {
            let (n, u, v) = (axes[i] * sign, axes[(i + 1) % 3] * sign, axes[(i + 2) % 3]);
            out.quad(
                pose.translation + (n - u - v) * 0.5,
                u,
                v,
                [0., 0., 1., 1.],
                c,
            );
        }
    }
}
type Rigs<'a> = HashMap<Entity, (&'a mut Tree, Transform)>;

fn world_point(rigs: &Rigs, pin: Pin) -> Option<Vec3> {
    let (tree, pose) = rigs.get(&pin.body)?;
    Some(pose.transform_point(tree.pin_position(pin)?))
}

// A body owns a rope's mesh and graph. Each attachment independently
// identifies its body and optional free voxel object within that body.
fn constrain_loads(rigs: &mut Rigs, paused: bool, ship: Entity) {
    let mut links = Vec::new();
    for (&owner, (tree, _)) in rigs.iter() {
        for (line, node) in tree.nodes.iter().enumerate() {
            let Some(part) = &node.part else { continue };
            if part.pins.iter().all(Option::is_none) {
                continue;
            }
            let length: f32 = part
                .graph
                .constraints
                .iter()
                .map(|c| c.distance.rest_length)
                .sum();
            let mut pins = part.pins;
            for (end, pin) in pins.iter_mut().enumerate() {
                let node = &part.graph.nodes[end * (part.graph.nodes.len() - 1)];
                if pin.is_none() && node.is_fixed() {
                    *pin = Some(Pin {
                        body: owner,
                        target: None,
                        point: tree.local_pose(line).transform_point(node.position),
                    });
                }
            }
            links.push((owner, line, pins, length));
        }
    }
    links.sort_by_key(|&(owner, line, _, _)| (owner, line));
    let mut masses = HashMap::new();
    if !paused {
        for (_, _, pins, _) in &links {
            for pin in pins.iter().flatten() {
                if let Some(i) = pin.target
                    && let Some((tree, _)) = rigs.get(&pin.body)
                    && let Some(part) = tree.nodes.get(i).and_then(|n| n.part.as_ref())
                    && part.dynamic
                    && let Some(m) = part.mass()
                {
                    masses.insert((pin.body, i), m);
                }
            }
        }
    }
    // Iterate because several ropes may constrain the same free object.
    for _ in 0..if paused { 0 } else { 6 } {
        for &(_, _, pins, length) in &links {
            let [Some(a), Some(b)] = pins else { continue };
            if (a.body, a.target) == (b.body, b.target) {
                continue;
            }
            let (Some(start), Some(end)) = (world_point(rigs, a), world_point(rigs, b)) else {
                continue;
            };
            let delta = end - start;
            if delta.length_squared() <= length * length {
                continue;
            }
            let n = delta.normalize_or_zero();
            let stretch = delta.length() - length;
            let mut k = 0.;
            let mut separating = 0.;
            let responses = [(a, start, 1.), (b, end, -1.)].map(|(pin, point, sign)| {
                let i = pin.target?;
                let m = *masses.get(&(pin.body, i))?;
                let (tree, tr) = &rigs[&pin.body];
                let pose = tree.local_pose(i);
                let part = tree.nodes[i].part.as_ref()?;
                let r = tr.rotation.inverse()
                    * (point - tr.transform_point(pose.transform_point(m.center)));
                let axis = tr.rotation.inverse() * n * sign;
                let (inv, turn) = m.response(pose.rotation, r, axis);
                k += inv;
                separating -=
                    axis.dot(part.velocity + m.spin(pose.rotation, part.momentum).cross(r));
                Some((pin.body, i, m, axis, r, turn))
            });
            if k == 0. {
                // Floating hull is supported against gravity, but a taut line
                // can move and turn it around its mass center.
                if a.body != b.body && (a.body == ship || b.body == ship) {
                    let (tree, tr) = rigs.get_mut(&ship).unwrap();
                    let (p, axis) = if a.body == ship {
                        (start, n)
                    } else {
                        (end, -n)
                    };
                    if let Some(m) = tree.hull_mass {
                        let (inv, turn) =
                            m.response(tr.rotation, p - tr.transform_point(m.center), axis);
                        let j = stretch / inv;
                        // The linearized angular response is only accurate for small
                        // turns. Project the rotated attachment back onto the
                        // reach sphere, including after a large editor drag.
                        let local = tr.rotation.inverse() * (p - tr.translation);
                        let fixed = if a.body == ship { end } else { start };
                        m.shift(tr, Vec3::ZERO, turn * j);
                        let offset = tr.transform_point(local) - fixed;
                        tr.translation += offset.normalize_or_zero() * length - offset;
                    } else {
                        tr.translation += axis * stretch;
                    }
                }
                continue;
            }
            for (body, i, m, axis, r, turn) in responses.into_iter().flatten() {
                let tree = &mut rigs.get_mut(&body).unwrap().0;
                let parent = tree
                    .local_pose(tree.nodes[i].parent.unwrap())
                    .rotation
                    .inverse();
                let load = tree.nodes[i].part.as_mut().unwrap();
                let j = stretch / k;
                m.shift(
                    &mut load.pose,
                    parent * axis * (j / m.total),
                    parent * turn * j,
                );
                let impulse = axis * (separating.max(0.) / k);
                load.velocity += impulse / m.total;
                load.momentum += r.cross(impulse);
            }
        }
    }
    for (owner, line, pins, _) in links {
        let points = pins.map(|pin| pin.and_then(|p| world_point(rigs, p)));
        let (tree, tr) = rigs.get_mut(&owner).unwrap();
        let pose = *tr * tree.local_pose(line);
        let part = tree.nodes[line].part.as_mut().unwrap();
        let graph = &mut part.graph;
        let last = graph.nodes.len() - 1;
        let mut shifts = [Vec3::ZERO; 2];
        for (end, point) in points.into_iter().enumerate() {
            let Some(point) = point else { continue };
            let local = pose.rotation.inverse() * (point - pose.translation);
            shifts[end] = local - graph.nodes[end * last].position;
            graph.set_fixed_position(end * last, local);
        }
        // Keep the entire span attached during a paused gizmo drag.
        if paused || !part.dynamic {
            for i in 1..last {
                let shift = shifts[0].lerp(shifts[1], i as f32 / last as f32);
                graph.nodes[i].position += shift;
                graph.nodes[i].previous_position += shift;
            }
        }
    }
}

impl Tree {
    pub fn is_rope(&self, id: usize) -> bool {
        self.nodes[id]
            .part
            .as_ref()
            .and_then(|p| p.sheet.as_ref())
            .is_some_and(|s| s.height == 1)
    }

    pub fn pin_position(&self, pin: Pin) -> Option<Vec3> {
        let Some(id) = pin.target else {
            return Some(pin.point);
        };
        let part = self.nodes.get(id)?.part.as_ref()?;
        if part.voxels.is_empty() {
            return None;
        }
        Some(self.local_pose(id).transform_point(pin.point))
    }

    // All transforms are rigid, so distances are comparable in local space.
    pub fn pick_pin(
        &self,
        body: Entity,
        origin: Vec3,
        ray: Vec3,
        mut limit: f32,
    ) -> Option<(f32, Pin)> {
        let mut result = None;
        for (id, node) in self.nodes.iter().enumerate() {
            let Some(part) = &node.part else { continue };
            if part.voxels.is_empty() {
                continue;
            }
            let pose = self.local_pose(id);
            let inv = pose.rotation.inverse();
            let cells = part.voxels.iter().copied().collect();
            if let Some((d, h)) = aether_voxels::trace_filtered(
                inv * (origin - pose.translation),
                inv * ray,
                &cells,
                limit,
                |_| true,
            ) {
                result = Some((
                    d,
                    Pin {
                        body,
                        target: Some(id),
                        point: h.cell.as_vec3() + h.normal.as_vec3() * 0.5,
                    },
                ));
                limit = d;
            }
        }
        result
    }

    pub fn bind(&mut self, line: usize, end: usize, pin: Option<Pin>) {
        let part = self.nodes[line].part.as_mut().unwrap();
        part.pins[end] = pin;
        part.dynamic = true;
        let i = end * (part.graph.nodes.len() - 1);
        let node = &mut part.graph.nodes[i];
        *node = if pin.is_some() {
            FlexibleNode::fixed(node.position)
        } else {
            FlexibleNode::dynamic(node.position, 0.12)
        };
        part.graph.invalidate_solver_cache();
    }

    #[cfg(test)]
    fn constrain_loads(&mut self) {
        constrain_loads(
            &mut HashMap::from([(Entity::PLACEHOLDER, (self, Transform::IDENTITY))]),
            false,
            Entity::PLACEHOLDER,
        );
    }

    // Test the same oriented tile and rope segment boxes that are drawn this frame.
    pub fn pick_part(&self, origin: Vec3, direction: Vec3, mut limit: f32) -> Option<(f32, usize)> {
        let mut hit = None;
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(part) = &n.part else { continue };
            part.boxes(self.local_pose(i), |pose, size, _| {
                let inv = pose.rotation.inverse();
                let offset = inv * (origin - pose.translation);
                let ray = inv * direction;
                let lo = (-size * 0.5 - offset) / ray;
                let hi = (size * 0.5 - offset) / ray;
                let near = lo.min(hi).max_element().max(0.);
                if near < limit && near <= lo.max(hi).min_element() {
                    limit = near;
                    hit = Some((near, i));
                }
            });
        }
        hit
    }

    pub fn local_pose(&self, id: usize) -> Transform {
        let mut pose = Transform::IDENTITY;
        for i in self.path(id) {
            if let Some(part) = &self.nodes[i].part {
                pose = part.pose * pose;
            }
        }
        pose
    }
    pub fn free_parent(&self) -> usize {
        let p = self.parent();
        if self.nodes[p].part.is_some() { p } else { 0 }
    }
    pub fn attach(&mut self, name: &str, mut part: Part, group: bool) {
        let parent = self.free_parent();
        let frame = self.local_pose(parent);
        part.pose.translation =
            frame.rotation.inverse() * (part.pose.translation - frame.translation);
        part.pose.rotation = frame.rotation.inverse() * part.pose.rotation;
        let id = self.add(parent, name, group);
        self.nodes[id].part = Some(Box::new(part));
        self.select(id);
    }
    pub fn free_bounds(&self) -> Bounds {
        let mut b = Bounds::default();
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(part) = &n.part else { continue };
            if !self.path(i).any(|j| j == self.focus) {
                continue;
            }
            let pose = self.local_pose(i);
            for p in &part.graph.nodes {
                b.add(pose.transform_point(p.position).round().as_ivec3())
            }
            for (p, _) in &part.voxels {
                b.add(pose.transform_point(p.as_vec3()).round().as_ivec3())
            }
        }
        if b.count == 0 {
            b.add(self.local_pose(self.focus).translation.round().as_ivec3())
        }
        b
    }
}
#[derive(Component)]
pub(super) struct RigMesh(BlockKind);

#[derive(Component)]
pub(super) struct RigidMesh {
    node: usize,
    debug: DebugState,
    cells: Vec<(IVec3, Block)>,
}

use aether_sandbox::flight::Rotor;

pub(super) fn bob(
    sim: Res<Simulation>,
    bodies: Query<&Body>,
    mut meshes: Query<
        (&ChildOf, Option<&RigidMesh>, &mut Transform),
        Or<(With<VoxelEntity>, With<RigMesh>, With<RigidMesh>)>,
    >,
) {
    for (parent, mesh, mut pose) in &mut meshes {
        let Ok(body) = bodies.get(parent.parent()) else {
            continue;
        };
        if !sim.running && mesh.is_some() {
            continue;
        }
        let mut offset = body
            .editor
            .flight
            .map_or(Vec3::ZERO, |s| s.bob(sim.elapsed, 0.));
        if let Some(mesh) = mesh {
            if let Some(part) = body
                .editor
                .tree
                .nodes
                .get(mesh.node)
                .and_then(|n| n.part.as_ref())
            {
                offset += body.editor.tree.local_pose(mesh.node).translation;
                if let Some(state) = part.flight {
                    offset += state.bob(sim.elapsed, mesh.node as f32);
                }
            } else {
                continue;
            }
        }
        if !sim.running && mesh.is_none() {
            offset = Vec3::ZERO;
        }
        if pose.translation != offset {
            pose.translation = offset;
        }
    }
}

pub(super) fn spin_rotors(
    play: Res<play::Session>,
    mut rotors: Query<(&ChildOf, &Rotor, &mut Transform)>,
    meshes: Query<(&ChildOf, Option<&RigidMesh>)>,
    bodies: Query<&Body>,
) {
    for (parent, rotor, mut pose) in &mut rotors {
        let Ok((owner, mesh)) = meshes.get(parent.parent()) else {
            continue;
        };
        let Ok(body) = bodies.get(owner.parent()) else {
            continue;
        };
        let Some(mesh) = mesh else {
            pose.rotation = body
                .editor
                .flight
                .as_ref()
                .map_or(Quat::IDENTITY, |s| rotor.rotation(s));
            continue;
        };
        let state = body
            .editor
            .tree
            .nodes
            .get(mesh.node)
            .and_then(|node| node.part.as_ref())
            .and_then(|part| part.flight.as_ref())
            .filter(|_| play.running);
        pose.rotation = state.map_or(Quat::IDENTITY, |s| rotor.rotation(s));
    }
}

pub(super) fn rigid_meshes(
    mut commands: Commands,
    bodies: Query<(Entity, &Body)>,
    mut existing: Query<(
        Entity,
        &ChildOf,
        &RigidMesh,
        &mut Transform,
        &mut Visibility,
    )>,
    debug: Res<DebugState>,
    scenes: Res<harbor::Scenes>,
    sel: Res<Selection>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    maps: Res<fittings::Maps>,
) {
    let _time = aether_sandbox::profile::scope("mesh.entities");
    let style = DebugState {
        samples: false,
        ..*debug
    };
    for (id, body) in &bodies {
        let tree = &body.editor.tree;
        let visibility = if !debug.samples && (id == sel.ship || scenes.island) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let mut cached = std::collections::HashSet::new();
        for (entity, parent, cache, mut pose, mut vis) in &mut existing {
            if parent.parent() != id {
                continue;
            }
            let current = tree.nodes.get(cache.node).and_then(|n| n.part.as_ref());
            if cache.debug != style || !current.is_some_and(|part| part.voxels == cache.cells) {
                commands.entity(entity).despawn();
                continue;
            }
            cached.insert(cache.node);
            *pose = tree.local_pose(cache.node);
            *vis = visibility;
        }
        for (node, item) in tree.nodes.iter().enumerate() {
            let Some(part) = &item.part else { continue };
            if part.voxels.is_empty() || cached.contains(&node) {
                continue;
            }
            let parent = commands
                .spawn((
                    RigidMesh {
                        node,
                        debug: style,
                        cells: part.voxels.clone(),
                    },
                    tree.local_pose(node),
                    visibility,
                    ChildOf(id),
                ))
                .id();
            let mut blocks = part.voxels.iter().copied().collect();
            let devices = aether_sandbox::machines::detect(&blocks);
            aether_sandbox::models::spawn(
                &mut commands,
                parent,
                &mut blocks,
                &devices,
                &mut meshes,
                &mut materials,
            );
            spawn_blocks(
                &mut commands,
                parent,
                &blocks,
                style,
                &mut meshes,
                &mut materials,
                &assets,
                &maps,
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Rest {
    quiet: f32,
    pose: Transform,
    revision: u64,
    gravity: f32,
    collide: bool,
    count: usize,
}
#[derive(Default)]
pub(super) struct RestingParts {
    parts: HashMap<(Entity, usize), Rest>,
    previous: f32,
}

pub(super) fn render(
    mut rest: Local<RestingParts>,
    player: Query<&Transform, (With<aether_sandbox::FirstPersonPlayer>, Without<Body>)>,
    water: Res<water::Water>,
    play: Res<play::Session>,
    debug: Res<DebugState>,
    mut commands: Commands,
    mut bodies: Query<(Entity, &mut Body, &mut Transform)>,
    sel: Res<Selection>,
    scenes: Res<harbor::Scenes>,
    time: Res<Time>,
    mut sim: ResMut<Simulation>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    maps: Res<fittings::Maps>,
    mut existing: Query<(&ChildOf, &Mesh3d, &mut Visibility, &RigMesh)>,
) {
    let dt = if sim.running {
        time.delta_secs().min(1. / 30.)
    } else {
        0.
    };
    sim.elapsed += dt;
    let now = time.elapsed_secs();
    let water_changed = water.is_changed()
        || water
            .arrival
            .values()
            .any(|&at| at > rest.previous && at <= now);
    rest.previous = now;
    let eye = player.single().ok().map(|t| t.translation);
    if dt <= 0. {
        rest.parts.clear();
    }
    rest.parts.retain(|(id, i), _| {
        bodies.get(*id).is_ok_and(|(_, b, _)| {
            b.editor
                .tree
                .nodes
                .get(*i)
                .is_some_and(|n| n.part.is_some())
        })
    });
    let wind =
        Vec3::new(-1., 0., 0.35).normalize() * sim.wind * (1. + 0.22 * (sim.elapsed * 1.7).sin());
    let visible = |id| id == sel.ship || scenes.island;
    let island = if scenes.island {
        bodies.get(sel.island).ok().map(|(_, _, t)| *t)
    } else {
        None
    };
    for flexible in [false, true] {
        let _time = aether_sandbox::profile::scope(if flexible {
            "physics.flexible"
        } else {
            "physics.rigid"
        });
        if flexible {
            let mut rigs = bodies
                .iter_mut()
                .filter(|(id, _, _)| visible(*id))
                .map(|(id, body, tr)| (id, (&mut body.into_inner().editor.tree, *tr)))
                .collect();
            constrain_loads(&mut rigs, dt == 0., sel.ship);
            let hull = rigs.get(&sel.ship).map(|(_, tr)| *tr);
            drop(rigs);
            if let Some(position) = hull
                && let Ok((_, _, mut pose)) = bodies.get_mut(sel.ship)
                && *pose != position
            {
                *pose = position;
            }
        }
        for (id, mut body, tr) in &mut bodies {
            if !visible(id) {
                continue;
            }
            let Body { world, editor, .. } = &mut *body;
            let t = &mut editor.tree;
            if id == sel.ship && !flexible && t.mass_revision != Some(world.revision) {
                t.hull_mass = rigid::Mass::from_cells(world.blocks.iter());
                t.mass_revision = Some(world.revision);
            }
            let solid: Vec<_> = (0..t.nodes.len())
                .map(|i| t.path(i).all(|j| t.nodes[j].collide))
                .collect();
            for i in 0..t.nodes.len() {
                if t.nodes[i]
                    .part
                    .as_ref()
                    .is_none_or(|p| p.sheet.is_some() != flexible)
                {
                    continue;
                }
                let frame = t.local_pose(t.nodes[i].parent.unwrap());
                let grid = Grid {
                    world,
                    owners: &t.owners,
                    solid: &solid,
                };
                let part = t.nodes[i].part.as_mut().unwrap();
                if !flexible {
                    let key = (id, i);
                    if !part.dynamic || dt <= 0. || (play.running && part.flight.is_some()) {
                        rest.parts.remove(&key);
                        continue;
                    }
                    let pose = *tr * frame * part.pose;
                    let previous = rest.parts.entry(key).or_default();
                    let stable = previous
                        .pose
                        .translation
                        .abs_diff_eq(pose.translation, 0.001)
                        && previous.pose.rotation.abs_diff_eq(pose.rotation, 0.0001)
                        && previous.gravity == sim.gravity
                        && previous.revision == world.revision
                        && previous.collide == solid[i]
                        && previous.count == part.voxels.len()
                        && !water_changed;
                    let quiet = if stable
                        && part.velocity.length_squared() < 0.0025
                        && part.momentum.length_squared() < 0.0025
                    {
                        previous.quiet + dt
                    } else {
                        0.
                    };
                    *previous = Rest {
                        quiet,
                        pose,
                        revision: world.revision,
                        gravity: sim.gravity,
                        collide: solid[i],
                        count: part.voxels.len(),
                    };
                    if quiet >= 0.6 {
                        part.velocity = Vec3::ZERO;
                        part.momentum = Vec3::ZERO;
                        continue;
                    }
                    if stable
                        && play.running
                        && eye.is_some_and(|p| {
                            p.distance(pose.translation) > 120. * aether_voxels::BLOCKS_PER_METRE
                        })
                        && part.velocity == Vec3::ZERO
                        && part.momentum == Vec3::ZERO
                    {
                        continue;
                    }
                }
                // Preview the same unpiloted controller in the Dynamic menu.
                if !play.running
                    && dt > 0.
                    && part.dynamic
                    && !part.voxels.is_empty()
                    && part
                        .voxels
                        .iter()
                        .any(|(_, b)| b.kind == BlockKind::Crystal)
                {
                    let cells = part.voxels.iter().copied().collect();
                    let bus = aether_sandbox::flight::Bus::inspect(&cells);
                    if !bus.devices.is_empty() {
                        let state = part.flight.get_or_insert_default();
                        let parent = *tr * frame;
                        let mut pose = parent * part.pose;
                        state.velocity =
                            tr.rotation * part.velocity / aether_voxels::BLOCKS_PER_METRE;
                        let inv = tr.compute_affine().inverse();
                        state.hover(
                            (id == sel.island).then_some(&*water),
                            tr.rotation,
                            time.elapsed_secs(),
                            &cells,
                            &world.blocks,
                            inv,
                            &mut pose,
                            &bus,
                            sim.gravity,
                            dt,
                            |candidate| {
                                let local = inv * candidate.compute_affine();
                                solid[i]
                                    && cells.keys().any(|p| {
                                        let q =
                                            local.transform_point3(p.as_vec3()).round().as_ivec3();
                                        grid.occupied(q) && !water::liquid(&world.blocks[&q])
                                    })
                            },
                        );
                        part.pose.translation =
                            parent.rotation.inverse() * (pose.translation - parent.translation);
                        part.pose.rotation =
                            (parent.rotation.inverse() * pose.rotation).normalize();
                        part.velocity = tr.rotation.inverse()
                            * state.velocity
                            * aether_voxels::BLOCKS_PER_METRE;
                        continue;
                    }
                }
                if dt > 0.
                    && part.dynamic
                    && let Some(island) = island
                {
                    let pose = frame * part.pose;
                    let local = island.compute_affine().inverse()
                        * tr.compute_affine()
                        * pose.compute_affine();
                    let sample = |q| {
                        island.rotation
                            * water.current(
                                local.transform_point3(q).round().as_ivec3(),
                                time.elapsed_secs(),
                            )
                            * aether_voxels::BLOCKS_PER_METRE
                    };
                    if part.sheet.is_some() {
                        for node in &mut part.graph.nodes {
                            if !node.is_fixed() {
                                let flow = sample(node.position);
                                if flow != Vec3::ZERO {
                                    let v = pose.rotation.inverse() * tr.rotation.inverse() * flow;
                                    node.previous_position +=
                                        (node.position - v * dt - node.previous_position)
                                            * (4. * dt);
                                }
                            }
                        }
                    } else if !part.voxels.is_empty() {
                        let mut force = Vec3::ZERO;
                        for (p, _) in &part.voxels {
                            let flow = sample(p.as_vec3());
                            if flow != Vec3::ZERO {
                                force += tr.rotation.inverse() * flow - part.velocity;
                            }
                        }
                        part.velocity += force * (5. * dt / part.voxels.len() as f32);
                    }
                }
                part.simulate(
                    frame,
                    tr.rotation.inverse()
                        * Vec3::NEG_Y
                        * sim.gravity
                        * aether_voxels::BLOCKS_PER_METRE,
                    tr.rotation.inverse() * wind * aether_voxels::BLOCKS_PER_METRE,
                    solid[i].then_some(&grid),
                    dt,
                );
            }
        }
    }
    let _scope = aether_sandbox::profile::scope("mesh.rig");
    for (id, body, _) in &bodies {
        let t = &body.editor.tree;
        let mut cloth = SurfaceBatch::default();
        let mut rope = SurfaceBatch::default();
        if visible(id) {
            for (i, node) in t.nodes.iter().enumerate() {
                let Some(part) = node.part.as_ref() else {
                    continue;
                };
                if debug.samples {
                    continue;
                }
                if part.pins.iter().flatten().any(|pin| !visible(pin.body)) {
                    continue;
                }
                let Some(sheet) = &part.sheet else { continue };
                let batch = if sheet.height == 1 {
                    &mut rope
                } else {
                    &mut cloth
                };
                part.boxes(t.local_pose(i), |tr, size, color| {
                    draw_box(batch, tr, size, color)
                });
            }
        }
        for (kind, batch, texture) in [
            (BlockKind::Canvas, cloth, maps.water.cloth.clone()),
            (
                BlockKind::Rope,
                rope,
                maps.get(aether_voxels::detail::Detail::Rope),
            ),
        ] {
            let empty = batch.positions.is_empty();
            if let Some((_, mesh, mut vis, _)) = existing
                .iter_mut()
                .find(|(parent, _, _, tag)| parent.parent() == id && tag.0 == kind)
            {
                *vis = if empty {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
                if !empty {
                    *meshes.get_mut(&mesh.0).unwrap() = batch.into_mesh();
                }
            } else if !empty {
                commands.spawn((
                    RigMesh(kind),
                    ChildOf(id),
                    bevy::camera::visibility::NoFrustumCulling,
                    Mesh3d(meshes.add(batch.into_mesh())),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color_texture: Some(texture),
                        ..default()
                    })),
                ));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_topologies_keep_endpoints() {
        for h in [1, 6] {
            let a = Vec3::new(-4., 2., 1.);
            let b = Vec3::new(4., 3., 5.);
            let mut p = Part::span(a, b, Pattern::new(10, h));
            for _ in 0..12 {
                p.dynamic = true;
                p.simulate(Transform::IDENTITY, -Vec3::Y, Vec3::Z, None, 0.016);
            }
            assert!(p.graph.is_finite());
            for (j, v) in [(10 * (h - 1), a), (10 * h - 1, b)] {
                assert!(
                    p.pose
                        .transform_point(p.graph.nodes[j].position)
                        .distance(v)
                        < 0.001
                );
            }
        }
    }
}
#[cfg(test)]
#[test]
fn nested_entity_transform_and_picking() {
    let mut tree = Tree::new("Ship", "Deck");
    tree.attach(
        "Rigging",
        Part {
            pose: Transform::from_xyz(2., 0., 0.),
            ..default()
        },
        true,
    );
    let group = tree.focus;
    tree.attach(
        "Line",
        Part::span(Vec3::ZERO, Vec3::X * 4., Pattern::new(9, 1)),
        false,
    );
    let line = tree.focus;
    tree.nodes[group].part.as_mut().unwrap().pose.translation.y += 1.;
    assert_eq!(tree.local_pose(line).translation, Vec3::new(2., 1., 0.));
    assert_eq!(
        tree.pick_part(Vec3::new(2.1, 1., 4.), Vec3::NEG_Z, 10.)
            .unwrap()
            .1,
        line
    );
    assert!(
        tree.pick_part(Vec3::new(2.1, 1., 4.), Vec3::NEG_Z, 1.)
            .is_none()
    );
}
#[cfg(test)]
mod dynamics_tests {
    use super::*;
    #[test]
    fn static_stopped_and_colliding() {
        let mut p = Part::default();
        p.pose.translation = Vec3::Y * 2.;
        p.voxels.push((IVec3::ZERO, BlockKind::Stone.into()));
        let w = VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into());
        let owners = HashMap::new();
        let grid = Grid {
            world: &w,
            owners: &owners,
            solid: &[true, true],
        };
        let step = |p: &mut Part, dt, collide: bool| {
            p.simulate(
                Transform::IDENTITY,
                -Vec3::Y * 10.,
                Vec3::ZERO,
                collide.then_some(&grid),
                dt,
            )
        };
        for _ in 0..60 {
            step(&mut p, 1. / 60., true);
        }
        assert_eq!(p.pose.translation.y, 2.);
        p.dynamic = true;
        step(&mut p, 0., true);
        assert_eq!(p.pose.translation.y, 2.);
        for _ in 0..60 {
            step(&mut p, 1. / 60., true);
        }
        assert!((0.99..1.02).contains(&p.pose.translation.y));
        for _ in 0..60 {
            step(&mut p, 1. / 60., false);
        }
        assert!(p.pose.translation.y < 0.);
    }
    #[test]
    fn wind_moves_mainsail_and_keeps_hems_attached() {
        let (_, mut tree) = cloudrunner::build();
        let sail = tree
            .nodes
            .iter_mut()
            .find(|n| n.name == "Compass mainsail")
            .unwrap()
            .part
            .as_mut()
            .unwrap();
        let center = sail.graph.nodes[402].position;
        let top = sail.graph.nodes[804].position;
        for _ in 0..12 {
            sail.simulate(
                Transform::IDENTITY,
                Vec3::ZERO,
                -Vec3::X * 8. * aether_voxels::BLOCKS_PER_METRE,
                None,
                1. / 60.,
            );
        }
        assert!(sail.graph.is_finite());
        assert!(sail.graph.nodes[402].position.z > center.z);
        assert_eq!(sail.graph.nodes[804].position, top);
    }
}

#[test]
fn flexible_settings_survive_library_round_trip() {
    let mut sheet = Pattern::new(4, 1);
    sheet.dynamics.thickness = 0.34;
    sheet.dynamics.gap = 0.2;
    sheet.dynamics.damping = 0.12;
    let mut saved = serde_json::to_value(sheet).unwrap();
    let restored: Pattern = serde_json::from_value(saved.clone()).unwrap();
    assert!(restored.valid());
    assert_eq!(restored.dynamics.damping, 0.12);
    let part = Part::span(Vec3::ZERO, Vec3::X * 3., restored);
    part.boxes(Transform::IDENTITY, |_, size, _| {
        assert!(size.abs_diff_eq(Vec3::new(0.8, 0.34, 0.34), 1e-6))
    });
    saved.as_object_mut().unwrap().remove("dynamics");
    assert!(serde_json::from_value::<Pattern>(saved).unwrap().valid());
}

#[test]
fn custom_object_under_gravity_stays_on_the_line_in_a_rotated_parent() {
    let mut t = Tree::new("Ship", "Deck");
    t.attach(
        "Group",
        Part {
            pose: Transform::from_xyz(3., 4., 5.).with_rotation(Quat::from_rotation_y(0.8)),
            ..default()
        },
        true,
    );
    t.attach(
        "Line",
        Part::span(Vec3::Y * 8., Vec3::ZERO, Pattern::new(12, 1)),
        false,
    );
    let line = t.focus;
    t.attach(
        "Cargo",
        Part {
            dynamic: true,
            pose: Transform::from_xyz(0., -0.5, 0.),
            voxels: vec![
                (IVec3::ZERO, BlockKind::Stone.into()),
                (IVec3::NEG_Y, BlockKind::WoodenPlank.into()),
            ],
            ..default()
        },
        false,
    );
    let load = t.focus;
    let frame = t.local_pose(t.nodes[load].parent.unwrap());
    let (_, pin) = t
        .pick_pin(Entity::PLACEHOLDER, Vec3::Y * 2., Vec3::NEG_Y, 10.)
        .unwrap();
    assert_eq!(pin.target, Some(load));
    t.bind(line, 1, Some(pin));
    assert!(t.pin_position(pin).unwrap().length() < 1e-4);
    for _ in 0..120 {
        t.nodes[load].part.as_mut().unwrap().simulate(
            frame,
            Vec3::NEG_Y * 9.81,
            Vec3::ZERO,
            None,
            1. / 60.,
        );
        t.constrain_loads();
    }
    let end = t.nodes[line]
        .part
        .as_ref()
        .unwrap()
        .graph
        .nodes
        .last()
        .unwrap()
        .position;
    assert!(
        t.local_pose(line)
            .transform_point(end)
            .distance(t.pin_position(pin).unwrap())
            < 1e-4
    );
    assert!((t.pin_position(pin).unwrap().y + 0.64).abs() < 1e-4);
    t.bind(line, 1, None);
    assert!(
        !t.nodes[line]
            .part
            .as_ref()
            .unwrap()
            .graph
            .nodes
            .last()
            .unwrap()
            .is_fixed()
    );
}

#[test]
fn shared_load_and_two_movable_ends_keep_local_pins() {
    let mut t = Tree::new("Ship", "Deck");
    let mut cargo = |x| {
        t.attach(
            "Cargo",
            Part {
                pose: Transform::from_xyz(x, 0., 0.),
                dynamic: true,
                voxels: vec![(IVec3::ZERO, BlockKind::Iron.into())],
                ..default()
            },
            false,
        );
        t.focus
    };
    let a = cargo(-4.);
    let b = cargo(4.);
    t.attach(
        "Tow",
        Part::span(Vec3::ZERO, Vec3::X * 4., Pattern::new(6, 1)),
        false,
    );
    let line = t.focus;
    let left = Pin {
        body: Entity::PLACEHOLDER,
        target: Some(a),
        point: Vec3::X * 0.5,
    };
    let right = Pin {
        body: Entity::PLACEHOLDER,
        target: Some(b),
        point: Vec3::NEG_X * 0.5,
    };
    t.bind(line, 0, Some(left));
    t.bind(line, 1, Some(right));
    t.constrain_loads();
    let x = t.pin_position(left).unwrap().x;
    assert!((x + 2.16).abs() < 1e-4);
    assert!((x + t.pin_position(right).unwrap().x).abs() < 1e-4);
    t.attach(
        "Stay",
        Part::span(Vec3::Y * 3., Vec3::ZERO, Pattern::new(5, 1)),
        false,
    );
    let stay = t.focus;
    t.bind(stay, 1, Some(right));
    t.nodes[b]
        .part
        .as_mut()
        .unwrap()
        .voxels
        .push((IVec3::Y, BlockKind::Stone.into()));
    t.constrain_loads();
    assert!(t.pin_position(right).unwrap().distance(Vec3::Y * 3.) <= 3.241);
    for id in [stay, line] {
        let tip = t.nodes[id]
            .part
            .as_ref()
            .unwrap()
            .graph
            .nodes
            .last()
            .unwrap()
            .position;
        assert!(
            t.local_pose(id)
                .transform_point(tip)
                .distance(t.pin_position(right).unwrap())
                < 1e-4
        );
    }
    t.bind(stay, 1, None);
    assert_eq!(
        t.nodes[line].part.as_ref().unwrap().pins[1].unwrap().target,
        Some(b)
    );
}

#[test]
fn mooring_follows_rotated_grids_and_limits_only_a_connected_ship() {
    let mut world = World::new();
    let ship = world.spawn_empty().id();
    let island = world.spawn_empty().id();
    let mut hull = Tree::new("Ship", "Deck");
    let hull_blocks = VoxelWorld::single(IVec3::ZERO, BlockKind::WoodenPlank.into());
    hull.hull_mass = rigid::Mass::from_cells(hull_blocks.blocks.iter());
    let mut shore = Tree::new("Island", "Pier");
    let dock = Transform::from_xyz(24., 1., -3.).with_rotation(Quat::from_rotation_y(0.7));
    let berth = Transform::from_xyz(18., 2., -7.).with_rotation(Quat::from_rotation_y(-0.2));
    let a = Pin {
        body: island,
        target: None,
        point: Vec3::X,
    };
    let b = Pin {
        body: ship,
        target: None,
        point: Vec3::Z,
    };
    let local = berth.rotation.inverse() * (dock.transform_point(a.point) - berth.translation);
    hull.attach(
        "Mooring",
        Part::span(local, b.point, Pattern::new(12, 1)),
        false,
    );
    let line = hull.focus;
    hull.bind(line, 0, Some(a));
    hull.bind(line, 1, Some(b));
    let mut rigs = HashMap::from([(ship, (&mut hull, berth)), (island, (&mut shore, dock))]);
    rigs.get_mut(&ship).unwrap().1.translation.x -= 20.;
    let reach = local.distance(b.point) * 1.08;
    for paused in [true, false] {
        constrain_loads(&mut rigs, paused, ship);
        let (tree, tr) = &rigs[&ship];
        let pose = *tr * tree.local_pose(line);
        let graph = &tree.nodes[line].part.as_ref().unwrap().graph;
        for (i, pin) in [(0, a), (11, b)] {
            assert!(
                pose.transform_point(graph.nodes[i].position)
                    .distance(world_point(&rigs, pin).unwrap())
                    < 1e-4
            );
        }
        let distance = world_point(&rigs, a)
            .unwrap()
            .distance(world_point(&rigs, b).unwrap());
        if paused {
            assert!(distance > reach);
        } else {
            assert!(tr.rotation.angle_between(berth.rotation) > 0.01);
            assert!((distance - reach).abs() < 1e-4);
        }
    }
    rigs.get_mut(&ship).unwrap().0.bind(line, 0, None);
    rigs.get_mut(&ship).unwrap().1.translation.x -= 7.;
    let released = rigs[&ship].1;
    constrain_loads(&mut rigs, false, ship);
    assert_eq!(released, rigs[&ship].1);
}

#[test]
fn cross_body_loads_with_identical_node_indices_share_tension_in_world_space() {
    let mut world = World::new();
    let ship = world.spawn_empty().id();
    let island = world.spawn_empty().id();
    let cargo = || {
        let mut t = Tree::new("Body", "Grid");
        t.attach(
            "Cargo",
            Part {
                dynamic: true,
                voxels: vec![(IVec3::ZERO, BlockKind::Stone.into())],
                ..default()
            },
            false,
        );
        t
    };
    let mut hull = cargo();
    let mut shore = cargo();
    let a = Pin {
        body: ship,
        target: Some(hull.focus),
        point: Vec3::ZERO,
    };
    let b = Pin {
        body: island,
        target: Some(shore.focus),
        point: Vec3::ZERO,
    };
    assert_eq!(a.target, b.target);
    shore.attach(
        "Tow",
        Part::span(Vec3::ZERO, Vec3::X * 4., Pattern::new(5, 1)),
        false,
    );
    shore.bind(shore.focus, 0, Some(a));
    shore.bind(shore.focus, 1, Some(b));
    let pose = Transform::from_xyz(8., 0., 0.).with_rotation(Quat::from_rotation_y(1.3));
    let mut rigs = HashMap::from([
        (ship, (&mut hull, Transform::IDENTITY)),
        (island, (&mut shore, pose)),
    ]);
    constrain_loads(&mut rigs, false, ship);
    assert!(world_point(&rigs, a).unwrap().distance(Vec3::X * 1.84) < 1e-4);
    assert!(world_point(&rigs, b).unwrap().distance(Vec3::X * 6.16) < 1e-4);
}
