//! Harbor generation and rendering. The editable body lives in local coordinates.
//! The dense grid is a scratch buffer for generation and baked lighting.
use super::{BlockKind, Body, Selection, VoxelWorld};
use super::{DebugState, OrbitCamera, SurfaceBatch, terrain::Tile};
use Cell::*;
use aether_voxels::detail::Detail;
use bevy::prelude::*;

const YAW: f32 = -0.74;
const PIER_END: i32 = 88;
const BERTH: f32 = PIER_END as f32 + 21.;
const SPRING: i32 = -39;
const FALL: i32 = 56;
const BANK: i32 = 4;
pub(super) fn transform() -> Transform {
    Transform::from_translation(world(Vec3::ZERO)).with_rotation(Quat::from_rotation_y(YAW))
}
fn world(p: Vec3) -> Vec3 {
    Quat::from_rotation_y(YAW) * (p - Vec3::X * BERTH)
}

#[derive(Component)]
pub(super) struct WorkshopOnly;
#[derive(Component)]
pub(super) struct Scenery;

#[derive(Resource)]
pub(super) struct Scenes {
    pub island: bool,
    other_camera: OrbitCamera,
    other_debug: DebugState,
}
impl Default for Scenes {
    fn default() -> Self {
        Self {
            island: false,
            other_camera: OrbitCamera {
                yaw: YAW + 0.05,
                pitch: -0.394,
                center: world(Vec3::new(34., 3., 0.)),
                radius: 268.,
                target_radius: 268.,
            },
            other_debug: default(),
        }
    }
}
impl Scenes {
    fn switch(&mut self, camera: &mut OrbitCamera, debug: &mut DebugState) {
        self.island = !self.island;
        std::mem::swap(camera, &mut self.other_camera);
        std::mem::swap(debug, &mut self.other_debug);
    }
}
pub(super) fn switch_scene(
    mut studio: ResMut<super::studio::Studio>,
    mut scenes: ResMut<Scenes>,

    mut views: ResMut<super::objects::EditViews>,
    mut camera: Query<&mut OrbitCamera>,
    mut debug: ResMut<DebugState>,
    mut workshop: Query<&mut Visibility, (With<WorkshopOnly>, Without<Scenery>)>,
    mut scenery: Query<&mut Visibility, With<Scenery>>,
) {
    if !std::mem::take(&mut studio.switch) {
        return;
    }
    studio.cancel();
    let Ok(mut orbit) = camera.single_mut() else {
        return;
    };
    if scenes.island {
        views.leave(&mut orbit);
        *debug = default();
    }
    scenes.switch(&mut orbit, &mut debug);
    for mut v in &mut workshop {
        *v = if scenes.island {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    for mut v in &mut scenery {
        *v = if scenes.island {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum Cell {
    #[default]
    Air,
    Rock,
    Earth,
    Turf,
    Path,
    Water,
    Foam,
    Timber,
    Plank,
    Roof,
    Plaster,
    Light,
    Bush,
    Oak,
    Fir,
    Flower,
    Leaf,
}
const SIZE: IVec3 = IVec3::new(184, 132, 136);
const MIN: IVec3 = IVec3::new(-86, -62, -68);
// Keep the familiar workshop shortcuts for timber, stone, grass and dirt.
pub(super) const PALETTE: [BlockKind; 16] = [
    BlockKind::WoodenPlank,
    BlockKind::Stone,
    BlockKind::Grass,
    BlockKind::Path,
    BlockKind::Water,
    BlockKind::Dirt,
    BlockKind::Roof,
    BlockKind::Plaster,
    BlockKind::Trunk,
    BlockKind::Oak,
    BlockKind::Fir,
    BlockKind::Bush,
    BlockKind::Flower,
    BlockKind::Leaf,
    BlockKind::Foam,
    BlockKind::Lantern,
];
const CELLS: [Cell; 16] = [
    Plank, Rock, Turf, Path, Water, Earth, Roof, Plaster, Timber, Oak, Fir, Bush, Flower, Leaf,
    Foam, Light,
];

pub(super) fn inside(p: IVec3) -> bool {
    let q = p - MIN;
    q.cmpge(IVec3::ZERO).all() && q.cmplt(SIZE).all()
}
fn position(index: usize) -> IVec3 {
    let i = index as i32;
    MIN + IVec3::new(i % SIZE.x, i / (SIZE.x * SIZE.z), (i / SIZE.x) % SIZE.z)
}

pub(super) fn body() -> Body {
    let mut blocks = std::collections::HashMap::new();
    let Island { cells, tree, .. } = Island::build();
    for (i, k) in cells.into_iter().enumerate() {
        if k == Air {
            continue;
        }
        let kind = PALETTE[CELLS.iter().position(|&cell| cell == k).unwrap()];
        let axis = if k == Timber {
            super::GrainAxis::Y
        } else {
            super::GrainAxis::X
        };
        blocks.insert(position(i), super::Block { kind, axis });
    }
    Body {
        world: VoxelWorld {
            blocks,
            revision: 1,
        },
        editor: super::EditorState {
            tree,
            material: BlockKind::Grass,
            ..default()
        },

        palette: &PALETTE,
    }
}

struct Island {
    cells: Vec<Cell>,
    tree: super::hierarchy::Tree,
    // Zero disables ownership tagging when reconstructing the render grid.
    owner: usize,
    part: Option<(Cell, usize)>,
    river: usize,
    trail: usize,
}
impl Island {
    fn empty() -> Self {
        Self {
            cells: vec![Air; SIZE.element_product() as usize],
            tree: default(),
            owner: 0,
            part: None,
            river: 0,
            trail: 0,
        }
    }
    fn index(p: IVec3) -> usize {
        let q = p - MIN;
        debug_assert!(q.cmpge(IVec3::ZERO).all() && q.cmplt(SIZE).all(), "{p}");
        (q.x + SIZE.x * (q.z + SIZE.z * q.y)) as usize
    }
    fn put(&mut self, x: i32, y: i32, z: i32, k: Cell) {
        let p = IVec3::new(x, y, z);
        self.cells[Self::index(p)] = k;
        if self.owner != 0 {
            let id = if self.owner == 1 {
                match k {
                    Water | Foam => self.river,
                    Path => self.trail,
                    _ => 1,
                }
            } else if let Some((cell, id)) = self.part
                && cell == k
            {
                id
            } else {
                self.owner
            };
            if id != 1 {
                self.tree.owners.insert(p, id);
            }
        }
    }
    fn get(&self, p: IVec3) -> Cell {
        if !inside(p) {
            return Air;
        }
        self.cells[Self::index(p)]
    }
    fn ground(&self, x: i32, z: i32) -> i32 {
        (0..=65)
            .rev()
            .find(|&y| matches!(self.get(IVec3::new(x, y, z)), Turf | Rock | Path))
            .unwrap_or(9)
    }
    fn build() -> Self {
        let mut map = Self::empty();
        map.tree = super::hierarchy::Tree::new("Harbor Island", "Ground");
        map.river = map.tree.add(0, "River", false);
        map.trail = map.tree.add(0, "Path", false);
        map.owner = 1;
        for z in -61i32..=61 {
            let river = stream(z);
            for x in -78i32..=78 {
                let (a, b) = (x as f32, z as f32);
                let r = ((a / 72.).powi(2) + (b / 56.).powi(2)).sqrt()
                    + 0.028 * (a * 0.16 + b * 0.15).sin()
                    + 0.024 * (b * 0.22 - a * 0.19).cos();
                let dist = (x - river).abs();
                let channel = (SPRING..=FALL).contains(&z) && dist <= BANK;
                if r > 1. && !(channel && z >= FALL - 6) {
                    continue;
                }
                let rough = noise(x, z);
                // Adjacent columns share a stone ledge, with smaller chips at its foot.
                let qx = x.div_euclid(4);
                let qz = z.div_euclid(4);
                let shelf = noise(qx, qz);
                let core = Vec2::new((qx * 4 + 2) as f32 / 72., (qz * 4 + 2) as f32 / 56.).length();
                // Taper under the soil in shelves, leaving a few hanging rock spurs.
                let mut depth = (1. - core).max(0.) * 40.;
                for (cx, cz, h) in [(-31, 34, 32), (30, 28, 25), (-51, 4, 22), (11, -23, 27)] {
                    let span = Vec2::new((qx * 4 + 2 - cx) as f32, (qz * 4 + 2 - cz) as f32);
                    depth = depth.max(h as f32 - span.length() * 1.23);
                }
                let bottom = 2 - (depth + shelf * 5. + rough * 1.6) as i32;
                let level = water_level(z);
                let path = on_path(a, b);
                let mut top = level;
                if !path && dist > BANK + 1 {
                    for (cx, cz, h) in [
                        (-16, -37, 25),
                        (19, -39, 19),
                        (-45, -28, 13),
                        (43, -24, 10),
                        (-58, 2, 7),
                        (34, 33, 3),
                    ] {
                        // Truncated peaks expose broad grassy terraces above the rock faces.
                        let d =
                            Vec2::new((qx * 4 + 2 - cx) as f32, (qz * 4 + 2 - cz) as f32).length();
                        let rise = (h as f32 + 6. - d * 1.42 + shelf * 3. + rough * 0.86)
                            .clamp(0., h as f32);
                        top = top.max(level + rise as i32);
                    }
                }
                for y in (bottom..=top).rev() {
                    // Chipped, offset courses along the vertical rim.
                    if y < level - 4 {
                        let course = y.div_euclid(3);
                        let chip = noise((x + course).div_euclid(3), z.div_euclid(3) + course * 19);
                        if r + 0.006 * (level - 4 - y) as f32 + 0.034 * chip > 1. {
                            break;
                        }
                    }
                    let k = if channel && y == top {
                        if (z < 0 && z % 6 == 0 && rough > 0.42) || (dist == BANK && rough > 0.79) {
                            Foam
                        } else {
                            Water
                        }
                    } else if y == top && path {
                        Path
                    } else if y == top
                        && ((dist == BANK + 1 && rough > 0.34) || (top > level + 3 && rough > 0.79))
                    {
                        Rock
                    } else if y == top {
                        Turf
                    } else if y >= top - 3 && top <= level + 1 {
                        Earth
                    } else {
                        Rock
                    };
                    map.put(x, y, z, k);
                }
                if top == level && !path && dist > BANK + 2 && rough > 0.938 && r < 0.92 {
                    map.put(
                        x,
                        top + 1,
                        z,
                        if noise(z, x) > 0.68 { Flower } else { Leaf },
                    );
                }
            }
        }
        // A stepped spring ending at the island's edge.
        for z in SPRING..=FALL {
            for x in stream(z) - BANK..=stream(z) + BANK {
                let y = water_level(z);
                map.put(x, y - 1, z, Water);
            }
        }
        for (i, (x, z)) in [(-38, 24), (-26, -13), (28, 5)].into_iter().enumerate() {
            let g = map.tree.add(0, &format!("House {:02}", 1 + i), true);
            map.owner = map.tree.add(g, "Structure", false);
            map.part = Some((Roof, map.tree.add(g, "Roof", false)));
            map.cabin(x, z);
            map.part = None;
        }
        let trees = map.tree.add(0, "Trees", true);
        for (x, z) in [
            (-58, 18),
            (-49, -6),
            (-39, -17),
            (50, -10),
            (55, -4),
            (18, -17),
        ] {
            map.owner = map.tree.add(
                trees,
                &format!("Oak {:02}", map.tree.nodes.len() - trees),
                false,
            );
            map.tree(x, z, false);
        }
        for (x, z) in [
            (-55, -20),
            (-39, -32),
            (-29, -35),
            (-49, -14),
            (-12, -19),
            (23, -22),
            (32, -30),
            (44, -21),
            (55, -23),
            (-57, 0),
            (13, -5),
            (-40, -4),
            (-15, -8),
            (46, -33),
        ] {
            map.owner = map.tree.add(
                trees,
                &format!("Fir {:02}", map.tree.nodes.len() - trees),
                false,
            );
            map.tree(x, z, true);
        }
        let shrubs = map.tree.add(0, "Bushes", true); // Cluster shrubs on the banks, along the trails and around the cottage foundations.
        for (x, z) in [
            (-48, 31),
            (-43, 33),
            (-30, 20),
            (-52, 19),
            (-60, 5),
            (-22, 41),
            (-17, 42),
            (-18, 20),
            (-7, 13),
            (-35, -5),
            (-14, -16),
            (14, 39),
            (19, 36),
            (29, 32),
            (39, 25),
            (18, 9),
            (38, 6),
            (44, 9),
            (51, 14),
            (33, -6),
            (10, -22),
            (-12, -27),
        ] {
            map.owner = map.tree.add(
                shrubs,
                &format!("Bush {:02}", map.tree.nodes.len() - shrubs),
                false,
            );
            map.shrub(x, z);
        }
        let rocks = map.tree.add(0, "Rocks", true); // Broken boulders among the wildflowers and along both banks.
        for (x, z) in [
            (-52, 29),
            (-31, 42),
            (-14, 47),
            (18, 43),
            (42, 31),
            (53, 18),
            (-5, 9),
            (14, 13),
            (-9, 33),
            (10, 48),
            (-32, -2),
        ] {
            map.owner = map.tree.add(
                rocks,
                &format!("Boulder {:02}", map.tree.nodes.len() - rocks),
                false,
            );
            for (dx, dz, r) in [(0, 0, 2), (3, 1, 1), (-2, -2, 1)] {
                for i in -r..=r {
                    for j in -r..=r {
                        let (a, b) = (x + dx + i, z + dz + j);
                        let y = map.ground(a, b);
                        if map.get(IVec3::new(a, y, b)) != Turf || (a - stream(b)).abs() <= BANK {
                            continue;
                        }
                        let height = r + 1 - (i * i + j * j) / r + (noise(a, b) * 1.5) as i32;
                        for k in 1..=height {
                            map.put(a, y + k, b, Rock);
                        }
                    }
                }
            }
        }
        map.pier();
        map
    }

    fn shrub(&mut self, x: i32, z: i32) {
        for (dx, dz, r) in [(-2, 0, 2), (1, 0, 3), (3, 1, 2)] {
            for i in -r..=r {
                for j in -r..=r {
                    let (a, b) = (x + dx + i, z + dz + j);
                    let y = self.ground(a, b);
                    if self.get(IVec3::new(a, y, b)) != Turf || (a - stream(b)).abs() <= BANK + 1 {
                        continue;
                    }
                    for k in 0..=r {
                        if i * i + j * j + k * k <= r * r
                            && matches!(self.get(IVec3::new(a, y + 1 + k, b)), Air | Leaf | Flower)
                        {
                            self.put(a, y + 1 + k, b, Bush);
                        }
                    }
                }
            }
        }
    }

    fn tree(&mut self, x: i32, z: i32, fir: bool) {
        let base = self.ground(x, z);
        let h = if fir { 16 } else { 12 } + (noise(x, z) * 4.) as i32;
        for y in 1..=if fir { h - 2 } else { h } {
            for i in 0..=1 {
                for j in 0..=1 {
                    self.put(x + i, base + y, z + j, Timber);
                }
            }
        }
        if !fir {
            for (dx, dz) in [(-1, 0), (0, 1), (1, 0), (0, -1)] {
                for step in 1..=3 {
                    for dy in 0..=4 - step {
                        self.put(x + dx * step, base + dy, z + dz * step, Timber);
                    }
                    self.put(x + dx * step, base + 4 + step, z + dz * step, Timber);
                }
            }
        }
        if fir {
            for y in 5..=h + 2 {
                let w = ((h + 3 - y) / 3 + 1 - (y % 4) / 2 - (y % 4 == 3) as i32).max(0);
                for i in -w..=w {
                    for j in -w..=w {
                        if i.abs() + j.abs() <= w + 1 && (i * j == 0 || noise(i + y, j) > 0.21) {
                            self.put(x + i, base + y, z + j, Fir);
                        }
                    }
                }
            }
        } else {
            for (dx, dy, dz, r) in [
                (0, 3, 0, 6),
                (-6, 2, 2, 4),
                (5, 3, -2, 4),
                (2, 2, 5, 4),
                (-4, 0, 1, 5),
                (4, -1, 2, 5),
                (0, 0, -4, 5),
                (-1, 0, 4, 4),
            ] {
                for n in 0..=3 {
                    self.put(x + dx * n / 3, base + h - 4 + n, z + dz * n / 3, Timber);
                }
                for i in -r..=r {
                    for j in -r..=r {
                        for k in -r..=r {
                            if i * i + j * j + k * k <= r * r + (noise(x + i, z + k) * 5.) as i32 {
                                self.put(x + dx + i, base + h + dy + j, z + dz + k, Oak);
                            }
                        }
                    }
                }
            }
        }
    }

    fn cabin(&mut self, x: i32, z: i32) {
        let base = self.ground(x, z);
        for i in -7i32..=7 {
            for j in -5i32..=5 {
                for y in base - 2..=base {
                    self.put(x + i, y, z + j, Rock);
                }
                for y in 1..=7 {
                    let front = j.abs() == 5;
                    let post = if front {
                        i.abs() == 7 || i.abs() == 2
                    } else {
                        j.abs() == 5 || j == 0
                    };
                    let k = if y == 1 || y == 7 || post {
                        Timber
                    } else if j == 5 && i.abs() <= 1 {
                        Plank
                    } else if (3..=5).contains(&y)
                        && (if front {
                            (4..=5).contains(&i.abs())
                        } else {
                            (2..=3).contains(&j.abs())
                        })
                    {
                        Light
                    } else {
                        Plaster
                    };
                    self.put(x + i, base + y, z + j, k);
                }
            }
        }
        for i in -9i32..=9 {
            let peak = 14 - i.abs() * 2 / 3;
            for j in -7i32..=7 {
                for y in 8..peak {
                    if j.abs() <= 5 {
                        self.put(
                            x + i,
                            base + y,
                            z + j,
                            if i == 0 { Timber } else { Plaster },
                        );
                    }
                }
                self.put(x + i, base + peak - 1, z + j, Timber);
                self.put(x + i, base + peak, z + j, Roof);
            }
        }
        for y in 8..=15 {
            for i in 4..=5 {
                for j in -3..=-2 {
                    self.put(x + i, base + y, z + j, Rock);
                }
            }
        }
        for i in -3..=3 {
            for j in 6..=8 {
                self.put(x + i, base + 1, z + j, Plank);
                self.put(x + i, base + 6, z + j, Roof);
            }
        }
        for i in [-3, 3] {
            for y in 2..6 {
                self.put(x + i, base + y, z + 8, Timber);
            }
        }
        self.put(x + 2, base + 4, z + 6, Light);
    }

    fn pier(&mut self) {
        for (a, b, z, w) in [(-8i32, 15, 29, 2), (60, PIER_END, 0, 6)] {
            let g = self
                .tree
                .add(0, if a < 0 { "Bridge" } else { "Deck" }, true);
            self.owner = self.tree.add(g, "Supports", false);
            self.part = Some((Plank, self.tree.add(g, "Boards", false)));
            for x in a..=b {
                let deck = if a < 0 && x > -6 && x < 14 { 11 } else { 10 };
                for j in -w..=w {
                    self.put(x, deck, z + j, Plank);
                }
                for s in [-1, 1] {
                    let edge = z + s * w;
                    if (b - x) % 5 == 0 {
                        for y in (if a > 0 {
                            -1
                        } else if (x - stream(edge)).abs() <= BANK {
                            deck
                        } else {
                            8
                        })..=deck + 2
                        {
                            self.put(x, y, edge, Timber);
                        }
                        self.put(x, deck + 3, edge, Light);
                        if a > 0 && x > a + 4 {
                            for n in 1..5 {
                                self.put(x - n, deck - n - 1, edge, Timber);
                                self.put(x - n, deck + n - 6, edge, Timber);
                            }
                        }
                    }
                    if a > 0 {
                        self.put(x, deck - 1, edge, Timber);
                    }
                }
            }
        }
    }
}

fn noise(x: i32, z: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9e3779b1) ^ (z as u32).wrapping_mul(0x85ebca77);
    let h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    ((h ^ (h >> 15)) & 65535) as f32 / 65535.
}
fn water_level(z: i32) -> i32 {
    9 + (-z).max(0) / 6
}
fn stream(z: i32) -> i32 {
    (3. + 5. * (z as f32 * 0.12).sin()) as i32
}
fn on_path(x: f32, z: f32) -> bool {
    let p = Vec2::new(x, z);
    for points in [
        &[
            (-38, 32),
            (-31, 36),
            (-20, 29),
            (15, 29),
            (28, 20),
            (46, 14),
            (62, 0),
        ][..],
        &[(-26, -5), (-31, 5), (-22, 15), (-20, 29)],
        &[(28, 20), (28, 12)],
    ] {
        for seg in points.windows(2) {
            let [a, b] = [seg[0], seg[1]].map(|(x, z)| Vec2::new(x as f32, z as f32));
            let d = b - a;
            if p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.)) < 2.65 {
                return true;
            }
        }
    }
    false
}

// Bake the fixed afternoon light into the static island. Two nearby rays
// give penumbra at canopy edges without a large dynamic shadow map.
impl Island {
    fn exposure(&self, p: IVec3, n: IVec3) -> f32 {
        if n.y < 0 {
            return 0.;
        }
        let mut light = 1.;
        for sign in [-1, 1] {
            for y in 1..=28 {
                let q = p + n + IVec3::new((y * (8 + sign)) / 10, y, (y * (4 - sign)) / 10);
                if (q - MIN).cmpge(SIZE).any() {
                    break;
                }
                match self.get(q) {
                    Air | Flower | Leaf | Water | Foam => continue,
                    Oak | Bush | Fir => light -= 0.40,
                    _ => light -= 0.5,
                }
                break;
            }
        }
        light
    }
}

fn stone(p: IVec3) -> [f32; 3] {
    // Fractures follow large irregular courses. A smaller chip value keeps
    // individual blocks legible within each warm or cool stratum.
    let course = p.y.div_euclid(3);
    let block = noise(
        (p.x + course).div_euclid(4),
        p.z.div_euclid(3) + 37 * course,
    );
    let hue = noise(p.x.div_euclid(8), p.z.div_euclid(8) + course);
    let l = 0.21 + 0.23 * block;
    [l * (0.89 + 0.18 * hue), l * 0.96, l * (1.12 - 0.22 * hue)]
}

fn daylight(rgb: [f32; 3], n: IVec3, sun: f32, scale: f32) -> [f32; 4] {
    let facing = if n.y > 0 {
        1.
    } else if n.x > 0 {
        0.82
    } else if n.z > 0 {
        0.43
    } else {
        0.
    };
    let ambient = if n.y < 0 {
        0.17
    } else if n.y > 0 {
        0.29
    } else {
        0.23
    };
    let direct = facing * sun;
    [
        rgb[0] * scale * (ambient + 1.12 * direct),
        rgb[1] * scale * (ambient + 0.99 * direct),
        rgb[2] * scale * (1.36 * ambient + 0.73 * direct),
        1.,
    ]
}

// Small crossed leaf sprays soften block silhouettes. Dark roots sit inside
// the parent cell, with progressively warmer tips outside the canopy.
fn spray(
    batch: &mut SurfaceBatch,
    p: IVec3,
    n: IVec3,
    u: IVec3,
    v: IVec3,
    color: [f32; 4],
    grass: bool,
) {
    let seed = noise(p.x + 17 * n.y + p.y, p.z + n.x * 13);
    let outward = n.as_vec3();
    let a = u.as_vec3();
    let b = v.as_vec3();
    let origin = p.as_vec3() + outward * 0.38 + (a - b) * (seed - 0.5) * 0.45;
    for i in 0..3 {
        let t = noise(p.z + i * 13, p.x + i + p.y);
        let width = if grass { 0.13 } else { 0.32 + t * 0.22 };
        let blade = outward * (0.39 + t * 0.46) + (a * (i as f32 - 1.) + b * (t - 0.5)) * 0.52;
        let across = if i == 1 { b } else { a };
        let first = batch.colors.len();
        batch.quad(
            origin - across * width * 0.5,
            across * width,
            blade,
            [0., 0., 1., 1.],
            color,
        );
        for j in 0..4 {
            let gain = if j < 2 { 0.62 } else { 1.18 + 0.56 * t };
            for c in &mut batch.colors[first + j][..3] {
                *c *= gain;
            }
        }
    }
}

fn fringe(batch: &mut SurfaceBatch, p: IVec3, n: IVec3, u: IVec3, sun: f32) {
    let start = p.as_vec3() + (n - u + IVec3::Y).as_vec3() * 0.5 + n.as_vec3() * 0.015;
    for i in 0..4 {
        let t = noise(p.x * 4 + i, p.z * 4 - i);
        let c = daylight([0.29, 0.49, 0.045], n, sun, 1. + t * 0.6);
        let origin = start + u.as_vec3() * 0.25 * i as f32;
        let width = u.as_vec3() * 0.25;
        batch.quad(
            origin,
            width,
            Vec3::NEG_Y * (0.50 + 0.26 * (t * 4.).floor()),
            [0., 0., 1., 1.],
            c,
        );
        let last = batch.colors.len();
        for col in &mut batch.colors[last - 2..] {
            for ch in &mut col[..3] {
                *ch *= 0.58;
            }
        }
    }
}

#[derive(Default)]
struct Layers {
    atlas: SurfaceBatch,
    plaster: SurfaceBatch,
    flowers: SurfaceBatch,
    fringe: SurfaceBatch,
    foam: SurfaceBatch,
    water: SurfaceBatch,
    lights: SurfaceBatch,
    frames: SurfaceBatch,
    sprays: SurfaceBatch,
    leaves: SurfaceBatch,
}
impl Island {
    fn from_world(world: &VoxelWorld) -> Self {
        let mut map = Self::empty();
        for (&p, b) in &world.blocks {
            let k = CELLS[PALETTE.iter().position(|&kind| kind == b.kind).unwrap()];
            map.put(p.x, p.y, p.z, k);
        }
        map
    }
    fn mesh(&self, world: &VoxelWorld, debug: DebugState, water: &super::water::Water) -> Layers {
        let mut layers = Layers::default();
        let frames = &mut layers.frames;
        let caps = super::terrain::Caps::new(&world.blocks);
        for (index, &k) in self.cells.iter().enumerate() {
            if k == Air || (k == Plank && !debug.topology) {
                continue;
            }
            let p = position(index);
            // Cool the exposed underside as the cliff recedes below the rim.
            let shade = if k == Rock {
                ((p.y + 58) as f32 / 58.).clamp(0.40, 1.)
            } else {
                1.
            };
            let var = noise(p.x + p.y * 17, p.z);
            let tint = shade
                * if matches!(k, Oak | Bush | Fir | Leaf | Flower) {
                    0.54 + var * 0.80
                } else {
                    0.84 + var * 0.29
                };
            for n in IVec3::AXES.into_iter().flat_map(|d| [d, -d]) {
                if !matches!(self.get(p + n), Air | Flower | Leaf)
                    && !water.flows.contains_key(&(p + n))
                    && !(water.flows.contains_key(&p) && matches!(self.get(p + n), Water | Foam))
                {
                    continue;
                }
                let v = if n.y != 0 { IVec3::Z } else { IVec3::NEG_Y };
                let u = v.cross(n);
                let (tile, rgb) = match k {
                    // Divide by the atlas tile's mean linear RGB so the baked
                    // course colors retain their brightness and cool shadows.
                    Rock => {
                        let [r, g, b] = stone(p);
                        (Some(Tile::Rock), [r / 0.188, g / 0.164, b / 0.154])
                    }
                    Turf if n.y == 0 && self.get(p + IVec3::Y) == Air => {
                        (Some(Tile::Roots), [1.12, 1.08, 0.95])
                    }
                    Turf if n.y > 0 => (Some(Tile::Leaves), [0.92, 1.42, 0.54]),
                    Earth | Turf => (Some(Tile::Soil), [1.12, 1.08, 0.95]),
                    Path => (Some(Tile::Soil), [2.62, 3.2, 2.1]),
                    Timber => (Some(Tile::Bark), [0.86, 0.79, 0.68]),
                    Plank => (None, [1.; 3]), // topology overlay only
                    Roof => (Some(Tile::Brick), [1.52, 0.89, 0.55]),
                    Plaster => (None, [0.55, 0.39, 0.21]),
                    Light => (None, [1., 0.58, 0.11]),
                    Water => (None, [0.004, 0.19, 0.27]),
                    Foam => (None, [0.62, 0.94, 1.]),
                    Bush => (Some(Tile::Leaves), [0.085, 0.30, 0.039]),
                    Oak => (Some(Tile::Leaves), [0.285, 0.48, 0.022]),
                    Fir => (Some(Tile::Leaves), [0.034, 0.17, 0.063]),
                    Leaf => (Some(Tile::Leaves), [0.135, 0.32, 0.032]),
                    Flower => (
                        None,
                        if tint > 1. {
                            [0.96, 0.65, 0.07]
                        } else {
                            [0.68, 0.19, 0.63]
                        },
                    ),
                    Air => unreachable!(),
                };
                let sun = self.exposure(p, n);
                let shade = if matches!(k, Oak | Bush | Fir) {
                    // Darken the interior where foliage overlaps above a leaf cluster.
                    let cover = (1..=5)
                        .filter(|&dy| matches!(self.get(p + IVec3::Y * dy), Oak | Bush | Fir))
                        .count();
                    1.18 - 0.13 * cover as f32
                } else {
                    1.
                };
                let tint = tint * shade;
                if k == Turf && n.y == 0 {
                    fringe(&mut layers.fringe, p, n, u, sun);
                }
                if matches!(k, Oak | Fir | Bush) && n.y >= 0 {
                    spray(
                        &mut layers.sprays,
                        p,
                        n,
                        u,
                        v,
                        daylight(rgb, n, sun, tint),
                        false,
                    );
                }
                if k == Turf && n.y > 0 && var > 0.79 {
                    spray(
                        &mut layers.sprays,
                        p,
                        n,
                        u,
                        v,
                        daylight([0.16, 0.34, 0.03], n, sun, tint),
                        true,
                    );
                }
                // Sprays above use the original crown color. Only the solid
                // leaves need compensation for the green atlas albedo.
                let rgb = if matches!(k, Oak | Bush | Fir | Leaf) {
                    [rgb[0] / 0.112, rgb[1] / 0.162, rgb[2] / 0.007]
                } else {
                    rgb
                };
                let batch = match k {
                    Oak | Bush | Fir | Leaf => &mut layers.leaves,
                    Flower => &mut layers.flowers,
                    Water => &mut layers.water,
                    Foam => &mut layers.foam,
                    Light => &mut layers.lights,
                    Plaster => &mut layers.plaster,
                    _ => &mut layers.atlas,
                };
                let mut uv = tile.map_or([0., 0., 1., 1.], |t| t.uv(p, u, v));
                let mut turn = false;
                if k == Timber {
                    let axis = world.blocks[&p].axis.unit();
                    if n.dot(axis) != 0 {
                        uv = caps.uv(p, u, v);
                    } else if axis.dot(u) != 0 {
                        turn = true;
                        uv = tile.unwrap().uv(p, v, -u);
                    }
                }
                let size = if matches!(k, Flower | Leaf) { 0.55 } else { 1. };
                let center = p.as_vec3() - Vec3::Y * (1. - size) * 0.5;
                batch.quad(
                    center + (n - u - v).as_vec3() * 0.5 * size,
                    u.as_vec3() * size,
                    v.as_vec3() * size,
                    uv,
                    [1.; 4],
                );
                if let Some(flow) = water.flows.get(&p) {
                    let start = batch.positions.len() - 4;
                    let level = f32::from(flow.level) / 10.;
                    for vertex in &mut batch.positions[start..] {
                        if flow.falling {
                            let width = level.sqrt();
                            vertex[0] = p.x as f32 + (vertex[0] - p.x as f32) * width;
                            vertex[2] = p.z as f32 + (vertex[2] - p.z as f32) * width;
                        } else {
                            vertex[1] = p.y as f32 - 0.5 + (vertex[1] - (p.y as f32 - 0.5)) * level;
                        }
                    }
                }
                if turn {
                    let end = batch.uvs.len();
                    batch.uvs[end - 4..].rotate_right(1);
                }
                if k == Light && n.z == 1 {
                    for (a, b) in [(u, v), (v, -u)] {
                        for fraction in [-0.5, 0.42] {
                            frames.quad(
                                p.as_vec3() + n.as_vec3() * 0.51 + a.as_vec3() * fraction
                                    - b.as_vec3() * 0.5,
                                a.as_vec3() * 0.08,
                                b.as_vec3(),
                                [0., 0., 1., 1.],
                                [0.067, 0.027, 0.008, 1.],
                            );
                        }
                    }
                }
                let end = batch.colors.len();
                for (j, (a, b)) in [(-u, -v), (u, -v), (u, v), (-u, v)].into_iter().enumerate() {
                    let occlusion = [a, b, a + b]
                        .iter()
                        .filter(|&&d| self.get(p + n + d) != Air)
                        .count();
                    let f = tint
                        * if debug.no_ao {
                            1.
                        } else {
                            [1., 0.74, 0.51, 0.32][occlusion]
                        };
                    batch.colors[end - 4 + j] = if debug.topology {
                        let id = world.blocks[&p].kind as i32;
                        [noise(id, 2), noise(id, 3), noise(id, 4), 1.]
                    } else if matches!(k, Light | Foam | Water) {
                        [rgb[0] * f, rgb[1] * f, rgb[2] * f, 1.]
                    } else {
                        daylight(rgb, n, sun, f)
                    };
                }
            }
        }
        layers
    }
}

fn moorings(
    ship: &super::VoxelWorld,
    ship_pose: &Transform,
    island_pose: &Transform,
) -> Vec<super::rig::Part> {
    let mut ropes = Vec::new();
    for (z, rail) in [
        (-6, Vec3::new(-8., 11., -9.)),
        (6, Vec3::new(-16., 11., -5.)),
    ] {
        let Some(&target) = ship
            .blocks
            .keys()
            .min_by_key(|p| ((**p - rail.as_ivec3()).length_squared(), p.x, p.y, p.z))
        else {
            continue;
        };
        let rail = target.as_vec3();
        let a = Vec3::new(PIER_END as f32, 12., z as f32);
        let b = island_pose.rotation.inverse()
            * (ship_pose.transform_point(rail) - island_pose.translation);
        if a.distance(b) > 0.01 {
            ropes.push(super::rig::Part::line(a, b, 16, 1.5));
        }
    }
    ropes
}

#[derive(Component)]
pub(super) struct IslandMesh;

pub(super) fn load(
    mut commands: Commands,
    scenes: Res<Scenes>,
    selection: Res<Selection>,
    mut bodies: Query<(&mut Body, &Transform)>,
    previous: Query<Entity, With<IslandMesh>>,
    debug: Res<DebugState>,
    water: Res<super::water::Water>,
    mut revision: Local<Option<(u64, u64, bool, bool, bool)>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    maps: Res<super::fittings::Maps>,
    mut lines: Local<Option<(u64, Transform, Transform, Vec<usize>)>>,
) {
    if !scenes.island {
        return;
    }
    let Ok([(ship_body, ship_pose), (mut island_body, island_pose)]) =
        bodies.get_many_mut([selection.ship, selection.island])
    else {
        return;
    };
    let ship = &ship_body.world;
    if lines
        .as_ref()
        .is_none_or(|(rev, a, b, _)| *rev != ship.revision || a != ship_pose || b != island_pose)
    {
        let mut ids = lines.take().map(|(_, _, _, ids)| ids).unwrap_or_default();
        let tree = &mut island_body.editor.tree;
        for (i, part) in moorings(ship, ship_pose, island_pose)
            .into_iter()
            .enumerate()
        {
            if i >= ids.len() {
                ids.push(tree.add(
                    0,
                    if i == 0 {
                        "Bow mooring"
                    } else {
                        "Stern mooring"
                    },
                    false,
                ));
            }
            tree.nodes[ids[i]].part = Some(Box::new(part));
        }
        *lines = Some((ship.revision, *ship_pose, *island_pose, ids));
    }
    let island = &island_body.world;
    let current = (
        ship.revision,
        island.revision,
        debug.no_ao,
        debug.topology,
        debug.wireframe,
    );
    if *revision == Some(current) {
        return;
    }
    let old = revision.replace(current);
    if old
        .is_some_and(|(_, i, a, b, c)| (i, a, b, c) == (current.1, current.2, current.3, current.4))
    {
        return;
    }
    for id in &previous {
        commands.entity(id).despawn();
    }
    let layers = Island::from_world(island).mesh(island, *debug, &water);
    use aether_voxels::wind::Bend;
    let sprays = Bend::tips(&layers.sprays, 0.28);
    let leaves = Bend::canopy(&layers.leaves, 0.13);
    let boards = if debug.topology {
        default()
    } else {
        super::board_surfaces(&island.blocks, BlockKind::WoodenPlank, super::WOOD)
    };
    let tinted = |d| StandardMaterial {
        base_color_texture: Some(maps.get(d)),
        unlit: true,
        ..default()
    };
    let wood = |path: &str| StandardMaterial {
        base_color_texture: Some(super::load_clamped_texture(&assets, path.into(), true)),
        perceptual_roughness: 0.72,
        ..default()
    };
    let atlas = StandardMaterial {
        base_color_texture: Some(super::load_clamped_texture(
            &assets,
            "voxel_materials/terrain/textures/base_color.png".into(),
            true,
        )),
        unlit: true,
        ..default()
    };
    for (batch, breeze, mut material) in [
        (
            boards.grain,
            None,
            wood("voxel_materials/wooden_plank/textures/walnut/base_color.png"),
        ),
        (
            boards.cuts,
            None,
            wood("voxel_materials/wooden_plank/textures/end_grain.png"),
        ),
        (boards.borders, None, super::border_material()),
        (
            boards.pins,
            None,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Brass)),
                ..super::brass_material()
            },
        ),
        (layers.atlas, None, atlas.clone()),
        (layers.plaster, None, tinted(Detail::Plaster)),
        (layers.fringe, None, tinted(Detail::Foliage)),
        (layers.flowers, None, tinted(Detail::Flower)),
        (
            layers.foam,
            None,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Foam)),
                ..default()
            },
        ),
        (
            layers.frames,
            None,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Brass)),
                ..default()
            },
        ),
        (
            layers.sprays,
            Some(sprays),
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Foliage)),
                unlit: true,
                cull_mode: None,
                ..default()
            },
        ),
        (
            layers.water,
            None,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Water)),
                perceptual_roughness: 0.21,
                reflectance: 0.6,
                emissive: LinearRgba::new(0., 0.046, 0.085, 1.),
                ..default()
            },
        ),
        (
            layers.lights,
            None,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Lantern)),
                emissive_texture: Some(maps.get(Detail::Lantern)),
                emissive: LinearRgba::new(1.3, 0.39, 0.03, 1.),
                ..default()
            },
        ),
        (layers.leaves, Some(leaves), atlas),
    ] {
        if batch.positions.is_empty() {
            continue;
        }
        if debug.topology {
            material.base_color_texture = None;
            material.emissive_texture = None;
            material.unlit = true;
        }
        if debug.wireframe {
            commands.spawn((
                Scenery,
                IslandMesh,
                Mesh3d(meshes.add(super::wire(&batch))),
                MeshMaterial3d(materials.add(super::wire_material())),
                ChildOf(selection.island),
                super::WireframeEntity,
            ));
        }
        let mut entity = commands.spawn((
            Scenery,
            Mesh3d(meshes.add(batch.into_mesh())),
            MeshMaterial3d(materials.add(material)),
            IslandMesh,
            ChildOf(selection.island),
        ));
        if let Some(b) = breeze {
            entity.insert(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_harbor_stone_samples_the_rock_tile_on_every_face() {
        let world = VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into());
        let layers = Island::from_world(&world).mesh(&world, default());
        assert_eq!(layers.atlas.uvs.len(), 24);
        for face in layers.atlas.uvs.chunks_exact(4) {
            assert!(face.iter().flatten().all(|&x| x > 0. && x < 1. / 3.));
            assert_ne!(face[0][0], face[2][0]);
            assert_ne!(face[0][1], face[2][1]);
        }
    }

    #[test]
    fn canopy_blocks_light_but_keeps_cool_ambient() {
        let mut m = Island::empty();
        let sun = m.exposure(IVec3::ZERO, IVec3::Y);
        m.put(0, 2, 0, Oak);
        let shade = m.exposure(IVec3::ZERO, IVec3::Y);
        assert!(shade > 0. && shade < sun);
        let lit = daylight([1.; 3], IVec3::Y, sun, 1.);
        let shadow = daylight([1.; 3], IVec3::Y, shade, 1.);
        assert!(lit[0] > shadow[0] && shadow[2] > shadow[0]);
        let mut batch = SurfaceBatch::default();
        fringe(&mut batch, IVec3::ZERO, IVec3::Z, IVec3::NEG_X, sun);
        let tips: Vec<_> = batch.positions.chunks_exact(4).map(|p| p[2][1]).collect();
        assert!(tips.iter().any(|&y| y != tips[0]));
    }

    #[test]
    fn cameras_and_diagnostics_are_independent() {
        let mut s = Scenes::default();
        let mut camera = OrbitCamera {
            yaw: 1.,
            pitch: -0.2,
            radius: 14.,
            target_radius: 15.,
            center: Vec3::ONE,
        };
        let mut debug = DebugState {
            samples: true,
            ..default()
        };
        s.switch(&mut camera, &mut debug);
        assert!(s.island && !debug.samples);
        camera.center = Vec3::Y;
        s.switch(&mut camera, &mut debug);
        assert!(!s.island && debug.samples);
        assert_eq!(camera.center, Vec3::ONE);
        assert_eq!(camera.target_radius, 15.);
        s.switch(&mut camera, &mut debug);
        assert_eq!(camera.center, Vec3::Y);
    }
    #[test]
    fn lines_follow_edits_to_cloudrunners_rail() {
        let mut ship = super::super::new_ship_world();
        let make = |ship: &super::VoxelWorld| moorings(ship, &Transform::IDENTITY, &transform());
        let initial = make(&ship);
        assert_eq!(initial.len(), 2);
        ship.blocks.remove(&IVec3::new(-8, 11, -9)).unwrap();
        let changed = make(&ship);
        assert_ne!(initial[0].pose, changed[0].pose);
        assert_eq!(initial[1].pose, changed[1].pose);
        ship.blocks.clear();
        assert!(make(&ship).is_empty());
    }
    #[test]
    fn flowing_water_geometry_reflects_its_level() {
        let mut world = VoxelWorld::single(IVec3::ZERO, BlockKind::Foam.into());
        let mut water = super::super::water::Water::default();
        water.flows.insert(
            IVec3::ZERO,
            super::super::water::Flow {
                level: 5,
                falling: true,
                owner: 1,
            },
        );
        let layers = Island::from_world(&world).mesh(&world, default(), &water);
        let max_x = layers
            .water
            .positions
            .iter()
            .map(|p| p[0])
            .fold(0., f32::max);
        assert!((max_x - 0.5_f32.sqrt() * 0.5).abs() < 0.0001);

        world.blocks.insert(IVec3::ZERO, BlockKind::Water.into());
        water.flows.get_mut(&IVec3::ZERO).unwrap().falling = false;
        let layers = Island::from_world(&world).mesh(&world, default(), &water);
        let max_y = layers
            .water
            .positions
            .iter()
            .map(|p| p[1])
            .fold(-1., f32::max);
        assert_eq!(max_y, 0.);
    }
    #[test]
    fn harbor_has_a_continuous_river_and_both_tree_types() {
        let m = Island::build();
        for z in SPRING..=FALL {
            assert!(
                matches!(
                    m.get(IVec3::new(stream(z), water_level(z), z)),
                    Water | Foam
                ),
                "{z} {:?}",
                m.get(IVec3::new(stream(z), water_level(z), z))
            );
        }
        for kind in [Oak, Fir, Bush, Roof, Path, Light, Turf, Foam] {
            assert!(m.cells.contains(&kind));
        }
        assert_eq!(m.get(IVec3::new(PIER_END, 10, 0)), Plank);
        let mut body = body();
        let tree = &mut body.editor.tree;
        tree.refresh(&body.world);
        assert_eq!(tree.nodes[0].bounds.count, body.world.blocks.len());
        for name in [
            "House 01", "House 02", "House 03", "Bridge", "Deck", "Trees", "Rocks", "River",
            "Ground",
        ] {
            let id = tree.nodes.iter().position(|n| n.name == name).unwrap();
            let node = &tree.nodes[id];
            assert!(node.bounds.count > 0, "{name}");
            if node.group {
                assert_eq!(
                    node.bounds.count,
                    tree.nodes
                        .iter()
                        .filter(|n| n.parent == Some(id))
                        .map(|n| n.bounds.count)
                        .sum::<usize>()
                );
            }
        }

        assert_eq!(
            body.world.blocks.len(),
            m.cells.iter().filter(|&&k| k != Air).count()
        );
        let reconstructed = Island::from_world(&body.world);
        assert!(m.cells == reconstructed.cells);
        let layers = reconstructed.mesh(&body.world, default(), &default());
        for b in [
            layers.water,
            layers.lights,
            layers.atlas,
            layers.plaster,
            layers.foam,
            layers.fringe,
            layers.flowers,
            layers.leaves,
            layers.sprays,
        ] {
            assert!(!b.positions.is_empty());
            assert_eq!(b.positions.len(), b.colors.len());
        }
        let mut water = super::super::water::Water::default();
        water.refresh(&mut body.world, &mut body.editor.tree);
        assert!(water.flows.iter().any(|(p, f)| p.z > FALL && f.falling));
    }
}
