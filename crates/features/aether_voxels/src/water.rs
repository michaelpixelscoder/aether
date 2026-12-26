//! Shared sparse water propagation, rigid tiles and waterfall geometry.
mod gpu;
use crate::{Block, BlockKind, surface::SurfaceBatch};
use bevy::prelude::*;
pub use gpu::{TilePlugin, TileSurface};
use std::collections::{HashMap, HashSet, VecDeque};
const FULL: u8 = 10;
const FALL_LENGTH: u8 = 30;
pub fn liquid(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Water | BlockKind::Foam)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flow {
    pub level: u8,
    pub falling: bool,
    pub owner: usize,
}

impl Flow {
    fn fraction(self) -> f32 {
        self.level as f32 / if self.falling { FALL_LENGTH } else { FULL } as f32
    }

    pub fn block(self) -> Block {
        if self.falling {
            BlockKind::Foam.into()
        } else {
            BlockKind::Water.into()
        }
    }
}

fn fall_time(level: u8) -> f32 {
    // Time to cross one more cell while accelerating from the lip.
    let depth = (FALL_LENGTH - level) as f32;
    0.32 * ((depth + 1.).sqrt() - depth.sqrt())
}

#[derive(Default, Clone)]
pub struct Water {
    pub flows: HashMap<IVec3, Flow>,
    pub sources: Vec<IVec3>,
    pub arrival: HashMap<IVec3, f32>,
    // Local velocity in metres per second. Sources with no outlet stay still.
    pub currents: HashMap<IVec3, Vec3>,
}
#[derive(Component, Default, Clone, Deref)]
pub struct Field(pub std::sync::Arc<Water>);
impl Water {
    pub fn arrived(&self, p: IVec3, t: f32) -> bool {
        self.arrival.get(&p).is_some_and(|at| *at <= t)
    }
    pub fn current(&self, p: IVec3, t: f32) -> Vec3 {
        if self.arrival.get(&p).is_some_and(|at| *at > t) {
            return Vec3::ZERO;
        }
        self.currents.get(&p).copied().unwrap_or_default()
    }
    pub fn fill(&self, p: IVec3, t: f32) -> f32 {
        if !self.arrived(p, t) {
            return 0.;
        }
        if falling(self, p) { 1. } else { level(self, p) }
    }

    pub fn solve(
        &mut self,
        blocks: &Grid,
        owner: impl Fn(IVec3) -> usize,
        inside: impl Fn(IVec3) -> bool,
        now: f32,
    ) {
        let sources: Vec<_> = blocks
            .iter()
            .filter_map(|(&p, b)| matches!(b.kind, BlockKind::Water | BlockKind::Foam).then_some(p))
            .collect();
        self.solve_sources(blocks, owner, inside, now, sources);
    }
    /// Reuse a maintained source index when edits are known.
    pub fn solve_sources(
        &mut self,
        blocks: &Grid,
        owner: impl Fn(IVec3) -> usize,
        inside: impl Fn(IVec3) -> bool,
        now: f32,
        mut sources: Vec<IVec3>,
    ) {
        self.flows.clear();
        let previous = std::mem::take(&mut self.currents);
        let old = std::mem::take(&mut self.arrival);
        sources.sort_by_key(|p| (p.x, p.y, p.z));
        sources.dedup();
        let source_set: HashSet<_> = sources.iter().copied().collect();
        self.sources = sources;
        let mut queue: VecDeque<_> = self
            .sources
            .iter()
            .copied()
            .map(|p| {
                (
                    p,
                    Flow {
                        level: FULL,
                        falling: false,
                        owner: owner(p),
                    },
                )
            })
            .collect();

        while let Some((p, flow)) = queue.pop_front() {
            if !source_set.contains(&p) && self.flows.get(&p) != Some(&flow) {
                continue;
            }

            let below = p + IVec3::NEG_Y;
            // A fall that reaches a pool has already joined it. Spreading
            // from the air above it would flood the banks of two-cell steps.
            if !inside(below) || (flow.falling && source_set.contains(&below)) {
                continue;
            }
            let can_fall = !source_set.contains(&below)
                && (!blocks.contains_key(&below) || self.flows.contains_key(&below));
            // A vertical run has its own budget. Landing converts remaining
            // volume back to the ten-step lateral scale.
            let level = match (flow.falling, can_fall) {
                (false, true) => FALL_LENGTH,
                (true, false) => ((flow.level as u16 * FULL as u16) / FALL_LENGTH as u16) as u8,
                _ => flow.level - 1,
            };
            if level == 0 || (flow.falling && flow.level == 1) {
                continue;
            }
            let directions: &[IVec3] = if can_fall {
                &[IVec3::NEG_Y]
            } else {
                &[IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
            };
            for &direction in directions {
                let next = p + direction;
                if !inside(next) || blocks.contains_key(&next) {
                    continue;
                }
                // Water descending into an existing pool joins it instead
                // of growing a second sheet across the tops of its banks.
                if !can_fall && source_set.contains(&(next - IVec3::Y)) {
                    continue;
                }
                let next_flow = Flow {
                    level,
                    falling: direction == IVec3::NEG_Y,
                    owner: flow.owner,
                };
                if self.flows.get(&next).is_some_and(|old| {
                    old.falling && !next_flow.falling
                        || old.falling == next_flow.falling && old.level >= next_flow.level
                }) {
                    continue;
                }
                let start = self.arrival.get(&p).copied().unwrap_or(now).max(now);
                let travel = if can_fall { fall_time(level) } else { 0.12 };
                let speed = if can_fall {
                    (crate::BLOCK_METRES / travel).min(9.)
                } else {
                    crate::BLOCK_METRES / travel
                };
                let velocity = direction.as_vec3() * speed;
                let arrival = old
                    .get(&next)
                    .copied()
                    .filter(|_| {
                        previous.get(&next) == Some(&velocity)
                            && self.arrival.get(&p).is_none_or(|parent| {
                                parent <= &now || *parent + travel <= old[&next] + 0.001
                            })
                    })
                    .unwrap_or(start + travel);
                self.currents.insert(next, velocity);
                self.arrival.insert(next, arrival);
                self.flows.insert(next, next_flow);
                queue.push_back((next, next_flow));
            }
        }
        // A level pool has no pressure gradient. Only its exposed lip drains.
        // Generated cells keep their propagation velocity, including falls.
        for &p in &self.sources {
            if source_set.contains(&(p + IVec3::Y)) {
                continue;
            }
            let mut out = Vec3::ZERO;
            for d in SIDES {
                let q = p + d;
                if !blocks.contains_key(&q)
                    && (source_set.contains(&(q - IVec3::Y))
                        || self.flows.get(&q).is_some_and(|f| {
                            !f.falling && f.level < FULL && self.currents[&q].dot(d.as_vec3()) > 0.
                        }))
                {
                    out += d.as_vec3();
                }
            }
            if out != Vec3::ZERO {
                self.currents.insert(p, out.normalize() * 1.6);
            }
        }
    }
}
use crate::BLOCK_CM;
const TILES: usize = BLOCK_CM / 5;
const THICKNESS: f32 = 1.6 / BLOCK_CM as f32;
const STEP: f32 = 1. / TILES as f32;
const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
type Grid = HashMap<IVec3, Block>;

fn wet(grid: &Grid, water: &Water, p: IVec3) -> bool {
    water.flows.contains_key(&p)
        || grid
            .get(&p)
            .is_some_and(|b| matches!(b.kind, BlockKind::Water | BlockKind::Foam))
}
fn level(water: &Water, p: IVec3) -> f32 {
    water.flows.get(&p).map_or(1., |f| f.fraction())
}
// Only an exposed surface can be partially filled. Stacked cells share
// their boundary plane even when the solver assigns different levels.
fn height_at(grid: &Grid, water: &Water, p: IVec3) -> f32 {
    if falling(water, p) || wet(grid, water, p + IVec3::Y) {
        1.
    } else {
        level(water, p)
    }
}
fn falling(water: &Water, p: IVec3) -> bool {
    water.flows.get(&p).is_some_and(|f| f.falling)
}

// Evaluate each lattice corner from the same incident cells on both sides
// of a horizontal seam. A shared axis stays full width even at a stepped lip.
fn corner(grid: &Grid, water: &Water, p: IVec3, side: IVec3, top: bool) -> Vec3 {
    let base = if top { p } else { p - IVec3::Y };
    let mut point = base.as_vec3() + (side + IVec3::Y).as_vec3() * 0.5;
    let x = IVec3::X * side.x;
    let z = IVec3::Z * side.z;
    let mut inset = 0.5;
    let mut mask = 0;
    for (i, d) in [IVec3::ZERO, x, z, side].into_iter().enumerate() {
        for q in [base + d, base + d + IVec3::Y] {
            if wet(grid, water, q) {
                mask |= 1 << i;
                let width = if falling(water, q) {
                    level(water, q).sqrt()
                } else {
                    1.
                };
                inset = f32::min(inset, (1. - width) * 0.5);
            }
        }
    }
    if mask & 0b1010 == 0 {
        point.x -= side.x as f32 * inset;
    }
    if mask & 0b1100 == 0 {
        point.z -= side.z as f32 * inset;
    }
    point
}

// A one-cell change between connected water columns is a ramp. Air
// below a ledge and vertical falling streams still need curtain geometry.
fn surface_neighbor(grid: &Grid, water: &Water, p: IVec3, q: IVec3) -> Option<IVec3> {
    if falling(water, p) {
        return None;
    }
    // The upper reach may be just one layer of water on solid bed.
    let cell = if wet(grid, water, q + IVec3::Y) {
        q + IVec3::Y
    } else if wet(grid, water, q) {
        q
    } else if grid.contains_key(&q) {
        return None;
    } else {
        q - IVec3::Y
    };
    if !wet(grid, water, cell) || falling(water, cell) || wet(grid, water, cell + IVec3::Y) {
        return None;
    }
    let y = cell.y as f32 - 0.5 + height_at(grid, water, cell);
    let own = p.y as f32 - 0.5 + height_at(grid, water, p);
    ((own - y).abs() <= 1.0001).then_some(cell)
}

// Spread a bed change over the approach and runout. Stop at banks and
// falls, and bound the displacement so the surface stays near its voxel.
fn surface_height(grid: &Grid, water: &Water, p: IVec3) -> f32 {
    let own = p.y as f32 - 0.5 + height_at(grid, water, p);
    let mut offset = 0.;
    for dir in SIDES {
        let mut delta = 0.;
        for distance in 1..=2 {
            if let Some(q) = surface_neighbor(grid, water, p, p + dir * distance) {
                delta = q.y as f32 - 0.5 + height_at(grid, water, q) - own;
            } else {
                // Extend the last valid sample to the bank.
                offset += delta * (3 - distance) as f32;
                break;
            }
            offset += delta;
        }
    }
    // Leave room for wave crests below the bank and roll the last
    // supported row into the vertical sheet.
    let rim = if falling(water, p - IVec3::Y) {
        0.24
    } else {
        0.
    };
    own.min(p.y as f32 + 0.34) + (offset / 5.).clamp(-0.4, 0.4) - rim
}

// The four corner heights are shared across cells. Sample their bilinear
// patch at each plate center and use the local tangent for rigid rotation.
struct Patch {
    heights: [f32; 4],
    nx: usize,
    nz: usize,
    shore: [bool; 4],
}
impl Patch {
    fn new(grid: &Grid, water: &Water, p: IVec3) -> Self {
        let own = surface_height(grid, water, p);
        let neighbor =
            |q| surface_neighbor(grid, water, p, q).map(|cell| surface_height(grid, water, cell));
        let sides = SIDES.map(|d| neighbor(p + d));
        let heights = [(1, 3), (0, 3), (1, 2), (0, 2)].map(|(x, z)| {
            let diagonal = if sides[x].is_some() || sides[z].is_some() {
                neighbor(p + SIDES[x] + SIDES[z])
            } else {
                None
            };
            let mut values = [own; 4];
            let mut count = 1;
            for y in [sides[x], sides[z], diagonal].into_iter().flatten() {
                values[count] = y;
                count += 1;
            }
            let y = values[..count].iter().sum::<f32>() / count as f32;
            // Roll only exposed corners. At stepped outlets a concave
            // corner belongs to three plates and must use their shared mean.
            let exposed = [x, z]
                .into_iter()
                .any(|i| sides[i].is_none() && !grid.contains_key(&(p + SIDES[i])));
            let lip = count <= 2
                && exposed
                && falling(water, p - IVec3::Y)
                && [x, z]
                    .into_iter()
                    .all(|i| sides[i].is_none() || falling(water, p + SIDES[i] - IVec3::Y));
            if lip {
                (y - 0.28).max(p.y as f32 - 0.45)
            } else {
                y
            }
        });
        let [a, b, c, d] = heights;
        // Steeper runs need more rows to cover the same horizontal distance
        // without stretching the 5 cm plates.
        let rows = |s: f32| ((1. + s * s).sqrt() / STEP).round() as usize;
        Self {
            heights,
            nx: rows((b - a).abs().max((d - c).abs())),
            nz: rows((c - a).abs().max((d - b).abs())),
            shore: sides.map(|y| y.is_none()),
        }
    }

    fn sample(&self, x: f32, z: f32) -> (f32, Vec2) {
        let [a, b, c, d] = self.heights;
        let twist = a - b - c + d;
        (
            a + (b - a) * x + (c - a) * z + twist * x * z,
            Vec2::new(b - a + twist * z, c - a + twist * x),
        )
    }

    fn indices(&self, local: Vec3) -> (usize, usize) {
        let index = |v: f32, n: usize| (((v + 0.5) * n as f32) as usize).min(n - 1);
        (index(local.x, self.nx), index(local.z, self.nz))
    }
}

pub struct Tile {
    center: Vec3,
    slope: Vec2,
    foam: f32,
    depth: f32,
    seed: f32,
    arrival: f32,
}
pub struct Strip {
    corners: [Vec3; 4],
    seed: f32,
    lip: Option<Tile>,
    arrival: f32,
    duration: f32,
    end: bool,
}
#[derive(Default)]
pub struct Sheet {
    tiles: Vec<Tile>,
    strips: Vec<Strip>,
    spray: Vec<Puff>,
}
fn noise(p: Vec3) -> f32 {
    let mut h = (p.x * 100.).round() as i32 as u32;
    for v in [p.y, p.z] {
        h = h.wrapping_mul(0x9e3779b1) ^ ((v * 100.).round() as i32 as u32);
        h = (h ^ (h >> 16)).wrapping_mul(0x85ebca77);
    }
    (h >> 16) as f32 / 65535.
}

impl Sheet {
    pub fn cell(&mut self, grid: &Grid, water: &Water, p: IVec3) {
        let fall = falling(water, p);
        let arrival = water.arrival.get(&p).copied().unwrap_or(0.);
        let duration = if fall {
            fall_time(water.flows[&p].level)
        } else {
            0.
        };
        let height = height_at(grid, water, p);
        let top = p.as_vec3() + Vec3::Y * (height - 0.5);
        let open = !wet(grid, water, p + IVec3::Y);
        let patch = open.then(|| Patch::new(grid, water, p));
        if let Some(patch) = &patch
            && !grid.contains_key(&(p + IVec3::Y))
        {
            for i in 0..patch.nx {
                for j in 0..patch.nz {
                    self.tiles.push(Tile::new(grid, water, p, patch, i, j));
                }
            }
        }
        let below = p - IVec3::Y;
        if fall {
            let terminal = !wet(grid, water, below);
            let origin = p.as_vec3();
            for i in 0..if terminal { 36 } else { 2 } {
                let mut puff = Puff::new(origin, i, terminal);
                puff.arrival = arrival;
                self.spray.push(puff);
            }
        }
        for (side, n) in SIDES.into_iter().enumerate() {
            if patch.as_ref().is_some_and(|patch| !patch.shore[side]) {
                continue;
            }
            let q = p + n;
            let bottom = if wet(grid, water, q) {
                if height_at(grid, water, q) >= height {
                    continue;
                }
                height_at(grid, water, q)
            } else if grid.contains_key(&q) {
                continue;
            } else {
                0.
            };
            let u = n.cross(IVec3::Y);
            let ends = [n - u, n + u].map(|s| {
                let mut a = corner(grid, water, p, s, true);
                let mut b = corner(grid, water, p, s, false);
                a.y = top.y;
                b.y += bottom;
                [a, b]
            });
            let [[a, b], [c, d]] = ends;
            let strips = patch
                .as_ref()
                .map_or(TILES, |patch| if n.x != 0 { patch.nz } else { patch.nx });
            for k in 0..strips {
                let t = k as f32 / strips as f32;
                let next = (k + 1) as f32 / strips as f32;
                let seed = noise((p.as_vec3() + u.as_vec3() * t).with_y(0.));
                self.strips.push(Strip {
                    corners: [a.lerp(c, t), a.lerp(c, next), b.lerp(d, next), b.lerp(d, t)],
                    seed,
                    arrival,
                    duration,
                    lip: patch.as_ref().map(|patch| {
                        let offset = n.as_vec3() * 0.5 + u.as_vec3() * ((t + next) * 0.5 - 0.5);
                        let (i, j) = patch.indices(offset);
                        Tile::new(grid, water, p, patch, i, j)
                    }),
                    end: fall && !wet(grid, water, below) && !grid.contains_key(&below),
                });
            }
        }
    }
}

pub fn depth(grid: &Grid, water: &Water, eye: Vec3, t: f32) -> f32 {
    let mut p = (eye + Vec3::splat(0.5)).floor().as_ivec3();
    // A crest can reach just above its simulation cell.
    if !grid.contains_key(&p) && !water.arrived(p, t) {
        p -= IVec3::Y;
    }
    let active = |p| grid.get(&p).is_some_and(liquid) || water.arrived(p, t);
    if !active(p) || falling(water, p) {
        return 0.;
    }
    while active(p + IVec3::Y) && !falling(water, p + IVec3::Y) {
        p += IVec3::Y;
    }
    let patch = Patch::new(grid, water, p);
    let (i, j) = patch.indices(eye - p.as_vec3());
    let tile = Tile::new(grid, water, p, &patch, i, j);
    let (center, rot, _) = tile.pose(t);
    let normal = rot * Vec3::Y;
    ((center - eye).dot(normal) / normal.y).max(0.)
}

impl Tile {
    fn new(grid: &Grid, water: &Water, p: IVec3, patch: &Patch, i: usize, j: usize) -> Self {
        let x = (i as f32 + 0.5) / patch.nx as f32;
        let z = (j as f32 + 0.5) / patch.nz as f32;
        let (y, slope) = patch.sample(x, z);
        let center = Vec3::new(p.x as f32 + x - 0.5, y, p.z as f32 + z - 0.5);
        let depth = (1..=4)
            .take_while(|i| wet(grid, water, p - IVec3::Y * *i))
            .count() as f32;
        let edge = [patch.nx - 1 - i, i, patch.nz - 1 - j, j]
            .into_iter()
            .zip(patch.shore)
            .any(|(d, shore)| d == 0 && shore);
        Self {
            center,
            slope,
            depth,
            seed: noise(center),
            arrival: water.arrival.get(&p).copied().unwrap_or(0.),
            foam: if grid.get(&p).is_some_and(|b| b.kind == BlockKind::Foam) {
                0.8
            } else if edge {
                0.65
            } else {
                0.
            },
        }
    }

    fn pose(&self, t: f32) -> (Vec3, Quat, f32) {
        let p = self.center;
        let (s, c) = (1.74 * p.z + 0.93 * p.x - 2.6 * t).sin_cos();
        let (r, d) = (3.1 * p.x - 2.2 * p.z + 1.9 * t).sin_cos();
        let (bob, roll) = (self.seed * 31. + t * (3.3 + 1.6 * self.seed)).sin_cos();
        let h = 0.042 * s + 0.019 * r + 0.009 * bob;
        let normal = Vec3::new(
            -self.slope.x - 0.039 * c - 0.059 * d + 0.045 * roll,
            1.,
            -self.slope.y - 0.073 * c + 0.042 * d + 0.036 * bob,
        )
        .normalize();
        (
            p + Vec3::Y * h,
            Quat::from_rotation_arc(Vec3::Y, normal),
            s * 0.7 + r * 0.3,
        )
    }
}

// A stable pool of camera-facing soft sprites. Larger droplets settle
// faster than the mist and drag carries the cloud toward the local wind.
pub struct Puff {
    origin: Vec3,
    position: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
    seed: f32,
    mist: bool,
    terminal: bool,
    arrival: f32,
}
impl Puff {
    fn new(origin: Vec3, index: usize, terminal: bool) -> Self {
        let seed = noise(origin + Vec3::Y * (index as f32 * 0.17));
        let mist = seed < 0.34;
        let mut p = Self {
            origin,
            position: origin,
            velocity: Vec3::ZERO,
            age: 0.,
            life: if mist { 1.6 + seed } else { 0.65 + seed * 0.55 },
            seed,
            mist,
            terminal,
            arrival: 0.,
        };
        p.reset();
        p
    }
    fn reset(&mut self) {
        let (x, z) = (self.seed * 65.).sin_cos();
        let lateral = Vec3::new(x, 0., z);
        // Independent coordinates throughout the falling cell, resampled
        // on every lifetime so neither rings nor rows repeat.
        let random = |salt| noise(self.origin + Vec3::new(salt, self.seed * 91., 0.)) - 0.5;
        self.position = self.origin + Vec3::new(random(1.), random(2.), random(3.));
        self.velocity = lateral * (1. + 2. * self.seed)
            + Vec3::Y
                * if self.terminal {
                    1.7 + 3. * self.seed
                } else {
                    -1.8
                };
        self.age = 0.;
    }
    fn advance(&mut self, dt: f32, wind: Vec3, gravity: Vec3) {
        let drag = if self.mist { 1.7 } else { 0.38 };
        let acceleration = gravity * if self.mist { 0.10 } else { 1. };
        let mut remaining = dt;
        while remaining > 0. {
            let step = remaining.min(self.life - self.age);
            let terminal = wind + acceleration / drag;
            let response = 1. - (-drag * step).exp();
            self.position += terminal * step + (self.velocity - terminal) * (response / drag);
            self.velocity = self.velocity.lerp(terminal, response);
            self.age += step;
            remaining -= step;
            if self.age >= self.life {
                self.seed = (self.seed + 0.618034).fract();
                self.reset();
            }
        }
    }
}

#[derive(Component)]
pub enum Layer {
    Surface(Vec<Tile>),
    Curtain(Vec<Strip>),
    Mist(Vec<Puff>),
}
impl Layer {
    pub fn frame(&self, t: f32, eye: Vec3) -> SurfaceBatch {
        let mut batch = SurfaceBatch::default();
        self.quads(t, eye, |[a, b, c, d], colors| {
            let i = batch.positions.len();
            // The unreached part of a fall is collapsed to its top edge.
            // Supply a finite normal until its leading edge opens up.
            let v = if d == a { Vec3::NEG_Y } else { d - a };
            batch.quad(a, b - a, v, [0., 0., 1., 1.], colors[0]);
            batch.positions[i + 3] = d.to_array();
            batch.positions[i + 2] = c.to_array();
            batch.colors[i..].copy_from_slice(&colors);
        });
        // Each plate owns eight unshared vertices. Reuse its top and bottom
        // rings for the four side walls and keep one draw for the whole river.
        if matches!(self, Self::Surface(_)) {
            for i in (0..batch.positions.len() as u32).step_by(8) {
                for j in 0..4 {
                    let a = i + j;
                    let b = i + (j + 1) % 4;
                    batch.indices.extend([a, a + 4, b + 4, a, b + 4, b]);
                }
            }
        }
        batch
    }

    fn quads(&self, t: f32, eye: Vec3, mut emit: impl FnMut([Vec3; 4], [[f32; 4]; 4])) {
        let square = |p: Vec3, u: Vec3, v: Vec3| {
            let a = p - (u + v) * 0.5;
            [a, a + u, a + u + v, a + v]
        };
        match self {
            Self::Surface(tiles) => {
                for tile in tiles {
                    let (p, rot, wave) = tile.pose(t);
                    let visible = ((t - tile.arrival + 0.12) / 0.12).clamp(0., 1.);
                    let u = rot * Vec3::X * STEP;
                    let v = rot * Vec3::NEG_Z * STEP;
                    let view = (eye - p).normalize_or_zero();
                    let half = (view + Vec3::new(-0.35, 0.86, -0.36)).normalize_or_zero();
                    let shine = (rot * Vec3::Y).dot(half).max(0.).powi(180);
                    let glint = (wave * 0.8 + tile.seed * 0.64 - 1.07).max(0.) * 4. + shine;
                    let foam = tile.foam * (tile.seed + wave * 0.2 - 0.36).max(0.) * 3.;
                    let light = 0.77 + 0.38 * wave + tile.seed * 0.34;
                    let color = [
                        light + 23. * glint + 26. * foam,
                        light / (1. + tile.depth * 0.24) + 3. * glint + 3. * foam,
                        light * 0.85 + glint + foam,
                        (0.94 + 0.015 * tile.depth) * visible,
                    ];
                    emit(square(p, u, v), [color; 4]);
                    emit(
                        square(p - rot * Vec3::Y * THICKNESS, u, v),
                        [[0.32, 0.54, 0.78, 0.34 * visible]; 4],
                    );
                }
            }
            Self::Curtain(strips) => {
                for strip in strips {
                    let mut corners = strip.corners;
                    if let Some(tile) = &strip.lip {
                        let (center, rotation, _) = tile.pose(t);
                        for point in &mut corners[..2] {
                            let mut local = *point - tile.center;
                            local.y = 0.;
                            *point = center + rotation * local;
                        }
                    }
                    let progress = if strip.duration > 0. {
                        (1. + (t - strip.arrival) / strip.duration).clamp(0., 1.)
                    } else {
                        ((t - strip.arrival + 0.12) / 0.12).clamp(0., 1.)
                    };
                    corners[2] = corners[1].lerp(corners[2], progress);
                    corners[3] = corners[0].lerp(corners[3], progress);
                    let colors = std::array::from_fn(|j| {
                        let p = corners[j];
                        let phase = p.y * 2.7 + t * 8. + strip.seed * 50.;
                        let streak = 0.29 + strip.seed * 0.55 + 0.22 * phase.sin();
                        let flash = (phase.cos() - 0.84).max(0.) * 5.
                            + if strip.lip.is_some() && j < 2 {
                                0.58 + strip.seed * 0.7
                            } else {
                                0.
                            };
                        [
                            streak + 10. * flash,
                            streak + 2. * flash,
                            streak + flash,
                            if strip.end && j >= 2 { 0.015 } else { 0.94 },
                        ]
                    });
                    emit(corners, colors);
                }
            }
            Self::Mist(points) => {
                for p in points {
                    let normal = (eye - p.position).normalize_or_zero();
                    let right = Vec3::Y.cross(normal).normalize_or(Vec3::X);
                    let up = normal.cross(right);
                    let age = p.age / p.life;
                    let size = if p.mist {
                        1.5 + age * 3.1
                    } else {
                        0.14 + p.seed * 0.23
                    };
                    let alpha = if t < p.arrival {
                        0.
                    } else {
                        4. * age
                            * (1. - age)
                            * if p.mist {
                                if p.terminal { 0.53 } else { 0.23 }
                            } else {
                                0.94
                            }
                    };
                    emit(
                        square(p.position, right * size, up * size),
                        [[0.63, 0.87, 1.08, alpha]; 4],
                    );
                }
            }
        }
    }
}

#[derive(Component)]
pub struct Overlay(pub Option<Handle<Mesh>>);

#[derive(Resource)]
pub struct Maps {
    pub ripple: Handle<Image>,
    pub cascade: Handle<Image>,
    pub halo: Handle<Image>,
    pub cloth: Handle<Image>,
}
impl Maps {
    pub fn new(images: &mut Assets<Image>) -> Self {
        use bevy::asset::RenderAssetUsages;
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        let make = |pixel: fn(u32, u32) -> [u8; 4]| {
            let pixels = (0..64 * 64).flat_map(|i| pixel(i % 64, i / 64)).collect();
            Image::new(
                Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                pixels,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            )
        };
        let cloth = make(|x, y| {
            let warp = if (x / 4 + y / 4) % 2 == 0 { x } else { y };
            let thread = [175, 212, 246, 218][(warp % 4) as usize];
            let value = if x < 3 || y < 2 {
                110
            } else if x == 5 && y % 10 < 6 {
                255
            } else {
                thread
            };
            [value, value, value, 255]
        });
        let halo = make(|x, y| {
            let r = (Vec2::new(x as f32, y as f32) - Vec2::splat(31.5)).length() / 32.;
            [255, 255, 255, (255. * (1. - r).max(0.).powi(3)) as u8]
        });
        Self {
            cloth: images.add(cloth),
            halo: images.add(halo),
            ripple: images.add(make(|x, y| {
                let edge = x.min(y).min(63 - x).min(63 - y);
                match edge {
                    0 => [68, 210, 255, 255],
                    1..=2 => [50, 165, 221, 248],
                    3..=4 => [16, 84, 144, 210],
                    _ => [39, 151, 217, 242],
                }
            })),
            cascade: images.add({
                let mut image = make(|x, y| {
                    let streak = ((x * 43 + x / 3 * 23) % 37) as u8;
                    let froth = if x < 3 && y % 32 < 22 { 85 } else { 0 };
                    [
                        19 + streak + froth,
                        106 + streak + froth,
                        202 + streak,
                        174 + streak,
                    ]
                });
                image.sampler =
                    bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
                        address_mode_v: bevy::image::ImageAddressMode::Repeat,
                        ..default()
                    });
                image
            }),
        }
    }
}
impl Sheet {
    pub fn layers(self, maps: &Maps) -> [(Layer, Handle<Image>, AlphaMode); 3] {
        [
            (
                Layer::Surface(self.tiles),
                maps.ripple.clone(),
                AlphaMode::Blend,
            ),
            (
                Layer::Curtain(self.strips),
                maps.cascade.clone(),
                AlphaMode::Blend,
            ),
            (Layer::Mist(self.spray), maps.halo.clone(), AlphaMode::Blend),
        ]
    }
    pub fn from_grid(cells: &Grid, water: &Water) -> Self {
        let mut sheet = Self::default();
        for (&p, b) in cells {
            if liquid(b) {
                sheet.cell(cells, water, p);
            }
        }
        for &p in water.flows.keys() {
            if !cells.contains_key(&p) {
                sheet.cell(cells, water, p);
            }
        }
        sheet
    }
    pub fn spawn(
        self,
        commands: &mut Commands,
        parent: Entity,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        maps: &Maps,
        marker: impl Component + Clone,
    ) {
        for (layer, texture, alpha_mode) in self.layers(maps) {
            if layer.spawn_surface(commands, parent, meshes, &texture, marker.clone()) {
                continue;
            }
            let frame = layer.frame(0., Vec3::splat(100.));
            if frame.positions.is_empty() {
                continue;
            }
            commands.spawn((
                marker.clone(),
                ChildOf(parent),
                bevy::camera::visibility::NoFrustumCulling,
                Overlay(None),
                layer,
                Mesh3d(meshes.add(frame.into_mesh())),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color_texture: Some(texture),
                    alpha_mode,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })),
            ));
        }
    }
}
pub fn animate(
    time: Res<Time>,
    camera: Query<&Transform, With<Camera3d>>,
    poses: Query<&Transform>,
    layers: Query<(&mut Layer, &Mesh3d, &ChildOf, &Overlay)>,
    meshes: ResMut<Assets<Mesh>>,
    mut last: Local<f32>,
    wind: Res<crate::wind::Wind>,
) {
    update(
        time.elapsed_secs(),
        &mut last,
        camera,
        poses,
        layers,
        meshes,
        wind.0,
        9.81,
    )
}
pub fn update<F: bevy::ecs::query::QueryFilter>(
    t: f32,
    last: &mut f32,
    camera: Query<&Transform, F>,
    poses: Query<&Transform>,
    mut layers: Query<(&mut Layer, &Mesh3d, &ChildOf, &Overlay)>,
    mut meshes: ResMut<Assets<Mesh>>,
    wind_speed: f32,
    gravity_strength: f32,
) {
    if t - *last < 1. / 30. {
        return;
    }
    let _scope = crate::timing::scope("water.animate");
    let dt = (t - *last).min(0.15);
    *last = t;
    let Ok(camera) = camera.single() else { return };
    for (mut layer, mesh, parent, overlay) in &mut layers {
        let Ok(pose) = poses.get(parent.parent()) else {
            continue;
        };
        if let Layer::Mist(points) = &mut *layer {
            let local = pose.rotation.inverse();
            let wind =
                local * Vec3::new(-1., 0., 0.35).normalize() * wind_speed * crate::BLOCKS_PER_METRE;
            let gravity = local * Vec3::NEG_Y * gravity_strength * crate::BLOCKS_PER_METRE;
            for p in points {
                if t < p.arrival {
                    continue;
                }
                let step = if p.age == 0. {
                    p.life * p.seed + dt
                } else {
                    dt
                };
                p.advance(step, wind, gravity);
            }
        }
        let eye = pose
            .compute_affine()
            .inverse()
            .transform_point3(camera.translation);
        if let Some(mesh) = meshes.get_mut(&mesh.0) {
            // Scroll the streak texture down the sheet, including when the
            // flow has reached its destination. One repeat per vertical cell.
            if matches!(*layer, Layer::Curtain(_))
                && let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
            {
                let offset = (t * 1.35).fract();
                for quad in uvs.chunks_exact_mut(4) {
                    quad[0][1] = -offset;
                    quad[1][1] = -offset;
                    quad[2][1] = 1. - offset;
                    quad[3][1] = 1. - offset;
                }
            }
            // Topology is immutable. Update the unlit vertex buffers
            // in place, keeping all per-frame allocations out of the hot path.
            use bevy::mesh::VertexAttributeValues::{Float32x3, Float32x4};
            let (mut positions, mut colors) = (None, None);
            for (attr, values) in mesh.attributes_mut() {
                match values {
                    Float32x3(v) if attr.id == Mesh::ATTRIBUTE_POSITION.id => positions = Some(v),
                    Float32x4(v) if attr.id == Mesh::ATTRIBUTE_COLOR.id => colors = Some(v),
                    _ => {}
                }
            }
            let (Some(positions), Some(colors)) = (positions, colors) else {
                continue;
            };
            let mut i = 0;
            layer.quads(t, eye, |quad, rgba| {
                positions[i..i + 4].copy_from_slice(&quad.map(|p| p.to_array()));
                colors[i..i + 4].copy_from_slice(&rgba);
                i += 4;
            });
            if let Some(handle) = &overlay.0 {
                let copy = positions.clone();
                if let Some(lines) = meshes.get_mut(handle) {
                    lines.insert_attribute(Mesh::ATTRIBUTE_POSITION, copy);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_outlet_of_a_level_pool_drains() {
        let mut grid = Grid::new();
        for x in 0..5 {
            grid.insert(IVec3::X * x, BlockKind::Water.into());
            grid.insert(IVec3::new(x, -1, 0), BlockKind::Stone.into());
        }
        let mut w = Water::default();
        w.solve(&grid, |_| 1, |p| p.z == 0 && p.x >= 0, 0.);
        for x in 0..4 {
            assert_eq!(w.current(IVec3::X * x, 1.), Vec3::ZERO);
        }
        assert!(w.current(IVec3::X * 4, 1.).x > 0.);
    }

    #[test]
    fn partial_surface_moves_as_rigid_five_centimeter_squares() {
        let mut water = Water::default();
        water.flows.insert(
            IVec3::ZERO,
            Flow {
                level: 5,
                falling: false,
                owner: 1,
            },
        );
        let grid = Grid::from([(IVec3::ZERO, BlockKind::Water.into())]);
        let mut sheet = Sheet::default();
        sheet.cell(&grid, &water, IVec3::ZERO);
        assert_eq!(sheet.tiles.len(), 25);
        assert!(sheet.tiles.iter().all(|tile| tile.center.y == 0.));
        for tile in &sheet.tiles {
            let range = (0..60)
                .map(|i| tile.pose(i as f32 * 0.1).0.y)
                .fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
            assert!(range.1 - range.0 > 0.055, "shore tile barely moves");
        }
        let surface = Layer::Surface(sheet.tiles);
        let a = surface.frame(0., Vec3::Y);
        let b = surface.frame(0.7, Vec3::Y);
        assert_ne!(a.positions, b.positions);
        assert_eq!(b.indices.len(), 25 * 36);
        for tile in b.positions.chunks_exact(8) {
            for i in 0..4 {
                assert!(
                    (Vec3::from(tile[i]).distance(tile[i + 4].into()) - THICKNESS).abs() < 1e-5
                );
            }
        }
        for quad in b.positions.chunks_exact(4) {
            let [a, b, c, d] = [0, 1, 2, 3].map(|i| Vec3::from(quad[i]));
            assert!((a + c - b - d).length() < 1e-5);
            assert!((b - a).dot(d - a).abs() < 1e-5);
            for edge in [b - a, d - a] {
                assert!((edge.length() * BLOCK_CM as f32 - 5.).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn submersion_tracks_partial_surface_and_ignores_falling_spray() {
        let mut water = Water::default();
        let grid = Grid::from([(IVec3::ZERO, BlockKind::Water.into())]);
        water.flows.insert(
            IVec3::ZERO,
            Flow {
                level: 5,
                falling: false,
                owner: 1,
            },
        );
        assert!(depth(&grid, &water, Vec3::NEG_Y * 0.25, 0.) > 0.);
        assert_eq!(depth(&grid, &water, Vec3::Y * 0.25, 0.), 0.);
        assert_eq!(depth(&grid, &water, Vec3::X, 0.), 0.);
        water.flows.get_mut(&IVec3::ZERO).unwrap().falling = true;
        assert_eq!(depth(&grid, &water, Vec3::ZERO, 0.), 0.);
    }

    #[test]
    fn spray_drifts_falls_and_recycles() {
        let mut calm = Puff::new(Vec3::ZERO, 1, true);
        let mut storm = Puff::new(Vec3::ZERO, 1, true);
        calm.advance(0.5, Vec3::ZERO, Vec3::ZERO);
        storm.advance(0.5, Vec3::X * 8., Vec3::NEG_Y * 10.);
        assert!(storm.position.x > calm.position.x);
        assert!(storm.position.y < calm.position.y);
        storm.advance(storm.life - 0.4, Vec3::ZERO, Vec3::ZERO);
        assert!((storm.age - 0.1).abs() < 1e-4);
    }

    #[test]
    fn premeshed_waterfall_fades_only_at_the_final_row() {
        let world = crate::VoxelWorld::single(IVec3::ZERO, BlockKind::Water.into());

        let mut water = Water::default();
        water.solve(&world.blocks, |_| 1, |_| true, 5.);
        let mut sheet = Sheet::default();
        for &p in water.flows.keys() {
            sheet.cell(&world.blocks, &water, p);
        }
        assert_eq!(sheet.strips.iter().filter(|s| s.end).count(), 4 * TILES);
        let layer = Layer::Curtain(sheet.strips);
        let initial = layer.frame(0., Vec3::Z);
        assert!(initial.normals.iter().flatten().all(|n| n.is_finite()));
        let front = layer.frame(5.16, Vec3::Z);
        let active = front
            .positions
            .chunks_exact(4)
            .filter(|q| q[0][1] > q[3][1])
            .count();
        assert_eq!(active, 4 * TILES);
    }

    #[test]
    fn river_descends_across_six_cells_without_internal_curtains() {
        let water = Water::default();
        for dir in SIDES {
            let mut grid = Grid::new();
            let across = dir.cross(IVec3::Y);
            for i in -5..=6 {
                for j in -2..=2 {
                    let p = dir * i + across * j;
                    grid.insert(p, BlockKind::Water.into());
                    if i <= 0 {
                        grid.insert(p + IVec3::Y, BlockKind::Water.into());
                    }
                }
            }
            let mut sheet = Sheet::default();
            let mut last = 1.34;
            let n = dir.as_vec3();
            for i in -2..=3 {
                let p = dir * i + if i <= 0 { IVec3::Y } else { IVec3::ZERO };
                let patch = Patch::new(&grid, &water, p);
                let height = |t: f32| patch.sample(0.5 + n.x * t, 0.5 + n.z * t).0;
                assert!((height(-0.5) - last).abs() < 1e-5);
                assert!(height(0.5) < last && last - height(0.5) < 0.21);
                last = height(0.5);
                sheet.cell(&grid, &water, p);
            }
            assert!((last - 0.34).abs() < 1e-5);
            assert!(sheet.strips.is_empty());
            assert!(depth(&grid, &water, n * 0.6 + Vec3::Y * 0.44, 0.) > 0.2);
            assert_eq!(depth(&grid, &water, n * 0.4 + Vec3::Y * 1.35, 0.), 0.);
        }
    }

    #[test]
    fn shallow_water_over_a_solid_step_shares_the_seam() {
        let grid = Grid::from([
            (IVec3::Y, BlockKind::Water.into()),
            (IVec3::ZERO, BlockKind::Stone.into()),
            (IVec3::X, BlockKind::Water.into()),
        ]);
        let water = Water::default();
        let upper = Patch::new(&grid, &water, IVec3::Y);
        let lower = Patch::new(&grid, &water, IVec3::X);
        assert_eq!(upper.sample(1., 0.5).0, lower.sample(0., 0.5).0);
        assert!(!upper.shore[0] && !lower.shore[1]);
    }

    #[test]
    fn stacked_partial_cells_close_the_lip_without_internal_faces() {
        let mut water = Water::default();
        let mut grid = Grid::new();
        for p in [IVec3::ZERO, IVec3::Y] {
            grid.insert(p, BlockKind::Water.into());
            water.flows.insert(
                p,
                Flow {
                    level: 9,
                    falling: false,
                    owner: 1,
                },
            );
        }
        let mut lower = Sheet::default();
        let mut upper = Sheet::default();
        lower.cell(&grid, &water, IVec3::ZERO);
        upper.cell(&grid, &water, IVec3::Y);
        assert!(lower.tiles.is_empty());
        assert_eq!(lower.strips.len(), 4 * TILES);
        for (a, b) in lower.strips.iter().zip(&upper.strips) {
            assert_eq!(a.corners[0], b.corners[3]);
            assert_eq!(a.corners[1], b.corners[2]);
            assert!((b.corners[0].y - 1.4).abs() < 1e-5);
        }
    }

    #[test]
    fn cliff_rolls_into_curtain_and_emits_inside_each_falling_cell() {
        let mut water = Water::default();
        let mut grid = Grid::new();
        for x in -1..=1 {
            for z in -2..=0 {
                grid.insert(IVec3::new(x, 0, z), BlockKind::Water.into());
            }
            for y in -4..0 {
                let p = IVec3::new(x, y, 0);
                grid.insert(p, BlockKind::Foam.into());
                water.flows.insert(
                    p,
                    Flow {
                        level: 30,
                        falling: true,
                        owner: 1,
                    },
                );
            }
        }
        let lip = Patch::new(&grid, &water, IVec3::ZERO);
        assert!(lip.sample(0.5, 0.).0 > lip.sample(0.5, 1.).0 + 0.3);
        assert!(lip.sample(0.5, 0.).0 < 0.4);
        for y in -3..0 {
            let mut sheet = Sheet::default();
            sheet.cell(&grid, &water, IVec3::Y * y);
            assert!(sheet.spray.len() >= 2);
            let d = (sheet.spray[0].position - sheet.spray[1].position).abs();
            assert!(d.min_element() > 0.);
        }
    }

    #[test]
    fn mist_is_batched_at_fall_ends_and_faces_the_camera() {
        let p = Puff::new(Vec3::ZERO, 1, true);
        let center = p.position;
        let layer = Layer::Mist(vec![p]);
        let first = layer.frame(0., center + Vec3::Z);
        let second = layer.frame(0.35, center + Vec3::X);
        assert!(!first.positions.is_empty());
        assert_eq!(first.indices, second.indices);
        assert_ne!(first.positions, second.positions);
        assert!(second.normals.iter().all(|n| n[0] > 0.99));
    }

    #[test]
    fn falling_curtain_has_shared_seams_and_only_exposed_edges_recede() {
        let mut grid = Grid::new();
        let mut water = Water::default();
        for x in 0..2 {
            for y in -1..=0 {
                let p = IVec3::new(x, y, 0);
                grid.insert(p, BlockKind::Foam.into());
                water.flows.insert(
                    p,
                    Flow {
                        level: (15 + y + x) as u8,
                        falling: true,
                        owner: 1,
                    },
                );
            }
            grid.insert(IVec3::new(x, 1, 0), BlockKind::Water.into());
        }
        let mut sheet = Sheet::default();
        for &p in water.flows.keys() {
            sheet.cell(&grid, &water, p);
        }
        assert_eq!(sheet.strips.len(), 12 * TILES);
        assert_eq!(sheet.spray.iter().filter(|p| p.terminal).count(), 2 * 36);
        let left = IVec3::Z + IVec3::X;
        let right = IVec3::Z - IVec3::X;
        let shared = corner(&grid, &water, IVec3::ZERO, left, false);
        assert_eq!(shared.x, 0.5);
        assert_eq!(shared, corner(&grid, &water, IVec3::X, right, false));
        assert_eq!(shared, corner(&grid, &water, IVec3::NEG_Y, left, true));
        assert_eq!(corner(&grid, &water, IVec3::ZERO, right, true).x, -0.5);
        let outside = corner(&grid, &water, IVec3::ZERO, right, false);
        assert!((outside.x + 0.5_f32.sqrt() * 0.5).abs() < 1e-5);
        assert!(outside.z < 0.5);
    }
}
