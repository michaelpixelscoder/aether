//! Compile one hardware-free albedo master into registered PBR channels.
//! Run from the workspace root with cargo run -p aether_voxel_render_tests --example wood_maps.
mod support;
use image::imageops::{FilterType, resize};
use std::{fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new("assets/voxel_materials/wooden_plank");
    let source = image::open(root.join("source/walnut.png"))?.into_rgb8();
    assert_eq!(
        source.width(),
        source.height(),
        "grain master must be square"
    );
    let out = root.join("textures/walnut");
    fs::create_dir_all(&out)?;
    const N: u32 = 1280;
    let base = resize(&source, N, N, FilterType::Lanczos3);
    support::compile(base, &out)
}
