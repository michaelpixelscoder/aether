//! Shared lattice for displaced surfaces. UV seams have independent vertices
//! but share the same body-local position and smooth normal.
use super::{Block, BlockKind::*, Tile};
use aether_voxels::surface::SurfaceBatch;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

const STEPS: i32 = 6;
type Body = HashMap<IVec3, Block>;

pub(super) fn natural(b: Block) -> bool {
    matches!(b.kind, Trunk | Branch | Stone | Dirt | Grass)
}

/// Find square cross sections in solid space. Covering part of a cap with
/// a branch should not rescale the rings on the remaining exposed portion.
#[derive(Default)]
pub(super) struct Caps(HashMap<IVec3, (IVec3, i32)>);
impl Caps {
    pub fn new(body: &Body) -> Self {
        let mut seen = HashSet::new();
        let mut caps = Self::default();
        for (&p, &b) in body {
            if b.kind != Trunk || !seen.insert(p) {
                continue;
            }
            let axis = b.axis.unit();
            let u = IVec3::AXES[(b.axis as usize + 1) % 3];
            let v = axis.cross(u);
            let mut cells = vec![p];
            let (mut lo, mut hi) = (p, p);
            let mut i = 0;
            while i < cells.len() {
                let at = cells[i];
                for d in [u, -u, v, -v] {
                    let q = at + d;
                    if body.get(&q) == Some(&b) && seen.insert(q) {
                        cells.push(q);
                        lo = lo.min(q);
                        hi = hi.max(q);
                    }
                }
                i += 1;
            }
            let size = (hi - lo).dot(u) + 1;
            if size > 1
                && (hi - lo).dot(v) + 1 == size
                && cells.len() == size as usize * size as usize
            {
                for q in cells {
                    caps.0.insert(q, (lo, size));
                }
            }
        }
        caps
    }

    pub fn uv(&self, cell: IVec3, u: IVec3, v: IVec3) -> [f32; 4] {
        let (origin, size) = self.0.get(&cell).copied().unwrap_or((cell, 1));
        let [a, b, c, d] = Tile::Rings.uv(cell, u, v);
        let offset = |axis: IVec3| {
            let i = (cell - origin).dot(axis);
            if axis.element_sum() < 0 {
                size - 1 + i
            } else {
                i
            }
        };
        let du = (c - a) / size as f32;
        let dv = (d - b) / size as f32;
        let x = a + du * offset(u) as f32;
        let y = b + dv * offset(v) as f32;
        [x, y, x + du, y + dv]
    }
}

#[derive(Default)]
struct Point {
    normal: IVec3,
    inward: IVec3,
    amplitude: f32,
    position: Vec3,
    smooth: Vec3,
}

fn noise(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x9e3779b1)
        ^ (p.y as u32).wrapping_mul(0x85ebca77)
        ^ (p.z as u32).wrapping_mul(0xc2b2ae3d);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    ((h ^ (h >> 15)) & 65535) as f32 / 32768. - 1.
}

// Fixed contacts prevent an organic edge pulling away from a flat panel.
fn fixed(body: &Body, p: IVec3) -> bool {
    let q = p + IVec3::splat(STEPS / 2);
    let low = (q - IVec3::ONE).div_euclid(IVec3::splat(STEPS));
    let high = q.div_euclid(IVec3::splat(STEPS));
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                if body.get(&IVec3::new(x, y, z)).is_some_and(|&b| !natural(b)) {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Default)]
pub(super) struct Skin {
    points: HashMap<IVec3, Point>,
    keys: Vec<IVec3>,
    cover_keys: Vec<IVec3>,
    pub base: SurfaceBatch,
    pub cover: SurfaceBatch,
}

fn grid_indices(batch: &mut SurfaceBatch) {
    let start = batch.uvs.len() as u32;
    let stride = STEPS as u32 + 1;
    for y in 0..stride - 1 {
        for x in 0..stride - 1 {
            let i = start + x + y * stride;
            batch
                .indices
                .extend([i, i + 1, i + stride + 1, i, i + stride + 1, i + stride]);
        }
    }
}

impl Skin {
    pub fn face(
        &mut self,
        body: &Body,
        cell: IVec3,
        u: IVec3,
        v: IVec3,
        tile: Tile,
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        let n = u.cross(v);
        let origin = cell * STEPS + (n - u - v) * (STEPS / 2);
        let layer = matches!(tile, Tile::Roots | Tile::Leaves);
        let dirt = [0.82, 0.86, 0.86, 1.];
        let base_uv = if layer { Tile::Soil.uv(cell, u, v) } else { uv };
        let soil_at = |d: IVec3| {
            let at = cell + d;
            body.get(&at).is_some_and(|b| {
                b.kind == Dirt || (b.kind == Grass && body.contains_key(&(at + IVec3::Y)))
            })
        };
        let fades = [-u, u, -v, v].map(soil_at);
        grid_indices(&mut self.base);
        if layer {
            grid_indices(&mut self.cover);
        }
        let amplitude = match body[&cell].kind {
            Stone => 0.044,
            Dirt | Grass => 0.029,
            _ => 0.019,
        };
        for j in 0..=STEPS {
            for i in 0..=STEPS {
                let key = origin + u * i + v * j;
                let point = self.points.entry(key).or_default();
                point.normal += n;
                point.amplitude = point.amplitude.max(amplitude);
                // Tangents cancel on coplanar joins. At a crease the remaining
                // vectors point into the incident faces, rounding both sides.
                if i == 0 {
                    point.inward += u;
                }
                if i == STEPS {
                    point.inward -= u;
                }
                if j == 0 {
                    point.inward += v;
                }
                if j == STEPS {
                    point.inward -= v;
                }
                let x = i as f32 / STEPS as f32;
                let y = j as f32 / STEPS as f32;
                let sample = |[a, b, c, d]: [f32; 4]| [a + (c - a) * x, b + (d - b) * y];
                self.keys.push(key);
                self.base.uvs.push(sample(base_uv));
                self.base.colors.push(if layer { dirt } else { color });
                if layer {
                    // Both materials use exactly the same soil underneath. Feather
                    // the vegetation into it at the root tips and at bare edges.
                    let mut alpha = if tile == Tile::Roots {
                        ((1. - y) * 2.1).min(1.)
                    } else {
                        1.
                    };
                    for (fade, dist) in fades.into_iter().zip([x, 1. - x, y, 1. - y]) {
                        if fade {
                            alpha *= (dist * (3.6 + noise(key))).min(1.);
                        }
                    }
                    self.cover_keys.push(key);
                    self.cover.uvs.push(sample(uv));
                    self.cover
                        .colors
                        .push([color[0], color[1], color[2], alpha]);
                }
            }
        }
    }

    pub fn finish(mut self, body: &Body) -> (SurfaceBatch, SurfaceBatch) {
        for (&key, p) in &mut self.points {
            p.position = key.as_vec3() / STEPS as f32;
            if fixed(body, key) {
                continue;
            }
            let normal = p.normal.as_vec3().normalize_or_zero();
            let inset = p.inward.as_vec3().normalize_or_zero();
            p.position += inset * 0.106 + normal * noise(key) * p.amplitude;
        }
        for tri in self.base.indices.chunks_exact(3) {
            let keys = [tri[0], tri[1], tri[2]].map(|i| self.keys[i as usize]);
            let [a, b, c] = keys.map(|k| self.points[&k].position);
            let area = (b - a).cross(c - a);
            for k in keys {
                self.points.get_mut(&k).unwrap().smooth += area;
            }
        }
        for (batch, keys) in [
            (&mut self.base, self.keys),
            (&mut self.cover, self.cover_keys),
        ] {
            for key in keys {
                let p = &self.points[&key];
                batch.positions.push(p.position.to_array());
                batch
                    .normals
                    .push(p.smooth.try_normalize().unwrap_or(Vec3::Y).to_array());
            }
        }
        (self.base, self.cover)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GrainAxis;

    #[test]
    fn one_square_cap_for_each_size_axis_and_end() {
        for axis in [GrainAxis::X, GrainAxis::Y, GrainAxis::Z] {
            for size in [2, 3] {
                for sign in [-1, 1] {
                    let n = axis.unit() * sign;
                    let v = if n.y != 0 { IVec3::Z } else { IVec3::NEG_Y };
                    let u = v.cross(n);
                    let origin = IVec3::new(-7, 1, -3);
                    let cell = |x: i32, y: i32| origin + u * x + v * y;
                    let mut body = Body::new();
                    for i in 0..size {
                        for j in 0..size {
                            body.insert(cell(i, j), Block { kind: Trunk, axis });
                        }
                    }
                    body.insert(origin + n, Block { kind: Branch, axis });
                    let caps = Caps::new(&body);
                    let [a, b, c, d] = Tile::Rings.uv(origin, u, v);
                    for i in 0..size {
                        for j in 0..size {
                            let [x, y, z, w] = caps.uv(cell(i, j), u, v);
                            for (actual, expected) in [
                                (x, a + (c - a) * i as f32 / size as f32),
                                (y, b + (d - b) * j as f32 / size as f32),
                                (z, a + (c - a) * (i + 1) as f32 / size as f32),
                                (w, b + (d - b) * (j + 1) as f32 / size as f32),
                            ] {
                                assert!((actual - expected).abs() < 1e-6);
                            }
                        }
                    }
                    body.remove(&cell(1, 1));
                    assert_eq!(Caps::new(&body).uv(origin, u, v), [a, b, c, d]);
                }
            }
        }
    }

    #[test]
    fn natural_silhouette_is_displaced_but_mesh_stays_closed() {
        for kind in [Trunk, Branch, Stone, Dirt, Grass] {
            let body = Body::from([(IVec3::ZERO, kind.into()), (IVec3::X, kind.into())]);
            let mesh = super::super::build(&body).skin;
            let mut incidence = HashMap::new();
            for tri in mesh.indices.chunks_exact(3) {
                for i in 0..3 {
                    let key = |i: usize| mesh.positions[tri[i] as usize].map(f32::to_bits);
                    let (a, b) = (key(i), key((i + 1) % 3));
                    assert_ne!(a, b);
                    *incidence.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            assert!(incidence.values().all(|&count| count == 2));
            assert!(mesh.positions.iter().any(|p| p[1] > 0.501));
            assert!(
                mesh.positions
                    .iter()
                    .any(|p| Vec3::from(*p).distance(Vec3::splat(-0.5)) < 0.16)
            );
            assert!(
                mesh.positions
                    .iter()
                    .all(|p| Vec3::from(*p).distance(Vec3::splat(-0.5)) > 0.04)
            );
            assert!(mesh.normals.iter().all(|&n| Vec3::from(n).is_normalized()));
        }
    }

    #[test]
    fn grass_and_soil_share_positions_and_uvs_and_vegetation_fades() {
        // The origin crosses a periodic atlas boundary. The second fixture
        // puts both joins in the middle of the same tile.
        for origin in [IVec3::ZERO, IVec3::new(-1, -1, 0)] {
            let body = Body::from([
                (origin, Grass.into()),
                (origin + IVec3::NEG_Y, Dirt.into()),
                (origin + IVec3::X, Dirt.into()),
            ]);
            let terrain = super::super::build(&body);
            let mut seam = HashMap::new();
            for (i, p) in terrain.skin.positions.iter().enumerate() {
                let p = (Vec3::from(*p) - origin.as_vec3()).to_array();
                if p[2] > 0.44 && ((p[1] + 0.5).abs() < 0.04 || (p[0] - 0.5).abs() < 0.04) {
                    seam.entry(p.map(f32::to_bits))
                        .or_insert_with(Vec::new)
                        .push(terrain.skin.uvs[i]);
                }
            }
            let mut pairs = 0;
            for values in seam.values().filter(|v| v.len() == 2) {
                let delta = (Vec2::from(values[0]) - Vec2::from(values[1])).abs();
                let [a, _, b, _] = Tile::Soil.uv(IVec3::ZERO, IVec3::X, IVec3::Y);
                let period = 3. * (b - a);
                for diff in delta.to_array() {
                    assert!(
                        diff < 1e-5 || (origin == IVec3::ZERO && (diff - period).abs() < 1e-5),
                        "{delta:?}"
                    );
                }
                pairs += 1;
            }
            assert!(pairs >= 8);
            let cover = terrain.vegetation;
            assert!(cover.colors.iter().any(|c| c[3] > 0. && c[3] < 1.));
            for (p, c) in cover.positions.iter().zip(&cover.colors) {
                let p = Vec3::from(*p) - origin.as_vec3();
                if p[1] < -0.45 || p[0] > 0.45 {
                    assert_eq!(c[3], 0.);
                }
            }
        }
    }
}
