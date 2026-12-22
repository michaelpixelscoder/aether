//! Prepare a square 3×3 atlas for hardware filtering. Run from the workspace
//! root with cargo run -p aether_voxel_render_tests --example terrain_maps.
mod support;
use image::{
    RgbImage,
    imageops::{FilterType, crop_imm, resize},
};
use std::{fs, path::Path};

const CELL: u32 = 384;
const PAD: u32 = 16;
const INNER: u32 = CELL - 2 * PAD;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new("assets/voxel_materials/terrain");
    let source = image::open(root.join("source.png"))?.into_rgb8();
    let size = source.width() / 3;
    assert_eq!(source.dimensions(), (size * 3, size * 3));
    let mut atlas = RgbImage::new(CELL * 3, CELL * 3);
    for tile in 0..9 {
        let (col, row) = (tile % 3, tile / 3);
        let crop = crop_imm(&source, col * size + 4, row * size + 4, size - 8, size - 8).to_image();
        let mut patch = resize(&crop, INNER, INNER, FilterType::Lanczos3);
        // Remove the reflection axis on irregular natural surfaces by
        // making opposite texels meet in a narrow feathered band.
        if tile < 3 {
            for vertical in [false, true] {
                for i in 0..INNER {
                    for j in 0..24 {
                        let pair = |k| if vertical { (i, k) } else { (k, i) };
                        let (a, b) = (pair(j), pair(INNER - 1 - j));
                        let (left, right) = (patch[a], patch[b]);
                        let t = 0.5 * (1. - j as f32 / 24.).powi(2);
                        for c in 0..3 {
                            let delta = (right[c] as f32 - left[c] as f32) * t;
                            patch[a][c] = (left[c] as f32 + delta).round() as u8;
                            patch[b][c] = (right[c] as f32 - delta).round() as u8;
                        }
                    }
                }
            }
        }
        // Duplicate border texels through the coarsest supported mip.
        for y in 0..CELL {
            for x in 0..CELL {
                let clamp = |v: u32| v.saturating_sub(PAD).min(INNER - 1);
                atlas[(col * CELL + x, row * CELL + y)] = patch[(clamp(x), clamp(y))];
            }
        }
    }
    let out = root.join("textures");
    fs::create_dir_all(&out)?;
    support::compile(atlas, &out)
}
