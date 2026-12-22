//! Face connectivity is a property of the voxel body, independent of how a
//! renderer subdivides it. Coordinates here are always local to the body.
use bevy::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GrainAxis {
    #[default]
    X,
    Y,
    Z,
}

impl GrainAxis {
    pub fn unit(self) -> IVec3 {
        IVec3::AXES[self as usize]
    }
}

/// Part of the merge key, also carried by undo records and blueprint storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceMaterial<T> {
    pub kind: T,
    pub axis: GrainAxis,
}

impl<T> From<T> for SurfaceMaterial<T> {
    fn from(kind: T) -> Self {
        Self {
            kind,
            axis: GrainAxis::X,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Connected,
    Outside,
    Inside,
    Transition,
}

/// Edges in -u, +u, -v, +v order. A turn into a raised neighbor is a
/// concave edge even if both materials are identical.
pub fn face_edges<T: Eq>(
    blocks: &HashMap<IVec3, T>,
    p: IVec3,
    n: IVec3,
    u: IVec3,
    v: IVec3,
) -> [Edge; 4] {
    [-u, u, -v, v].map(|d| {
        let q = p + d;
        match blocks.get(&q) {
            None => Edge::Outside,
            Some(_) if blocks.contains_key(&(q + n)) => Edge::Inside,
            Some(other) if other != &blocks[&p] => Edge::Transition,
            _ => Edge::Connected,
        }
    })
}

#[derive(Default)]
pub struct SurfaceBatch {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl SurfaceBatch {
    pub fn quad(&mut self, p: Vec3, u: Vec3, v: Vec3, uv: [f32; 4], color: [f32; 4]) {
        let i = self.positions.len() as u32;
        self.positions
            .extend([p, p + u, p + u + v, p + v].map(|p| p.to_array()));
        self.normals.extend([u.cross(v).normalize().to_array(); 4]);
        let [a, b, c, d] = uv;
        self.uvs.extend([[a, b], [c, b], [c, d], [a, d]]);
        self.colors.extend([color; 4]);
        self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    /// A clamped image must span the entire merged face. Voxel-unit UVs
    /// would otherwise smear its last texel across every cell after the first.
    pub fn clamped<T>(mut mesh: super::VoxelMesh<T>) -> Self {
        mesh.uvs = super::normalized_quad_uvs(&mesh.surface_coordinates);
        mesh.into()
    }

    pub fn into_mesh(self) -> Mesh {
        use bevy::{
            asset::RenderAssetUsages, mesh::Indices, render::render_resource::PrimitiveTopology,
        };
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

#[derive(Default)]
pub struct Boards {
    pub grain: SurfaceBatch,
    pub cuts: SurfaceBatch,
    pub pins: SurfaceBatch,
    pub borders: SurfaceBatch,
}

#[derive(Clone, Copy)]
pub struct BoardStyle {
    pub length: i32,
    pub fasteners: bool,
}

pub const WOOD: BoardStyle = BoardStyle {
    length: 5,
    fasteners: true,
};

fn seed(p: IVec3) -> u32 {
    let a = (p.x as u32).wrapping_mul(0x9e3779b1)
        ^ (p.y as u32).wrapping_mul(0x85ebca77)
        ^ (p.z as u32).wrapping_mul(0xc2b2ae3d);
    a ^ (a >> 16)
}

/// Compute board spans once in solid space. Covering part of a board or
/// fragmenting a greedy quad cannot change its grain or introduce a nail.
fn spans<T: Eq>(
    blocks: &HashMap<IVec3, SurfaceMaterial<T>>,
    kind: &T,
    length: i32,
) -> HashMap<IVec3, (IVec3, i32)> {
    assert!(length > 0);
    let mut result = HashMap::new();
    for (&p, m) in blocks {
        let u = m.axis.unit();
        if m.kind != *kind || blocks.get(&(p - u)) == Some(m) {
            continue;
        }
        let mut size = 1;
        while blocks.get(&(p + u * size)) == Some(m) {
            size += 1;
        }
        let mut start = 0;
        while start < size {
            let mut count = length.min(size - start);
            if start == 0 && size > length && length >= 4 {
                count -= (seed(p) % 3) as i32;
            }
            if size - start - count == 1 && count > 2 {
                count -= 1;
            }
            let origin = p + u * start;
            for k in 0..count {
                result.insert(origin + u * k, (origin, count));
            }
            start += count;
        }
    }
    result
}

const UNIT: [f32; 4] = [0., 0., 1., 1.];

pub fn board_surfaces<T: Eq>(
    blocks: &HashMap<IVec3, SurfaceMaterial<T>>,
    kind: T,
    style: BoardStyle,
) -> Boards {
    let mut out = Boards::default();
    let spans = spans(blocks, &kind, style.length);
    for (&cell, &(origin, count)) in &spans {
        let axis = blocks[&cell].axis.unit();
        let k = (cell - origin).dot(axis);
        let hash = seed(origin);
        let tint = 0.54 + (hash % 17) as f32 * 0.022;
        let color = [tint * 0.81, tint * 1.00, tint * 1.37, 1.];
        for n in IVec3::AXES.into_iter().flat_map(|a| [a, -a]) {
            if blocks.contains_key(&(cell + n)) {
                continue;
            }
            let normal = n.as_vec3();
            let center = cell.as_vec3() + normal * 0.5;
            if n.dot(axis) != 0 {
                // A cut is one square per timber, regardless of merged face size.
                let a = IVec3::AXES[(blocks[&cell].axis as usize + 1) % 3];
                let u = if hash & 1 == 0 { a } else { n.cross(a) }.as_vec3();
                let v = normal.cross(u);
                let mut edges = face_edges(blocks, cell, n, u.as_ivec3(), v.as_ivec3());
                // Cross sections of neighboring timbers still have a thin joint.
                for edge in &mut edges {
                    if *edge == Edge::Connected {
                        *edge = Edge::Transition;
                    }
                }
                edge_strips(
                    &mut out.borders,
                    center - (u + v) * 0.5,
                    u,
                    v,
                    edges,
                    0.028,
                    false,
                );
                // Only sample wood inside the legacy decorative frame.
                out.cuts.quad(
                    center - (u + v) * 0.5,
                    u,
                    v,
                    [0.15, 0.15, 0.85, 0.85],
                    color,
                );
                continue;
            }
            let side = n.cross(axis);
            let edges = face_edges(blocks, cell, n, axis, side);
            // Parallel timbers and deliberate butt joints have a seam. A
            // split inside one timber never does, even at a mesh boundary.
            let mut trim = edges;
            for (edge, d) in trim.iter_mut().zip([-axis, axis, -side, side]) {
                if *edge == Edge::Connected && spans[&(cell + d)].0 != origin {
                    *edge = Edge::Transition;
                }
            }
            edge_strips(
                &mut out.borders,
                center - (axis + side).as_vec3() * 0.5,
                axis.as_vec3(),
                side.as_vec3(),
                trim,
                0.038,
                false,
            );
            if k > 0 && edges[0] == Edge::Connected {
                continue;
            }
            let mut end = k + 1;
            while end < count && !blocks.contains_key(&(origin + axis * end + n)) {
                end += 1;
            }
            let u = axis.as_vec3();
            let v = side.as_vec3();
            let p = center - (u + v) * 0.5;
            let len = (end - k) as f32;
            // Sample a fixed area per voxel from a seamless field. Different
            // faces get different cuts of the same stock, independent of clipping.
            let variant = seed(origin * 7 + n);
            let scale = 0.90 / style.length as f32;
            let x = 0.05 + (0.90 - count as f32 * scale) * (variant & 255) as f32 / 255.;
            let y = 0.05 + (0.90 - scale) * ((variant >> 8) & 255) as f32 / 255.;
            let sample = |s: f32| {
                let t = k as f32 + s;
                x + scale * if hash & 2 == 0 { t } else { count as f32 - t }
            };
            // Only introduce extra cross sections in contact shadows. UVs
            // stay attached to the solid board through every shading split.
            let last = origin + axis * (end - 1);
            let near = blocks.contains_key(&(cell - axis + n));
            let far = blocks.contains_key(&(last + axis + n));
            let stops = [
                0.,
                if near { 0.45 } else { 0. },
                if far { len - 0.45 } else { len },
                len,
            ];
            for pair in stops.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if a == b {
                    continue;
                }
                let first = out.grain.positions.len();
                out.grain.quad(
                    p + u * a,
                    u * (b - a),
                    v,
                    [sample(a), y, sample(b), y + scale],
                    color,
                );
                for (j, (t, d)) in [(a, -side), (b, -side), (b, side), (a, side)]
                    .into_iter()
                    .enumerate()
                {
                    let mut light = if (near && t == 0.) || (far && t == len) {
                        0.33
                    } else {
                        1.
                    };
                    let adjacent = cell + axis * (t.floor() as i32).min(end - k - 1);
                    if blocks.contains_key(&(adjacent + n + d)) {
                        light *= 0.46;
                    }
                    for channel in &mut out.grain.colors[first + j][..3] {
                        *channel *= light;
                    }
                }
            }
            if style.fasteners {
                for (s, eligible) in [(0.16, k == 0), (len - 0.16, end == count)] {
                    if !eligible {
                        continue;
                    }
                    let at = p + u * s;
                    if n.y == 0 {
                        for fraction in [0.20, 0.80] {
                            pin(&mut out.pins, at + v * fraction, u, v);
                        }
                    } else {
                        pin(&mut out.pins, at + v * 0.5, u, v);
                    }
                }
            }
        }
    }
    out
}

/// One batched shallow brass dome per fastening, no per-pin entities.
pub fn pin(batch: &mut SurfaceBatch, center: Vec3, u: Vec3, v: Vec3) {
    let n = u.cross(v);
    let base = batch.positions.len() as u32;
    for i in 0..=8 {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4;
        let r = if i == 8 {
            Vec3::ZERO
        } else {
            u * angle.cos() + v * angle.sin()
        };
        batch
            .positions
            .push((center + r * 0.073 + n * if i == 8 { 0.042 } else { 0.003 }).to_array());
        batch.normals.push((n + r * 0.85).normalize().to_array());
        batch.uvs.push([0.5 + 0.5 * r.dot(u), 0.5 + 0.5 * r.dot(v)]);
        batch.colors.push(if i == 8 {
            [1.; 4]
        } else {
            [0.15, 0.10, 0.04, 1.]
        });
        if i < 8 {
            batch
                .indices
                .extend([base + 8, base + i, base + (i + 1) % 8]);
        }
    }
}

/// Miter adjacent strips. A connected side contributes neither a strip nor
/// an inset, so a long border crosses cell boundaries without little gaps.
fn edge_strips(
    batch: &mut SurfaceBatch,
    p: Vec3,
    u: Vec3,
    v: Vec3,
    edges: [Edge; 4],
    width: f32,
    debug: bool,
) {
    let n = u.cross(v);
    let p = p + n * 0.003;
    let inset = edges.map(|e| if e == Edge::Connected { 0. } else { width });
    // Each segment runs counterclockwise, with the face interior on its left.
    for (edge, start, along, inward, lo, hi) in [
        (edges[0], p + v, -v, u, inset[3], inset[2]),
        (edges[1], p + u, v, -u, inset[2], inset[3]),
        (edges[2], p, u, v, inset[0], inset[1]),
        (edges[3], p + u + v, -u, -v, inset[1], inset[0]),
    ] {
        let color = match (edge, debug) {
            (Edge::Connected, _) => continue,
            (Edge::Outside, true) => [1.; 4],
            (Edge::Inside, true) => [0.01, 0.01, 0.01, 1.],
            (Edge::Transition, true) => [1., 0.68, 0.01, 1.],
            (Edge::Outside, false) => [0.34, 0.13, 0.046, 1.],
            (Edge::Inside, false) => [0.028, 0.008, 0.003, 1.],
            (Edge::Transition, false) => [0.065, 0.02, 0.007, 1.],
        };
        let i = batch.positions.len();
        batch.quad(start, along, inward * width, UNIT, color);
        batch.positions[i + 2] = (start + along * (1. - hi) + inward * width).to_array();
        batch.positions[i + 3] = (start + along * lo + inward * width).to_array();
        if !debug && edge != Edge::Inside {
            for j in i..i + 2 {
                batch.normals[j] = (n - inward * 0.44).normalize().to_array();
                batch.colors[j] = [0.016, 0.004, 0.002, 1.];
                batch.colors[j + 2] = if edge == Edge::Outside {
                    [0.32, 0.139, 0.048, 1.]
                } else {
                    [0.125, 0.044, 0.012, 1.]
                };
            }
        }
    }
}

pub fn border_material() -> StandardMaterial {
    StandardMaterial {
        perceptual_roughness: 0.85,
        reflectance: 0.18,
        ..default()
    }
}

/// Flat axis colors and topology strips, independent of the wireframe.
pub fn inspect_surfaces<T: Eq>(blocks: &HashMap<IVec3, SurfaceMaterial<T>>) -> SurfaceBatch {
    let mut out = SurfaceBatch::default();
    for (&cell, m) in blocks {
        for (i, a) in IVec3::AXES.into_iter().enumerate() {
            for n in [a, -a] {
                if blocks.contains_key(&(cell + n)) {
                    continue;
                }
                let u = IVec3::AXES[(i + 1) % 3];
                let v = n.cross(u);
                let edges = face_edges(blocks, cell, n, u, v);
                let p = cell.as_vec3() + (n - u - v).as_vec3() * 0.5;
                let (u, v) = (u.as_vec3(), v.as_vec3());
                let color = match m.axis {
                    GrainAxis::X => [0.74, 0.08, 0.09, 1.],
                    GrainAxis::Y => [0.04, 0.55, 0.14, 1.],
                    GrainAxis::Z => [0.035, 0.21, 0.86, 1.],
                };
                out.quad(p, u, v, UNIT, color);
                edge_strips(&mut out, p, u, v, edges, 0.038, true);
            }
        }
    }
    out
}

impl<T> From<super::VoxelMesh<T>> for SurfaceBatch {
    fn from(mesh: super::VoxelMesh<T>) -> Self {
        Self {
            colors: vec![[1.; 4]; mesh.positions.len()],
            positions: mesh.positions,
            normals: mesh.normals,
            uvs: mesh.uvs,
            indices: mesh.indices,
        }
    }
}

pub fn brass_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(1., 0.74, 0.39),
        metallic: 0.52,
        perceptual_roughness: 0.36,
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(axis: GrainAxis, len: i32) -> HashMap<IVec3, SurfaceMaterial<u8>> {
        (0..len)
            .map(|k| (axis.unit() * k, SurfaceMaterial { axis, kind: 1 }))
            .collect()
    }

    #[test]
    fn separate_surface_builder_still_occludes_the_greedy_mesh() {
        let blocks = HashMap::from([(IVec3::ZERO, 0), (IVec3::X, 1)]);
        let meshes = crate::greedy_mesh_filtered(&blocks, |_| true, |m| m == 1);
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].positions.len(), 20);
        assert!(!meshes[0].normals.contains(&Vec3::NEG_X.to_array()));
    }

    #[test]
    fn oriented_material_is_part_of_the_merge_key() {
        let mut blocks = line(GrainAxis::X, 2);
        blocks.get_mut(&IVec3::X).unwrap().axis = GrainAxis::Y;
        let meshes = crate::greedy_mesh(&blocks, |_| true);
        assert_eq!(meshes.len(), 2);
        assert!(meshes.iter().all(|m| m.positions.len() == 20));
        assert_eq!(
            face_edges(&blocks, IVec3::ZERO, IVec3::Z, IVec3::X, IVec3::Y)[1],
            Edge::Transition
        );
    }

    #[test]
    fn all_directions_have_two_square_caps_and_four_continuous_faces() {
        for axis in [GrainAxis::X, GrainAxis::Y, GrainAxis::Z] {
            let b = board_surfaces(&line(axis, 5), 1, WOOD);
            assert_eq!(b.cuts.positions.len(), 8);
            for normal in b.cuts.normals {
                assert_eq!(Vec3::from(normal).abs(), axis.unit().as_vec3());
            }
            assert_eq!(b.grain.positions.len(), 4 * 4);
            assert_eq!(
                b.pins.positions.len(),
                if axis == GrainAxis::Y { 16 * 9 } else { 12 * 9 }
            );
            for quad in b.grain.positions.chunks_exact(4) {
                let along = Vec3::from(quad[1]) - Vec3::from(quad[0]);
                assert!(along.normalize().abs_diff_eq(axis.unit().as_vec3(), 1e-5));
                assert!(along.length() > 4.9);
            }
        }
    }

    #[test]
    fn only_a_real_board_joint_adds_trim_and_pins_inside_a_flat_run() {
        let blocks = line(GrainAxis::X, 5);
        let full = board_surfaces(&blocks, 1, WOOD);
        let joined = board_surfaces(&blocks, 1, BoardStyle { length: 3, ..WOOD });
        // Four side faces, each bordered only along the two longitudinal
        // edges per cell and the two ends. Four more edges per square cap.
        assert_eq!(full.borders.positions.len() / 4, 4 * (5 * 2 + 2) + 8);
        let seams = joined.grain.positions.len() / 4 - full.grain.positions.len() / 4;
        assert!(seams > 0);
        assert_eq!(
            joined.borders.positions.len() - full.borders.positions.len(),
            seams * 2 * 4
        );
        assert_eq!(
            joined.pins.positions.len(),
            joined.grain.positions.len() / 4 * 3 * 9
        );
        // Connectivity stays identical even when the decorative pattern changes.
        assert_eq!(inspect_surfaces(&blocks).positions.len() / 4, 22 + 56);
    }

    #[test]
    fn every_length_has_the_same_texel_density_and_filter_margin() {
        for length in 1..=5 {
            let b = board_surfaces(&line(GrainAxis::X, length), 1, WOOD);
            for q in b.grain.uvs.chunks_exact(4) {
                let du = (q[1][0] - q[0][0]).abs() / length as f32;
                let dv = (q[3][1] - q[0][1]).abs();
                assert!((du - 0.18).abs() < 1e-5 && (dv - du).abs() < 1e-5);
                assert!(q.iter().flatten().all(|v| (0.04999..=0.95001).contains(v)));
            }
        }
    }

    #[test]
    fn wide_end_never_stretches_one_ring_across_timbers() {
        let mut blocks = line(GrainAxis::Y, 4);
        for m in blocks.values_mut() {
            m.axis = GrainAxis::X;
        }
        let cuts = board_surfaces(&blocks, 1, WOOD).cuts;
        assert_eq!(cuts.positions.len(), 8 * 4);
        for q in cuts.positions.chunks_exact(4) {
            for i in 0..4 {
                assert_eq!(Vec3::from(q[i]).distance(q[(i + 1) % 4].into()), 1.);
            }
        }
    }

    #[test]
    fn occlusion_splits_a_face_without_restarting_grain_or_adding_fasteners() {
        let mut blocks = line(GrainAxis::X, 5);
        let full = board_surfaces(&blocks, 1, WOOD);
        blocks.insert(IVec3::new(2, 1, 0), 2.into());
        let split = board_surfaces(&blocks, 1, WOOD);
        assert_eq!(split.pins.positions.len(), full.pins.positions.len());
        assert!(split.grain.colors.iter().any(|c| c[0] < 0.3));
        let uv_at = |b: &Boards, x: f32| {
            let i = b
                .grain
                .positions
                .iter()
                .enumerate()
                .position(|(i, p)| {
                    b.grain.normals[i] == Vec3::Y.to_array() && (p[0] - x).abs() < 0.0001
                })
                .unwrap();
            b.grain.uvs[i][0]
        };
        let a = uv_at(&full, -0.5);
        let b = uv_at(&full, 4.5);
        for x in [1.5, 2.5] {
            assert!((uv_at(&split, x) - (a + (b - a) * (x + 0.5) / 5.0)).abs() < 1e-5);
        }
        let edges = face_edges(&blocks, IVec3::X, IVec3::Y, IVec3::X, IVec3::Z);
        assert_eq!(
            edges,
            [Edge::Connected, Edge::Inside, Edge::Outside, Edge::Outside]
        );
    }

    #[test]
    fn runs_cover_negative_cells_once_and_do_not_depend_on_other_rows() {
        let mut blocks: HashMap<_, _> = line(GrainAxis::Z, 21)
            .into_iter()
            .map(|(p, m)| (p - 12 * IVec3::Z, m))
            .collect();
        let before = spans(&blocks, &1, 5);
        blocks.insert(IVec3::X, 1.into());
        let after = spans(&blocks, &1, 5);
        assert_eq!(before.len(), 21);
        for (p, (start, count)) in before {
            assert_eq!(after[&p], (start, count));
            assert!((1..=5).contains(&count));
            assert!((0..count).contains(&(p.z - start.z)));
        }
        let style = BoardStyle {
            fasteners: false,
            ..WOOD
        };
        assert!(board_surfaces(&blocks, 1, style).pins.indices.is_empty());
    }
}
