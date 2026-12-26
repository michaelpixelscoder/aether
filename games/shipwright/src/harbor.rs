//! Harbor generation and rendering. The editable body lives in local coordinates.
//! The dense grid is a scratch buffer for generation and baked lighting.
use super::{BlockKind, Body, Selection, VoxelWorld};
use super::{DebugState, OrbitCamera, SurfaceBatch, terrain::Tile};
use Cell::*;
use aether_voxels::detail::Detail;
use bevy::prelude::*;

pub(super) use aether_voxels::harbor::*;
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
                center: world(Vec3::new(68., 6., 0.)),
                radius: 536.,
                target_radius: 536.,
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

pub(super) fn body() -> Body {
    let _time = aether_sandbox::profile::scope("scene.generate");
    let (world, layout) = island();
    use aether_sandbox::machines::*;
    let mut tree = super::hierarchy::Tree::from(layout);
    for (name, blocks, pos) in [
        ("Pier rover", rover(), ROAD),
        ("Lake launch", launch(), LAKE),
    ] {
        tree.select(0);
        tree.attach(
            name,
            super::rig::Part {
                dynamic: true,
                voxels: blocks.into_iter().collect(),
                pose: Transform::from_translation(pos),
                ..default()
            },
            false,
        );
    }
    tree.select(0);
    Body {
        world,
        editor: super::EditorState {
            tree,
            material: BlockKind::Grass,
            ..default()
        },
        palette: &PALETTE,
    }
}
// Bake the fixed afternoon light into the static island. Two nearby rays
// give penumbra at canopy edges without a large dynamic shadow map.
trait Lighting {
    fn exposure(&self, p: IVec3, n: IVec3) -> f32;
}
impl Lighting for Island {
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
    #[cfg(test)]
    liquid: super::water::render::Sheet,
    lights: SurfaceBatch,
    frames: SurfaceBatch,
    sprays: SurfaceBatch,
    leaves: SurfaceBatch,
}
trait IslandRender {
    fn bake(
        &self,
        world: &VoxelWorld,
        debug: DebugState,
        caps: &super::terrain::Caps,
        indices: impl Iterator<Item = usize>,
    ) -> Layers;
    fn from_world(world: &VoxelWorld) -> Self;
    #[cfg(test)]
    fn mesh(&self, world: &VoxelWorld, debug: DebugState, water: &super::water::Water) -> Layers;
}
impl IslandRender for Island {
    fn from_world(world: &VoxelWorld) -> Self {
        let mut map = Self::empty();
        for (&p, b) in &world.blocks {
            let Some(index) = PALETTE.iter().position(|&kind| kind == b.kind) else {
                continue;
            };
            let k = CELLS[index];
            map.put(p.x, p.y, p.z, k);
        }
        map
    }
    #[cfg(test)]
    fn mesh(&self, world: &VoxelWorld, debug: DebugState, water: &super::water::Water) -> Layers {
        let caps = super::terrain::Caps::new(&world.blocks);
        let mut layers = self.bake(world, debug, &caps, 0..self.cells.len());
        if !debug.topology {
            layers.liquid = super::water::render::Sheet::from_grid(&world.blocks, water);
        }
        layers
    }
    fn bake(
        &self,
        world: &VoxelWorld,
        debug: DebugState,
        caps: &super::terrain::Caps,
        indices: impl Iterator<Item = usize>,
    ) -> Layers {
        let mut layers = Layers::default();
        let frames = &mut layers.frames;
        for index in indices {
            let k = self.cells[index];
            if k == Air || (k == Plank && !debug.topology) {
                continue;
            }
            let p = position(index);
            if matches!(k, Water | Foam) && !debug.topology {
                continue;
            }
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
                let neighbor = self.get(p + n);
                // Transparent water needs an opaque riverbed and banks behind it.
                if !matches!(neighbor, Air | Flower | Leaf)
                    && (debug.topology || !matches!(neighbor, Water | Foam))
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
    aether_voxels::harbor::moorings(&ship.blocks, ship_pose, island_pose)
        .into_iter()
        .map(|(a, b)| super::rig::Part::line(a, b, 32, 3.))
        .collect()
}

#[derive(Component)]
pub(super) struct IslandMesh;

// Columns span the island height so depth, tree cover and falls never need
// vertical seam stitching. Horizontal samples always use the full dense cache.
const WIDTH: i32 = 32;
#[derive(Component, Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Chunk {
    Terrain(IVec2),
    Liquid(IVec2),
    Details,
}
fn column(p: IVec3) -> IVec2 {
    (p - MIN).xz().div_euclid(IVec2::splat(WIDTH))
}
fn indices(c: IVec2) -> impl Iterator<Item = usize> {
    let a = c * WIDTH;
    let b = (a + WIDTH).min(SIZE.xz());
    (0..SIZE.y).flat_map(move |y| {
        (a.y..b.y).flat_map(move |z| {
            let row = SIZE.x * (z + SIZE.z * y);
            (row + a.x) as usize..(row + b.x) as usize
        })
    })
}
type Dirty = std::collections::HashSet<Chunk>;
fn invalidate(set: &mut Dirty, p: IVec3, terrain: bool) {
    // Surface corners read a neighboring patch and two more upstream cells.
    // Solid occluders cast two 28-step rays towards +X and +Z.
    let (lo, hi) = if terrain {
        (IVec3::new(26, 0, 15), 1)
    } else {
        (IVec3::splat(3), 3)
    };
    let a = column((p - lo).max(MIN));
    let b = column((p + IVec3::splat(hi)).min(MIN + SIZE - IVec3::ONE));
    for x in a.x..=b.x {
        for z in a.y..=b.y {
            let c = IVec2::new(x, z);
            set.insert(if terrain {
                Chunk::Terrain(c)
            } else {
                Chunk::Liquid(c)
            });
        }
    }
}
#[derive(Default)]
pub(super) struct Cache {
    grid: Option<Island>,
    caps: super::terrain::Caps,
    trunks: aether_sandbox::grid::Cells,
    details: aether_sandbox::grid::Cells,
    modeled: std::collections::HashSet<IVec3>,
    flows: std::collections::HashMap<IVec3, (aether_voxels::water::Flow, f32)>,
}
pub(super) fn load(
    mut commands: Commands,
    scenes: Res<Scenes>,
    selection: Res<Selection>,
    mut bodies: Query<(&mut Body, &Transform)>,
    previous: Query<(Entity, &Chunk), With<IslandMesh>>,
    mut cache: Local<Cache>,
    debug: Res<DebugState>,
    water: Res<super::water::Water>,
    mut revision: Local<Option<(u64, u64, bool, bool, bool)>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    maps: Res<super::fittings::Maps>,
    mut moored: Local<bool>,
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
    // Seed ordinary editable ropes once. Rebuilding the hull must not
    // restore released ends or reset the line length after a transform.
    if !*moored {
        let tree = &mut island_body.editor.tree;
        for (i, part) in moorings(ship, ship_pose, island_pose)
            .into_iter()
            .enumerate()
        {
            let id = tree.add(
                0,
                if i == 0 {
                    "Bow mooring"
                } else {
                    "Stern mooring"
                },
                false,
            );
            let a = part.pose.transform_point(part.graph.nodes[0].position);
            let b = part
                .pose
                .transform_point(part.graph.nodes.last().unwrap().position);
            let rail = ship_pose.rotation.inverse()
                * (island_pose.transform_point(b) - ship_pose.translation);
            tree.nodes[id].part = Some(Box::new(part));
            tree.bind(
                id,
                0,
                Some(super::rig::Pin {
                    body: selection.island,
                    target: None,
                    point: a,
                }),
            );
            tree.bind(
                id,
                1,
                Some(super::rig::Pin {
                    body: selection.ship,
                    target: None,
                    point: rail,
                }),
            );
        }
        *moored = true;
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
    let cache = &mut *cache;
    let edits = island_body.editor.tree.edits.as_ref().filter(|(rev, _)| {
        *rev == island.revision
            && cache.grid.is_some()
            && old.is_some_and(|(_, i, a, b, c)| {
                i + 1 == *rev && (a, b, c) == (current.2, current.3, current.4)
            })
    });
    let _scope = aether_sandbox::profile::scope(if edits.is_some() {
        "mesh.chunks"
    } else {
        "mesh.island"
    });
    let detail = |b: &aether_voxels::Block| {
        matches!(b.kind, BlockKind::WoodenPlank | BlockKind::Lantern) || !PALETTE.contains(&b.kind)
    };
    let adjacent = |p: IVec3| {
        (-1..=1).flat_map(move |x| {
            (-1..=1).flat_map(move |y| (-1..=1).map(move |z| p + IVec3::new(x, y, z)))
        })
    };
    let mut dirty = Dirty::new();
    if let Some((_, changes)) = edits {
        let mut trunks = false;
        for change in changes {
            let p = change.pos;
            let block = island.blocks.get(&p);
            let k = block
                .and_then(|b| PALETTE.iter().position(|&kind| kind == b.kind))
                .map_or(Air, |i| CELLS[i]);
            cache.grid.as_mut().unwrap().put(p.x, p.y, p.z, k);
            if adjacent(p).any(|q| {
                island
                    .blocks
                    .get(&q)
                    .is_some_and(|b| b.kind == BlockKind::WoodenPlank)
            }) {
                dirty.insert(Chunk::Details);
            }
            cache.details.remove(&p);
            cache.trunks.remove(&p);
            if let Some(&b) = block {
                if detail(&b) {
                    cache.details.insert(p, b);
                }
                if b.kind == BlockKind::Trunk {
                    cache.trunks.insert(p, b);
                }
            }
            if adjacent(p).any(|q| {
                water.flows.contains_key(&q)
                    || island.blocks.get(&q).is_some_and(super::water::liquid)
            }) || [change.before, change.after]
                .into_iter()
                .flatten()
                .any(|(b, _)| super::water::liquid(&b))
            {
                invalidate(&mut dirty, p, false);
            }
            for (b, _) in [change.before, change.after].into_iter().flatten() {
                if debug.topology || !super::water::liquid(&b) {
                    invalidate(&mut dirty, p, true);
                }
                if detail(&b) {
                    dirty.insert(Chunk::Details);
                }
                trunks |= b.kind == BlockKind::Trunk;
            }
        }
        if trunks {
            cache.caps = super::terrain::Caps::new(&cache.trunks);
            // End grain may span arbitrarily many connected trunk cells.
            for (&p, b) in &cache.trunks {
                if b.kind == BlockKind::Trunk {
                    dirty.insert(Chunk::Terrain(column(p)));
                }
            }
        }
    } else {
        cache.grid = Some(Island::from_world(island));
        cache.details.clear();
        cache.trunks.clear();
        for (&p, &b) in &island.blocks {
            if detail(&b) {
                cache.details.insert(p, b);
            }
            if b.kind == BlockKind::Trunk {
                cache.trunks.insert(p, b);
            }
        }
        cache.caps = super::terrain::Caps::new(&cache.trunks);
        dirty.insert(Chunk::Details);
        let last = column(MIN + SIZE - IVec3::ONE);
        for x in 0..=last.x {
            for z in 0..=last.y {
                dirty.insert(Chunk::Terrain(IVec2::new(x, z)));
            }
        }
    }
    let mut devices = vec![];
    if dirty.contains(&Chunk::Details) {
        devices = aether_sandbox::machines::detect(&cache.details);
        let modeled = devices
            .iter()
            .flat_map(|m| m.cells())
            .collect::<std::collections::HashSet<_>>();
        let old = std::mem::replace(&mut cache.modeled, modeled);
        for &p in old.union(&cache.modeled) {
            let k = if cache.modeled.contains(&p) {
                Air
            } else {
                island
                    .blocks
                    .get(&p)
                    .and_then(|b| PALETTE.iter().position(|&k| k == b.kind))
                    .map_or(Air, |i| CELLS[i])
            };
            cache.grid.as_mut().unwrap().put(p.x, p.y, p.z, k);
            if old.contains(&p) != cache.modeled.contains(&p) {
                invalidate(&mut dirty, p, true);
            }
        }
    }
    // A blocked stream may change far downstream. Compare solver output, not
    // just the brush footprint, including removed cells and new arrival times.
    let flows: std::collections::HashMap<_, _> = water
        .flows
        .iter()
        .map(|(&p, &f)| (p, (f, water.arrival[&p])))
        .collect();
    if edits.is_some() {
        for &p in flows.keys().chain(cache.flows.keys()) {
            if flows.get(&p) != cache.flows.get(&p) {
                invalidate(&mut dirty, p, false);
            }
        }
    }
    cache.flows = flows;
    for (id, chunk) in &previous {
        if edits.is_none() || dirty.contains(chunk) {
            commands.entity(id).despawn();
        }
    }
    if !debug.topology {
        let _water = aether_sandbox::profile::scope("mesh.water");
        let mut sheets = std::collections::HashMap::<_, super::water::render::Sheet>::new();
        for &p in water.sources.iter().chain(water.flows.keys()) {
            let chunk = Chunk::Liquid(column(p));
            if edits.is_none() || dirty.contains(&chunk) {
                sheets
                    .entry(chunk)
                    .or_default()
                    .cell(&island.blocks, &water, p);
            }
        }
        for (chunk, sheet) in sheets {
            super::water::render::spawn(
                chunk,
                sheet,
                &mut commands,
                selection.island,
                &mut meshes,
                &mut materials,
                &maps,
                debug.wireframe,
            );
        }
    }
    for chunk in dirty {
        if matches!(chunk, Chunk::Liquid(_)) {
            continue;
        }
        let (layers, boards) = if let Chunk::Terrain(c) = chunk {
            let _scope = aether_sandbox::profile::scope("mesh.terrain");
            (
                cache
                    .grid
                    .as_ref()
                    .unwrap()
                    .bake(island, *debug, &cache.caps, indices(c)),
                default(),
            )
        } else {
            // Keep terrain baking separate from installed machine models and imported materials.
            let mut details = cache.details.clone();
            if details.values().any(|b| !PALETTE.contains(&b.kind)) {
                let parent = commands
                    .spawn((
                        Scenery,
                        IslandMesh,
                        Chunk::Details,
                        ChildOf(selection.island),
                        Visibility::Inherited,
                        Transform::IDENTITY,
                    ))
                    .id();
                aether_sandbox::models::spawn(
                    &mut commands,
                    parent,
                    &mut details,
                    &devices,
                    &mut meshes,
                    &mut materials,
                );
                let other = details
                    .extract_if(|_, b| !PALETTE.contains(&b.kind))
                    .collect();
                super::spawn_blocks(
                    &mut commands,
                    parent,
                    &other,
                    *debug,
                    &mut meshes,
                    &mut materials,
                    &assets,
                    &maps,
                );
            }
            // Board edges depend on their solid neighbors even across columns.
            for (&p, b) in &cache.details {
                if b.kind != BlockKind::WoodenPlank {
                    continue;
                }
                for q in adjacent(p) {
                    if let Some(&neighbor) = island.blocks.get(&q)
                        && PALETTE.contains(&neighbor.kind)
                        && !cache.modeled.contains(&q)
                    {
                        details.insert(q, neighbor);
                    }
                }
            }
            (
                Layers::default(),
                if debug.topology {
                    default()
                } else {
                    super::board_surfaces(&details, BlockKind::WoodenPlank, super::WOOD)
                },
            )
        };
        use aether_voxels::wind::Bend;
        let sprays = Bend::tips(&layers.sprays, 0.28);
        let leaves = Bend::canopy(&layers.leaves, 0.13);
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
                    chunk,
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
                chunk,
                ChildOf(selection.island),
            ));
            if let Some(b) = breeze {
                entity.insert(b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dirty_columns_cover_seams_and_baked_shadows() {
        let p = MIN + IVec3::new(64, 130, 64);
        let mut dirty = Dirty::new();
        invalidate(&mut dirty, p, true);
        for d in [
            IVec3::ZERO,
            IVec3::NEG_X,
            IVec3::NEG_Z,
            IVec3::new(-26, -28, -15),
        ] {
            assert!(dirty.contains(&Chunk::Terrain(column(p + d))));
        }
        assert_eq!(dirty.len(), 4);
        invalidate(&mut dirty, p, false);
        assert!(dirty.contains(&Chunk::Liquid(column(p - IVec3::X * 3))));
        assert!(!dirty.contains(&Chunk::Liquid(column(p + IVec3::X * 64))));
        let edge = column(MIN + SIZE - IVec3::ONE);
        assert!(
            indices(edge)
                .all(|i| i < SIZE.element_product() as usize && column(position(i)) == edge)
        );
    }
    #[test]
    fn isolated_harbor_stone_samples_the_rock_tile_on_every_face() {
        let world = VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into());
        let layers = Island::from_world(&world).mesh(&world, default(), &default());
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
        ship.blocks.remove(&IVec3::new(-16, 22, -18)).unwrap();
        let changed = make(&ship);
        assert_ne!(initial[0].pose, changed[0].pose);
        assert_eq!(initial[1].pose, changed[1].pose);
        ship.blocks.clear();
        assert!(make(&ship).is_empty());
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
            8 * m.cells.iter().filter(|&&k| k != Air).count()
        );
        let reconstructed = Island::from_world(&body.world);
        for (i, &k) in m.cells.iter().enumerate().filter(|(_, k)| **k != Air) {
            assert_eq!(reconstructed.get(position(i) * 2), k);
            assert_eq!(reconstructed.get(position(i) * 2 + IVec3::ONE), k);
        }
        let layers = reconstructed.mesh(&body.world, default(), &default());
        for b in [
            layers.lights,
            layers.atlas,
            layers.plaster,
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
        assert!(water.flows.iter().any(|(p, f)| p.z > FALL * 2 && f.falling));
        for z in SPRING..FALL {
            if water_level(z + 1) < water_level(z) {
                for x in stream(z) - BANK..=stream(z) + BANK {
                    assert_eq!(m.get(IVec3::new(x, water_level(z) - 2, z)), Water);
                }
            }
        }
        let leaks: Vec<_> = water
            .flows
            .keys()
            .filter(|p| {
                p.z >= SPRING * 2
                    && p.z < 0
                    && (p.x.div_euclid(2) - stream(p.z.div_euclid(2))).abs() > BANK
            })
            .collect();
        assert!(
            leaks.is_empty(),
            "water outside the stepped channel: {:?}",
            &leaks[..leaks.len().min(12)]
        );
    }
}
