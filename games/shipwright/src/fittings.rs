//! Ship fittings use the same body-local grid and occlusion as the hull.
use super::{Block, BlockKind::*, SurfaceBatch};
use aether_voxels::detail::Detail;
use bevy::prelude::*;
use std::collections::HashMap;
type Body = HashMap<IVec3, Block>;

pub(super) fn build(body: &Body, maps: &Maps) -> Vec<(SurfaceBatch, StandardMaterial)> {
    let mut out = Vec::new();
    let mut glow = SurfaceBatch::default();
    let mut frames = SurfaceBatch::default();
    for kind in [
        Canvas, Crystal, Brass, Lantern, Rope, Water, Foam, Plaster, Flower,
    ] {
        let mut batch = SurfaceBatch::default();
        for (&p, b) in body {
            if b.kind != kind {
                continue;
            }
            if kind == Rope {
                rope(&mut batch, body, p, b.axis.unit());
                continue;
            }
            let value = 0.69 + ((p.x * 17 + p.y * 53 + p.z * 31).rem_euclid(13) as f32) * 0.041;
            for n in IVec3::AXES.into_iter().flat_map(|d| [d, -d]) {
                if body.contains_key(&(p + n)) {
                    continue;
                }
                let v = if n.y == 0 { IVec3::Y } else { IVec3::Z };
                let u = v.cross(n);
                let start = p.as_vec3() + (n - u - v).as_vec3() * 0.5;
                if matches!(kind, Crystal | Lantern) {
                    // Local additive falloff, depth tested against the hull.
                    let (width, color) = if kind == Crystal {
                        (5., [0.35, 0.06, 1., 0.16])
                    } else {
                        (3., [1., 0.43, 0.07, 0.23])
                    };
                    glow.quad(
                        p.as_vec3() + n.as_vec3() * 0.55 - (u + v).as_vec3() * width * 0.5,
                        u.as_vec3() * width,
                        v.as_vec3() * width,
                        [0., 0., 1., 1.],
                        color,
                    );
                }
                if kind == Crystal {
                    facets(&mut batch, body, p + (IVec3::ONE + n - u - v) / 2, u, v);
                    continue;
                }
                batch.quad(
                    start,
                    u.as_vec3(),
                    v.as_vec3(),
                    [0., 0., 1., 1.],
                    [value, value, value, 1.],
                );
                let end = batch.colors.len();
                for (i, (a, b)) in [(-u, -v), (u, -v), (u, v), (-u, v)].into_iter().enumerate() {
                    let occlusion = [a, b, a + b]
                        .iter()
                        .filter(|&&d| body.contains_key(&(p + n + d)))
                        .count();
                    let f = value * [1., 0.72, 0.47, 0.30][occlusion];
                    batch.colors[end - 4 + i] = [f, f, f, 1.];
                }
                if matches!(kind, Water | Foam | Plaster | Flower) {
                    continue;
                }
                // Narrow hems and glints keep the silhouette readable at ship scale.
                for (corner, along, inward) in
                    [(IVec3::ZERO, u, v), (u, v, -u), (u + v, -u, -v), (v, -v, u)]
                {
                    let same = body
                        .get(&(p - inward))
                        .is_some_and(|other| other.kind == kind);
                    if same && kind != Lantern {
                        continue;
                    }
                    let shade = match kind {
                        Canvas => 0.24,
                        Lantern => 0.02,

                        _ => {
                            if inward.y < 0 {
                                2.1
                            } else {
                                0.38
                            }
                        }
                    };
                    let trim = if kind == Lantern {
                        &mut frames
                    } else {
                        &mut batch
                    };
                    trim.quad(
                        start + corner.as_vec3() + n.as_vec3() * 0.004,
                        along.as_vec3(),
                        inward.as_vec3() * 0.085,
                        [0., 0., 1., 1.],
                        [shade, shade, shade, 1.],
                    );
                }
            }
        }
        if batch.positions.is_empty() {
            continue;
        }
        let mut mat = StandardMaterial {
            base_color: kind.color(),
            base_color_texture: Some(match kind {
                Canvas => maps.cloth.clone(),
                Brass => maps.get(Detail::Brass),
                Crystal => maps.get(Detail::Crystal),
                Lantern => maps.get(Detail::Lantern),
                Rope => maps.get(Detail::Rope),
                Water => maps.get(Detail::Water),
                Foam => maps.get(Detail::Foam),
                Plaster => maps.get(Detail::Plaster),
                Flower => maps.get(Detail::Flower),
                _ => unreachable!(),
            }),
            perceptual_roughness: 0.87,
            ..default()
        };
        match kind {
            Brass => {
                mat.metallic = 0.49;
                mat.perceptual_roughness = 0.39;
            }
            Canvas => {
                mat.base_color = Color::srgb(0.065, 0.125, 0.285);
                mat.emissive = LinearRgba::new(0.002, 0.005, 0.021, 1.);
            }
            Crystal => {
                mat.base_color = Color::WHITE;
                mat.unlit = true;
            }
            Lantern => {
                mat.emissive_texture = mat.base_color_texture.clone();
                mat.emissive = LinearRgba::new(1.3, 0.36, 0.035, 1.);
            }
            _ => {}
        }
        out.push((batch, mat));
    }
    if !glow.positions.is_empty() {
        out.push((
            glow,
            StandardMaterial {
                base_color_texture: Some(maps.halo.clone()),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                ..default()
            },
        ));
    }
    if !frames.positions.is_empty() {
        out.push((
            frames,
            StandardMaterial {
                base_color_texture: Some(maps.get(Detail::Brass)),
                metallic: 0.35,
                ..default()
            },
        ));
    }
    out
}

// Each rope cell owns half of the segment to each neighbor along its axis.
// Allow a one-cell diagonal step so stays can run between offset anchors.
fn rope(batch: &mut SurfaceBatch, body: &Body, p: IVec3, axis: IVec3) {
    let u = if axis.y == 0 { IVec3::Y } else { IVec3::Z };
    let v = axis.cross(u);
    for d in [axis, -axis] {
        let mut delta = d;
        let mut best = 4;
        for a in -1..=1 {
            for b in -1..=1 {
                let step = d + u * a + v * b;
                if body.get(&(p + step)).is_some_and(|m| m.kind == Rope)
                    && step.length_squared() < best
                {
                    best = step.length_squared();
                    delta = step;
                }
            }
        }
        let along = delta.as_vec3() * 0.5;
        let side = along.cross(u.as_vec3()).normalize() * 0.14;
        let up = along.normalize().cross(side);
        for r in [side, up, -side, -up] {
            let t = along.normalize().cross(r);
            batch.quad(
                p.as_vec3() + r - t - along * 0.16,
                t * 2.,
                along * 1.16,
                [0., 0., 1., 1.],
                [1.; 4],
            );
        }
        if best == 4 {
            batch.quad(
                p.as_vec3() + along - side - up,
                side * 2.,
                up * 2.,
                [0., 0., 1., 1.],
                [1.; 4],
            );
        }
    }
}

// Average incident surface centers at each lattice corner. A vertex shared
// by two crystal cells must move identically on every facet, even after edits.
// Keep the socket rim fixed where it meets a different material.
fn gem_corner(body: &Body, key: IVec3) -> Vec3 {
    let corner = key.as_vec3() - Vec3::splat(0.5);
    let mut sum = Vec3::ZERO;
    let mut count = 0.;
    for x in 0..=1 {
        for y in 0..=1 {
            for z in 0..=1 {
                let offset = IVec3::new(x, y, z);
                let cell = key - offset;
                let Some(b) = body.get(&cell) else { continue };
                if b.kind != Crystal {
                    return corner;
                }
                let sign = offset * 2 - IVec3::ONE;
                for axis in IVec3::AXES {
                    let d = sign * axis;
                    if !body.contains_key(&(cell + d)) {
                        sum += cell.as_vec3() + d.as_vec3() * 0.5;
                        count += 1.;
                    }
                }
            }
        }
    }
    if count == 0. {
        return corner;
    }
    corner.lerp(sum / count, 0.83)
}

fn facets(batch: &mut SurfaceBatch, body: &Body, key: IVec3, u: IVec3, v: IVec3) {
    let corners = [key, key + u, key + u + v, key + v].map(|q| gem_corner(body, q));
    let seed = (key.x * 11 + key.y * 5 + key.z * 7).rem_euclid(7) as usize;
    let palette = [
        [0.085, 0.012, 0.44],
        [0.46, 0.05, 1.],
        [0.18, 0.025, 0.82],
        [0.63, 0.29, 1.],
        [0.21, 0.025, 0.53],
        [0.33, 0.09, 0.98],
        [0.11, 0.01, 0.38],
    ];
    for (i, tri) in [[0, 1, 2], [0, 2, 3]].into_iter().enumerate() {
        let [a, b, c] = tri.map(|j| corners[j]);
        let normal = (b - a).cross(c - a).normalize();
        let base = batch.positions.len() as u32;
        let [r, g, bv] = palette[(seed + 3 * i) % palette.len()];
        for (j, p) in [a, b, c].into_iter().enumerate() {
            let glint = if j == seed % 3 { 0.17 } else { 0. };
            batch.positions.push(p.to_array());
            batch.normals.push(normal.to_array());
            batch.colors.push([r + glint, g + glint, bv + glint, 1.]);
            batch
                .uvs
                .push([[0., 0.], [1., 0.], [1., 1.], [0., 1.]][tri[j]]);
        }
        batch.indices.extend([base, base + 1, base + 2]);
    }
}

#[derive(Resource)]
pub(super) struct Maps {
    pub(super) cloth: Handle<Image>,
    details: HashMap<Detail, Handle<Image>>,
    halo: Handle<Image>,
}

impl Maps {
    pub fn get(&self, detail: Detail) -> Handle<Image> {
        self.details[&detail].clone()
    }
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
            details: [
                Detail::Brass,
                Detail::Crystal,
                Detail::Lantern,
                Detail::Rope,
                Detail::Water,
                Detail::Foam,
                Detail::Flower,
                Detail::Foliage,
                Detail::Plaster,
            ]
            .into_iter()
            .map(|d| (d, images.add(d.image())))
            .collect(),
            halo: images.add(halo),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crystal_lens_has_shared_facets_and_a_fixed_socket() {
        let body = super::super::new_ship_world().blocks;
        let mut batch = SurfaceBatch::default();
        for (&p, b) in &body {
            if b.kind != Crystal {
                continue;
            }
            for n in IVec3::AXES.into_iter().flat_map(|d| [d, -d]) {
                if body.contains_key(&(p + n)) {
                    continue;
                }
                let v = if n.y == 0 { IVec3::Y } else { IVec3::Z };
                let u = v.cross(n);
                let key = p + (IVec3::ONE + n - u - v) / 2;
                facets(&mut batch, &body, key, u, v);
                for normal in batch.normals.iter().rev().take(6) {
                    assert!(Vec3::from(*normal).dot(n.as_vec3()) > 0.);
                }
            }
        }
        assert!(!batch.positions.is_empty());
        assert!(
            batch
                .normals
                .iter()
                .any(|&v| Vec3::from(v).abs().max_element() < 0.95)
        );
        let key = IVec3::new(6, 9, 12);
        assert_eq!(gem_corner(&body, key), key.as_vec3() - Vec3::splat(0.5));
        assert!(batch.colors.iter().any(|c| c[1] > 0.3));
    }

    #[test]
    fn diagonal_rope_halves_meet_on_their_shared_boundary() {
        for axis in [
            super::super::GrainAxis::X,
            super::super::GrainAxis::Y,
            super::super::GrainAxis::Z,
        ] {
            let b = Block { kind: Rope, axis };
            let body = Body::from([(IVec3::ZERO, b), (IVec3::ONE, b)]);
            let mut corners = Vec::new();
            for p in [IVec3::ZERO, IVec3::ONE] {
                let mut batch = SurfaceBatch::default();
                rope(&mut batch, &body, p, axis.unit());
                let ends: Vec<_> = batch
                    .positions
                    .into_iter()
                    .map(Vec3::from)
                    .filter(|v| v.distance(Vec3::splat(0.5)) < 0.21)
                    .collect();
                assert_eq!(ends.len(), 8);
                corners.push(ends);
            }
            for p in &corners[0] {
                assert!(corners[1].iter().any(|q| p.abs_diff_eq(*q, 1e-5)));
            }
        }
    }
}
