//! Shared authored level geometry. Node order is stable for editor ownership.
use crate::{Block, BlockKind, VoxelWorld, surface::GrainAxis};
use Cell::*;
use bevy::prelude::*;

#[derive(Default)]
pub struct Layout {
    pub nodes: Vec<(usize, String, bool)>,
    pub owners: std::collections::HashMap<IVec3, usize>,
}
impl Layout {
    fn new(root: &str, base: &str) -> Self {
        let mut layout = Self::default();
        layout.add(0, root, true);
        layout.add(0, base, false);
        layout
    }
    fn add(&mut self, parent: usize, name: &str, group: bool) -> usize {
        let id = self.nodes.len();
        self.nodes.push((parent, name.into(), group));
        id
    }
}
pub const YAW: f32 = -0.74;
pub const PIER_END: i32 = 88;
pub const BERTH: f32 = PIER_END as f32 + 21.;
pub const SPRING: i32 = -39;
pub const FALL: i32 = 56;
pub const BANK: i32 = 4;
pub fn transform() -> Transform {
    Transform::from_translation(world(Vec3::ZERO)).with_rotation(Quat::from_rotation_y(YAW))
}
pub fn world(p: Vec3) -> Vec3 {
    Quat::from_rotation_y(YAW) * (p - Vec3::X * (2. * BERTH))
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Cell {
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
pub const SIZE: IVec3 = IVec3::new(368, 264, 272);
pub const MIN: IVec3 = IVec3::new(-172, -124, -136);
// Keep the familiar workshop shortcuts for timber, stone, grass and dirt.
pub const PALETTE: [BlockKind; 16] = [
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
pub const CELLS: [Cell; 16] = [
    Plank, Rock, Turf, Path, Water, Earth, Roof, Plaster, Timber, Oak, Fir, Bush, Flower, Leaf,
    Foam, Light,
];

pub fn inside(p: IVec3) -> bool {
    let q = p - MIN;
    q.cmpge(IVec3::ZERO).all() && q.cmplt(SIZE).all()
}
pub fn position(index: usize) -> IVec3 {
    let i = index as i32;
    MIN + IVec3::new(i % SIZE.x, i / (SIZE.x * SIZE.z), (i / SIZE.x) % SIZE.z)
}

pub fn island() -> (VoxelWorld<Block>, Layout) {
    let mut blocks = std::collections::HashMap::new();
    let Island {
        cells, mut tree, ..
    } = Island::build();
    for (i, k) in cells.into_iter().enumerate() {
        if k == Air {
            continue;
        }
        let kind = PALETTE[CELLS.iter().position(|&cell| cell == k).unwrap()];
        let axis = if k == Timber {
            GrainAxis::Y
        } else {
            GrainAxis::X
        };
        blocks.insert(position(i), Block { kind, axis });
    }
    tree.owners = crate::subdivide(tree.owners);
    (
        VoxelWorld {
            blocks: crate::subdivide(blocks),
            revision: 1,
        },
        tree,
    )
}
pub struct Island {
    pub cells: Vec<Cell>,
    tree: Layout,
    // Zero disables ownership tagging when reconstructing the render grid.
    owner: usize,
    part: Option<(Cell, usize)>,
    river: usize,
    trail: usize,
}
impl Island {
    pub fn empty() -> Self {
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
    pub fn put(&mut self, x: i32, y: i32, z: i32, k: Cell) {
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
    pub fn get(&self, p: IVec3) -> Cell {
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
    pub fn build() -> Self {
        let mut map = Self::empty();
        map.tree = Layout::new("Harbor Island", "Ground");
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
                        if dist == BANK && rough > 0.79 {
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
                if water_level(z + 1) < y {
                    // Cut the bed down one row before the lip. Close the
                    // outside corner where the channel turns during a drop.
                    map.put(x, y - 2, z, Water);
                    if (x - stream(z + 1)).abs() > BANK {
                        map.put(x, y, z + 1, Rock);
                    }
                }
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

pub fn noise(x: i32, z: i32) -> f32 {
    let h = (x as u32).wrapping_mul(0x9e3779b1) ^ (z as u32).wrapping_mul(0x85ebca77);
    let h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    ((h ^ (h >> 15)) & 65535) as f32 / 65535.
}
pub fn water_level(z: i32) -> i32 {
    9 + (-z).max(0) / 6
}
pub fn stream(z: i32) -> i32 {
    (3. + 5. * (z as f32 * 0.12).sin()) as i32
}
pub fn on_path(x: f32, z: f32) -> bool {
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

pub fn cloudrunner() -> (VoxelWorld<Block>, Layout) {
    use BlockKind::*;
    use GrainAxis::*;
    let mut t = Layout::new("Cloudrunner", "Hull");
    let deck = t.add(0, "Deck", false);
    let rig = t.add(0, "Rigging", true);

    let mast = t.add(rig, "Masts", false);
    let cabin = t.add(0, "Cabin", false);
    let drives = t.add(0, "Engines", true);
    let port = t.add(drives, "Port engine", false);
    let star = t.add(drives, "Starboard engine", false);
    let owner = std::cell::Cell::new(1);
    let mut world = VoxelWorld {
        blocks: Default::default(),
        revision: 1,
    };
    let mut put = |x, y, z, kind, axis| {
        t.owners.insert(
            IVec3::new(x, y, z),
            if owner.get() == 1 && y >= 9 {
                deck
            } else {
                owner.get()
            },
        );
        world
            .blocks
            .insert(IVec3::new(x, y, z), Block { kind, axis });
    };
    // Stepped ribs, hollow hold, sheer line and raised forecastle.
    for x in -24i32..=24 {
        let beam = (9 - ((-x - 10).max(0) * 3 + 2) / 5 - (x - 18).max(0) / 2).max(1);
        let keel = ((-x - 14).max(0) * 2 / 3).max((x - 17).max(0) / 2);
        let deck = 9 + (-x - 15).max(0) / 4;
        for y in keel..=deck {
            let w = (beam - [6, 4, 3, 2, 1, 1, 0][(y - keel).min(6) as usize]).max(0);
            for z in -w..=w {
                if y > keel && y < deck && z.abs() < w - 1 {
                    continue;
                }
                let kind = if y == deck && z.abs() == w {
                    Brass
                } else if y == keel && keel == 0 {
                    Iron
                } else {
                    WoodenPlank
                };
                put(x, y, z, kind, X);
            }
        }
        for s in [-1, 1] {
            let z = s * beam;
            if x % 4 == 0 || x.abs() == 23 {
                for y in deck - 2..=deck + 3 {
                    put(x, y, z, if y == deck + 3 { Brass } else { WoodenPlank }, Y);
                }
            }
            put(x, deck + 2, z, WoodenPlank, X);
            if matches!(x, -10 | 1 | 19) {
                for y in 4..=8 {
                    put(x, y, z, if y == 6 { Brass } else { Iron }, Y);
                }
            }
        }
    }
    owner.set(deck);
    // Paired pennants hanging over the gunwales.
    for s in [-1, 1] {
        for x in -7..=-4 {
            for y in 4..=9 {
                put(x, y, 10 * s, if y == 4 { Brass } else { Canvas }, Y);
            }
        }
    }
    // Bow spar, suspension lantern and foredeck capstan.
    for x in -36..=-16 {
        put(
            x,
            12 + (-x - 16) / 7,
            0,
            if x % 5 == 0 { Brass } else { WoodenPlank },
            X,
        );
    }
    for (x, y) in [(-30, 13), (-23, 12)] {
        put(x, y, 0, Brass, Y);
    }
    for y in [7, 8, 9, 10, 14] {
        put(
            -34,
            y,
            0,
            if (8..=9).contains(&y) { Lantern } else { Brass },
            Y,
        );
    }
    for y in [7, 10] {
        for z in -1..=1 {
            for x in -35..=-33 {
                put(x, y, z, Iron, X);
            }
        }
    }
    for y in 10..=13 {
        for z in -2..=2 {
            for x in -18..=-16 {
                put(x, y, z, if y == 12 { Brass } else { WoodenPlank }, Z);
            }
        }
    }
    owner.set(cabin);
    // Stern cabin with two tiers of windows, overhanging eaves and a roof rail.
    for y in 10..=21 {
        let (w, start, end): (i32, i32, i32) = match y {
            15 | 21 => (8, 9, 25),
            16..=20 => (6, 12, 23),
            _ => (7, 10, 23),
        };
        for x in start..=end {
            for z in -w..=w {
                let side = z.abs() == w;
                if !side && x != start && x != end && y != 15 && y != 21 {
                    continue;
                }
                if x == start && z.abs() < 2 && y <= 13 {
                    continue;
                }
                let (kind, axis) = if y == 21 {
                    (Canvas, X)
                } else if y == 15 {
                    (WoodenPlank, X)
                } else if (side && (x - start) % 4 == 0) || (!side && z % 4 == 0) {
                    (ReinforcedWood, Y)
                } else if matches!(y, 12 | 13 | 18 | 19) {
                    (Lantern, Y)
                } else {
                    (WoodenPlank, if side { X } else { Z })
                };
                put(x, y, z, kind, axis);
            }
        }
    }
    for s in [-1, 1] {
        owner.set(cabin);
        for x in 10..=24 {
            if (x - 10) % 3 == 0 {
                put(x, 22, s * 7, Brass, Y);
            }
            put(x, 23, s * 7, WoodenPlank, X);
        }
        for z in -7..=7 {
            put(17 + s * 7, 23, z, WoodenPlank, Z);
        }
        owner.set(if s < 0 { port } else { star });
        // Outboard engine. Annular brass collars around a stepped crystal lens.
        for x in 4i32..=22 {
            for dy in -5..=5 {
                for dz in -5..=5 {
                    let r = dy * dy + dz * dz;
                    let collar = matches!(x, 6 | 7 | 16 | 17 | 21);
                    let kind = if x <= 5 {
                        if r > if x == 4 { 1 } else { 6 } {
                            continue;
                        }
                        Crystal
                    } else if r <= 9 && x <= 7 {
                        Crystal
                    } else if r <= if collar { 26 } else { 19 } {
                        if (collar && r > 14) || (x >= 17 && r > 9) {
                            Brass
                        } else {
                            Iron
                        }
                    } else {
                        continue;
                    };
                    put(x, 6 + dy, s * (12 + dz), kind, X);
                }
            }
        }
        for x in 22..=35 {
            put(x, 6, s * 12, if x % 3 == 0 { Brass } else { Iron }, X);
        }
        for i in -5i32..=5 {
            for (dy, dz) in [(i, i / 2), (-i / 2, i)] {
                for x in 30..=31 {
                    put(
                        x,
                        6 + dy,
                        s * (12 + dz),
                        if i.abs() < 2 { Brass } else { WoodenPlank },
                        X,
                    );
                }
            }
        }
    }
    owner.set(mast);
    // Mainmast, fighting top, yards and forked pennant.
    for y in 10..=46 {
        let w = if y < 14 {
            2
        } else if y < 39 {
            1
        } else {
            0
        };
        for x in -w..=w {
            for z in -w..=w {
                put(
                    x - 3,
                    y,
                    z,
                    if matches!(y, 13 | 16 | 38 | 42 | 46) {
                        Brass
                    } else {
                        WoodenPlank
                    },
                    Y,
                );
            }
        }
    }
    for x in -6..=0 {
        for z in -3..=3 {
            if (x + 3) * (x + 3) + z * z <= 11 {
                put(x, 41, z, WoodenPlank, Z);
            }
        }
    }
    for i in 1..=14 {
        for j in 0..4 {
            if i > 11 && (j == 1 || j == 2) {
                continue;
            }
            put(i - 3, 46 - j - i / 6, (i / 3) % 2, Canvas, X);
        }
    }
    for y in [15, 39] {
        for z in -19i32..=19 {
            put(
                -5,
                y,
                z,
                if z.abs() % 6 == 1 { Brass } else { WoodenPlank },
                Z,
            );
        }
    }
    owner.set(mast);
    // Seat both ends of the cloth against their yards.
    for y in [15, 39] {
        for z in -17..=17 {
            put(-6, y, z, WoodenPlank, Z);
        }
    }
    for s in [-1, 1] {
        put(-5, 38, s * 18, Brass, Y);
        put(11, 24, s * 4, Brass, Y);
        put(11, 23, s * 4, Brass, X);
        put(7, 9, s * 9, Brass, Y);
    }
    world.blocks = crate::subdivide(world.blocks);
    t.owners = crate::subdivide(t.owners);
    (world, t)
}

pub fn sail_tile(h: i32, z: i32) -> (f32, [u8; 3]) {
    let belly = 3.6 * (1. - (h as f32 / 11.).powi(2));

    let (a, b) = (z.abs().max(h.abs()), z.abs().min(h.abs()));
    let r = h * h + z * z;
    let gold =
        (45..=58).contains(&r) || (a <= 10 && b == 0) || a + 4 * b <= 8 || (a == b && a <= 6);
    let color = if gold && r > 2 {
        [235, 164, 66]
    } else {
        [24, 46, 99]
    };

    (belly, color)
}
pub fn rigging(mut emit: impl FnMut(&str, Vec3, Vec3, f32)) {
    let mut line = |name: &str, a: Vec3, b: Vec3, sag: f32| emit(name, a * 2., b * 2., sag * 2.);
    line(
        "Forestay",
        Vec3::new(-3., 46., 0.),
        Vec3::new(-34., 14., 0.),
        0.85,
    );
    line(
        "Lantern cord",
        Vec3::new(-34., 14., 0.),
        Vec3::new(-34., 10., 0.),
        0.,
    );
    for (side, s) in [("Port", -1.), ("Starboard", 1.)] {
        line(
            &format!("{side} brace"),
            Vec3::new(-5., 38., s * 18.),
            Vec3::new(11., 24., s * 4.),
            0.75,
        );
        line(
            &format!("{side} shroud"),
            Vec3::new(-5., 15., s * 18.),
            Vec3::new(7., 9., s * 9.),
            0.55,
        );
    }
}
pub fn anvil() -> Vec<(IVec3, Block)> {
    let mut cells = Vec::new();
    for (y, xs, depth) in [
        (0, -1..=1, 1),
        (1, 0..=0, 0),
        (2, -2..=1, 1),
        (2, -3..=-3, 0),
    ] {
        for x in xs {
            for z in -depth..=depth {
                cells.push((IVec3::new(x, y, z), BlockKind::Iron.into()));
            }
        }
    }

    crate::subdivide(cells.into_iter().collect())
        .into_iter()
        .collect()
}

pub fn moorings(
    ship: &std::collections::HashMap<IVec3, Block>,
    ship_pose: &Transform,
    island_pose: &Transform,
) -> Vec<(Vec3, Vec3)> {
    let mut ropes = Vec::new();
    for (z, rail) in [
        (-6, Vec3::new(-8., 11., -9.)),
        (6, Vec3::new(-16., 11., -5.)),
    ] {
        let Some(&target) = ship
            .keys()
            .min_by_key(|p| ((**p - rail.as_ivec3() * 2).length_squared(), p.x, p.y, p.z))
        else {
            continue;
        };
        let rail = target.as_vec3();
        let a = 2. * Vec3::new(PIER_END as f32, 12., z as f32);
        let b = island_pose.rotation.inverse()
            * (ship_pose.transform_point(rail) - island_pose.translation);
        if a.distance(b) > 0.01 {
            ropes.push((a, b));
        }
    }
    ropes
}
