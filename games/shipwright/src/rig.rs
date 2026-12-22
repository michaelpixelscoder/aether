//! Independent, parent-relative entities. Flexible geometry stays in its own local frame.
use super::*;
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
#[derive(Resource)]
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
        self.world.blocks.contains_key(&p) && self.solid[self.owners.get(&p).copied().unwrap_or(1)]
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
            self.velocity += gravity * dt;
            let delta = self.velocity * dt;
            let steps = (delta.length() / 0.25).ceil().max(1.) as usize;
            let mut travel = Vec3::ZERO;
            for _ in 0..steps {
                let next = travel + delta / steps as f32;
                if grid.is_some_and(|grid| {
                    self.voxels.iter().any(|(v, _)| {
                        let q = pose.transform_point(v.as_vec3()) + next;
                        grid.resolve(q, 0.49) != q
                    })
                }) {
                    self.velocity = Vec3::ZERO;
                    break;
                }
                travel = next;
            }
            self.pose.translation += frame.rotation.inverse() * travel;
        }
    }
}

pub struct Part {
    pub pose: Transform,
    pub sheet: Option<Pattern>,
    pub graph: FlexibleGraph,
    pub voxels: Vec<(IVec3, Block)>,
    pub dynamic: bool,
    pub velocity: Vec3,
}
impl Default for Part {
    fn default() -> Self {
        Self {
            pose: Transform::IDENTITY,
            sheet: None,
            graph: default(),
            voxels: vec![],
            dynamic: false,
            velocity: Vec3::ZERO,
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
impl Tree {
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
            let blocks = part.voxels.iter().copied().collect();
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

pub fn render(
    debug: Res<DebugState>,
    mut commands: Commands,
    mut bodies: Query<(Entity, &mut Body, &Transform)>,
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
    let wind =
        Vec3::new(-1., 0., 0.35).normalize() * sim.wind * (1. + 0.22 * (sim.elapsed * 1.7).sin());
    for (id, mut body, tr) in &mut bodies {
        let Body { world, editor, .. } = &mut *body;
        let t = &mut editor.tree;
        let solid: Vec<_> = (0..t.nodes.len())
            .map(|i| t.path(i).all(|j| t.nodes[j].collide))
            .collect();
        let mut cloth = SurfaceBatch::default();
        let mut rope = SurfaceBatch::default();
        if id == sel.ship || scenes.island {
            for i in 0..t.nodes.len() {
                if t.nodes[i].part.is_none() {
                    continue;
                }
                let frame = t.local_pose(t.nodes[i].parent.unwrap());
                let grid = Grid {
                    world,
                    owners: &t.owners,
                    solid: &solid,
                };
                let part = t.nodes[i].part.as_mut().unwrap();
                part.simulate(
                    frame,
                    tr.rotation.inverse() * Vec3::NEG_Y * sim.gravity,
                    tr.rotation.inverse() * wind,
                    solid[i].then_some(&grid),
                    dt,
                );
                if debug.samples {
                    continue;
                }
                let Some(sheet) = &part.sheet else { continue };
                let batch = if sheet.height == 1 {
                    &mut rope
                } else {
                    &mut cloth
                };
                part.boxes(frame * part.pose, |tr, size, color| {
                    draw_box(batch, tr, size, color)
                });
            }
        }
        for (kind, batch, texture) in [
            (BlockKind::Canvas, cloth, maps.cloth.clone()),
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
                -Vec3::X * 8.,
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
