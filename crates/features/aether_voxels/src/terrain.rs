//! Face rules for the shared three-by-three terrain atlas and iron trim.
use super::{Block, BlockKind, GrainAxis};
mod organic;
use crate::surface::{SurfaceBatch, pin};
use BlockKind::*;
use bevy::prelude::*;
pub use organic::Caps;
use std::collections::HashMap;

#[derive(Default)]
pub struct Terrain {
    pub faces: SurfaceBatch,
    pub foliage: SurfaceBatch,
    pub skin: SurfaceBatch,
    pub vegetation: SurfaceBatch,
    pub plates: SurfaceBatch,
    pub iron: SurfaceBatch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tile {
    Rock,
    Soil,
    Leaves,
    Ashlar,
    Brick,
    Roots,
    Bark,
    Twigs,
    Rings,
}

impl Tile {
    fn select(block: Block, n: IVec3, covered: bool) -> Option<Self> {
        Some(match block.kind {
            Stone => Self::Rock,
            Dirt | Path => Self::Soil,
            Oak | Bush | Fir | Leaf => Self::Leaves,
            Grass if n == IVec3::Y => Self::Leaves,
            Grass if n == IVec3::NEG_Y || covered => Self::Soil,
            Grass => Self::Roots,
            StoneWall | ReinforcedStone => Self::Ashlar,
            BrickWall | Roof => Self::Brick,
            Trunk | Branch if block.axis.unit().dot(n) != 0 => Self::Rings,
            Trunk => Self::Bark,
            Branch => Self::Twigs,
            _ => return None,
        })
    }

    pub fn uv(self, p: IVec3, u: IVec3, v: IVec3) -> [f32; 4] {
        let col = self as usize % 3;
        let row = self as usize / 3;
        // The atlas compiler pads every 384px tile by 16px. Natural
        // surfaces have periodic edges, masonry uses mirrored courses.
        let (w, h) = match self {
            Self::Rings => (1, 1),
            Self::Roots => (2, 1),
            Self::Bark | Self::Twigs => (2, 3),
            Self::Brick | Self::Ashlar => (2, 2),
            _ => (3, 3),
        };
        let interval = |cell: i32, length: i32, index: usize| {
            let i = cell.rem_euclid(length);
            let start = (index as f32 * 384. + 16.) / 1152.;
            let unit = (352. / 1152.) / length as f32;
            let (a, b) = if row != 0 && cell.div_euclid(length).rem_euclid(2) == 1 && length > 1 {
                (length - i, length - i - 1)
            } else {
                (i, i + 1)
            };
            [start + a as f32 * unit, start + b as f32 * unit]
        };
        let [a, b] = interval(p.dot(u), w, col);
        let [c, d] = interval(p.dot(v), h, row);
        [a, c, b, d]
    }
}

pub fn build(blocks: &HashMap<IVec3, Block>) -> Terrain {
    surfaces(blocks, true)
}
/// Use the same oriented atlas faces without subdividing distant terrain.
pub fn surfaces(blocks: &HashMap<IVec3, Block>, displace: bool) -> Terrain {
    let mut out = Terrain::default();
    let mut skin = organic::Skin::default();
    let caps = organic::Caps::new(blocks);
    for (&cell, &block) in blocks {
        if matches!(block.kind, WoodenPlank | Glass) {
            continue;
        }
        let solid = |p| blocks.get(&p).is_some_and(|b| !crate::water::liquid(b));
        let covered = solid(cell + IVec3::Y);
        for n in IVec3::AXES.into_iter().flat_map(|a| [a, -a]) {
            if solid(cell + n) {
                continue;
            }
            let center = cell.as_vec3() + n.as_vec3() * 0.5;
            if block.kind == Iron {
                plate(&mut out, blocks, cell, n, center);
                continue;
            }
            if let Some(tile) = Tile::select(block, n, covered) {
                let v = match tile {
                    Tile::Bark | Tile::Twigs => -block.axis.unit(),
                    _ if n.y != 0 => IVec3::Z,
                    _ => IVec3::NEG_Y,
                };
                let u = v.cross(n);
                let uv = if tile == Tile::Rings {
                    caps.uv(cell, u, v)
                } else {
                    tile.uv(cell, u, v)
                };
                let color = match tile {
                    Tile::Rings => [0.76, 0.64, 0.54, 1.],
                    Tile::Soil | Tile::Roots => [0.82, 0.86, 0.86, 1.],
                    _ => [1.; 4],
                };
                if displace && organic::natural(block) {
                    skin.face(blocks, cell, u, v, tile, uv, color);
                    continue;
                }
                let (batch, color) = match block.kind {
                    Path => (&mut out.faces, [1.45, 1.26, 1.05, 1.]),
                    Oak | Bush | Fir | Leaf => (
                        &mut out.foliage,
                        match block.kind {
                            Fir => [0.21, 0.65, 0.85, 1.],
                            Bush => [0.58, 0.85, 0.4, 1.],
                            _ => [1.23, 1.13, 0.46, 1.],
                        },
                    ),
                    _ => (&mut out.faces, color),
                };
                batch.quad(
                    center - (u + v).as_vec3() * 0.5,
                    u.as_vec3(),
                    v.as_vec3(),
                    uv,
                    color,
                );
            }
            if matches!(block.kind, ReinforcedStone | ReinforcedWood) {
                let axis = block.axis.unit();
                if n.dot(axis) == 0 {
                    straps(&mut out.iron, blocks, cell, axis, n, center);
                }
            }
        }
    }
    (out.skin, out.vegetation) = skin.finish(blocks);
    out
}

/// A continuous forged sheet with a raised return and bolts on its perimeter.
/// Interior mesh boundaries never receive trim.
fn plate(out: &mut Terrain, body: &HashMap<IVec3, Block>, cell: IVec3, n: IVec3, center: Vec3) {
    let axis = body[&cell].axis.unit();
    let v = if axis.dot(n) == 0 {
        -axis
    } else {
        IVec3::AXES[(body[&cell].axis as usize + 1) % 3]
    };
    let u = v.cross(n);
    let edges = crate::surface::face_edges(body, cell, n, u, v)
        .map(|e| e != crate::surface::Edge::Connected);
    let interval = |s: i32| {
        let k = s.rem_euclid(3);
        let (a, b) = if s.div_euclid(3) % 2 == 0 {
            (k, k + 1)
        } else {
            (3 - k, 2 - k)
        };
        [0.02 + a as f32 * 0.32, 0.02 + b as f32 * 0.32]
    };
    let [a, b] = interval(cell.dot(u));
    let [c, d] = interval(cell.dot(v));
    let (u, v, n) = (u.as_vec3(), v.as_vec3(), n.as_vec3());
    let p = center - (u + v) * 0.5;
    out.plates
        .quad(p, u, v, [a, c, b, d], [1.35, 1.35, 1.35, 1.]);
    let p = p + n * 0.012;
    for (i, (start, along, inward)) in [
        (p + v, -v, u),
        (p + u, v, -u),
        (p, u, v),
        (p + u + v, -u, -v),
    ]
    .into_iter()
    .enumerate()
    {
        if !edges[i] {
            continue;
        }
        let (lo, hi) = if i < 2 {
            (0., 0.)
        } else {
            (
                if edges[0] { 0.098 } else { 0. },
                if edges[1] { 0.098 } else { 0. },
            )
        };
        let start = if i == 3 {
            start + along * hi
        } else {
            start + along * lo
        };
        for (off, width, value) in [
            (0., 0.018, 0.08),
            (0.018, 0.058, 0.43),
            (0.076, 0.022, 0.065),
        ] {
            out.iron.quad(
                start + inward * off,
                along * (1. - lo - hi),
                inward * width,
                [0., 0., 1., 1.],
                [value * 0.87, value, value * 1.1, 1.],
            );
        }
        pin(
            &mut out.iron,
            start + along * ((1. - lo - hi) * 0.5) + inward * 0.174,
            along,
            inward,
        );
    }
}

/// End straps wrap around the four long faces. Interior ties repeat every
/// three cells, with one continuous band across neighboring parallel boards.
fn straps(
    batch: &mut SurfaceBatch,
    blocks: &HashMap<IVec3, Block>,
    cell: IVec3,
    axis: IVec3,
    n: IVec3,
    center: Vec3,
) {
    let u = axis.as_vec3();
    let v = n.cross(axis).as_vec3();
    let start = blocks.get(&(cell - axis)) != blocks.get(&cell);
    let end = blocks.get(&(cell + axis)) != blocks.get(&cell);
    for (enabled, offset) in [
        (start, -0.32),
        (end, 0.32),
        (!start && !end && cell.dot(axis).rem_euclid(3) == 0, 0.),
    ] {
        if !enabled {
            continue;
        }
        let at = center + u * offset + n.as_vec3() * 0.024;
        for (x, w, tint) in [
            (-0.104, 0.022, 0.065),
            (-0.082, 0.164, 0.235),
            (0.082, 0.022, 0.105),
        ] {
            batch.quad(
                at + u * x - v * 0.5,
                u * w,
                v,
                [0., 0., 1., 1.],
                [tint * 0.81, tint * 0.94, tint * 1.12, 1.],
            );
        }
        for y in [-0.31, 0.31] {
            pin(batch, at + v * y, u, v);
        }
    }
}

pub fn samples() -> HashMap<IVec3, Block> {
    let mut blocks = HashMap::new();
    for (i, kind) in [
        Stone,
        Dirt,
        Grass,
        Iron,
        StoneWall,
        BrickWall,
        ReinforcedStone,
        ReinforcedWood,
        Trunk,
        Trunk,
        Trunk,
        Branch,
    ]
    .into_iter()
    .enumerate()
    {
        let x = (i as i32 % 4) * 4 - 6;
        let y = if i < 4 {
            7
        } else if i < 8 {
            4
        } else {
            0
        };
        let axis = match i {
            8 | 9 => GrainAxis::Z,
            10 => GrainAxis::Y,
            _ => GrainAxis::X,
        };
        let width = if i == 8 { 2 } else { 3 };
        let height = if i == 9 || i == 10 { 3 } else { 2 };
        for dx in 0..width {
            for dy in 0..height {
                let kind = if kind == Grass && dy == 0 { Dirt } else { kind };
                blocks.insert(IVec3::new(x + dx - 1, y + dy, 0), Block { kind, axis });
            }
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grass_has_a_canopy_roots_and_dirt_only_under_cover() {
        let grass = Block::from(Grass);
        assert_eq!(Tile::select(grass, IVec3::Y, false), Some(Tile::Leaves));
        assert_eq!(Tile::select(grass, IVec3::NEG_Y, false), Some(Tile::Soil));
        for n in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            assert_eq!(Tile::select(grass, n, false), Some(Tile::Roots));
            assert_eq!(Tile::select(grass, n, true), Some(Tile::Soil));
        }
    }

    #[test]
    fn bark_follows_each_axis_and_caps_only_the_cut_ends() {
        for kind in [Trunk, Branch] {
            for axis in [GrainAxis::X, GrainAxis::Y, GrainAxis::Z] {
                let block = Block { kind, axis };
                let surfaces = build(&HashMap::from([(IVec3::ZERO, block)]));
                assert!(!surfaces.skin.positions.is_empty());
                for n in IVec3::AXES.into_iter().flat_map(|a| [a, -a]) {
                    let expected = if n.dot(axis.unit()) != 0 {
                        Tile::Rings
                    } else if kind == Trunk {
                        Tile::Bark
                    } else {
                        Tile::Twigs
                    };
                    assert_eq!(Tile::select(block, n, false), Some(expected));
                }
            }
        }
    }

    #[test]
    fn iron_trims_only_the_outer_perimeter() {
        let b = Block::from(Iron);
        let one = build(&HashMap::from([(IVec3::ZERO, b)]));
        let two = build(&HashMap::from([(IVec3::ZERO, b), (IVec3::X, b)]));
        assert_eq!(one.plates.positions.len(), 6 * 4);
        assert_eq!(two.plates.positions.len(), 10 * 4);
        // 24 exposed face edges become 32 when the plate doubles in length.
        assert!(!one.iron.indices.is_empty());
        assert_eq!(3 * two.iron.indices.len(), 4 * one.iron.indices.len());
        let mixed = build(&HashMap::from([(IVec3::ZERO, Stone.into()), (IVec3::X, b)]));
        let contact = mixed.skin.positions.iter().filter(|p| p[0] > 0.42);
        assert_eq!(contact.clone().count(), 4 * 7);
        assert!(contact.into_iter().all(|p| p[0] == 0.5));
    }

    #[test]
    fn reinforcement_wraps_exposed_faces_only() {
        for kind in [ReinforcedWood, ReinforcedStone] {
            let b = Block::from(kind);
            let one = build(&HashMap::from([(IVec3::ZERO, b)]));
            let two = build(&HashMap::from([(IVec3::ZERO, b), (IVec3::X, b)]));
            assert!(!one.iron.indices.is_empty());
            assert_eq!(one.iron.indices.len(), two.iron.indices.len());
            assert!(two.iron.positions.iter().all(|p| p[0] < 0. || p[0] > 1.));
        }
    }

    #[test]
    fn masonry_uvs_continue_over_negative_coordinates_and_mesh_splits() {
        for tile in [Tile::Brick, Tile::Ashlar] {
            for i in -6..6 {
                let uv = |x| tile.uv(IVec3::X * x, IVec3::X, IVec3::NEG_Y);
                assert_eq!(uv(i)[2], uv(i + 1)[0]);
            }
        }
        let wall = build(&HashMap::from([
            (IVec3::ZERO, BrickWall.into()),
            (IVec3::X, StoneWall.into()),
        ]));
        assert_eq!(wall.faces.positions.len(), 40);
        assert!(wall.iron.positions.is_empty());
    }
}

pub fn atlas(assets: &AssetServer) -> StandardMaterial {
    let linear = |path: &'static str| {
        assets.load_with_settings(path, |s: &mut bevy::image::ImageLoaderSettings| {
            s.is_srgb = false
        })
    };
    let orm = linear("voxel_materials/terrain/textures/orm.png");
    StandardMaterial {
        base_color_texture: Some(assets.load("voxel_materials/terrain/textures/base_color.png")),
        normal_map_texture: Some(linear("voxel_materials/terrain/textures/normal.png")),
        occlusion_texture: Some(orm.clone()),
        metallic_roughness_texture: Some(orm),
        perceptual_roughness: 1.,
        ..default()
    }
}
pub fn textured(batch: SurfaceBatch) -> Mesh {
    let mut mesh = batch.into_mesh();
    mesh.generate_tangents().expect("oriented terrain faces");
    mesh
}
