use image::{GrayImage, Luma, Rgb, RgbImage, imageops::blur};
use std::path::Path;
pub fn compile(base: RgbImage, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let n = base.width();
    assert_eq!(n, base.height());
    base.save(out.join("base_color.png"))?;
    let luma = image::DynamicImage::ImageRgb8(base).into_luma8();
    // Reject broad changes in pigment. The shallow ridges follow local fibers.
    let low = blur(&luma, 4.);
    let height = GrayImage::from_fn(n, n, |x, y| {
        let detail = luma[(x, y)][0] as f32 - low[(x, y)][0] as f32;
        Luma([(128. + detail * 1.35).clamp(64., 190.) as u8])
    });
    let height = blur(&height, 0.9);
    height.save(out.join("height.png"))?;
    let h = |x, y| height[(x, y)][0] as f32;
    let normal = RgbImage::from_fn(n, n, |x, y| {
        let dx = h(x.saturating_sub(1), y) - h((x + 1).min(n - 1), y);
        let dy = h(x, (y + 1).min(n - 1)) - h(x, y.saturating_sub(1));
        let z = 68.;
        let scale = 127.5 / (dx * dx + dy * dy + z * z).sqrt();
        Rgb([dx, dy, z].map(|v| (127.5 + scale * v).round() as u8))
    });
    normal.save(out.join("normal.png"))?;
    let avg = blur(&height, 2.5);
    let ao = GrayImage::from_fn(n, n, |x, y| {
        let depth = avg[(x, y)][0].saturating_sub(height[(x, y)][0]);
        Luma([255 - depth.saturating_mul(2)])
    });
    ao.save(out.join("ao.png"))?;
    let orm = RgbImage::from_fn(n, n, |x, y| {
        Rgb([ao[(x, y)][0], (172. + (128. - h(x, y)) * 0.6) as u8, 0])
    });
    orm.save(out.join("orm.png"))?;
    Ok(())
}
