//! Compile the forged iron sheet. Rust is rough and less metallic than bare iron.
mod support;
use image::{
    Rgb,
    imageops::{FilterType, resize},
};
use std::{fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new("assets/voxel_materials/iron");
    let source = image::open(root.join("source.png"))?.into_rgb8();
    let base = resize(&source, 768, 768, FilterType::Lanczos3);
    let out = root.join("textures");
    fs::create_dir_all(&out)?;
    support::compile(base.clone(), &out)?;
    let mut orm = image::open(out.join("orm.png"))?.into_rgb8();
    for (x, y, p) in orm.enumerate_pixels_mut() {
        let [r, _, b] = base[(x, y)].0;
        let rust = r.saturating_sub(b).min(60);
        *p = Rgb([p[0], (p[1] / 2 + 22).saturating_add(rust), 195 - rust * 3]);
    }
    orm.save(out.join("orm.png"))?;
    Ok(())
}
