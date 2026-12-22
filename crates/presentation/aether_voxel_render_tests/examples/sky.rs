//! Bake a seamless cloud deck for both games. Run from the workspace root with
//! cargo run --release -p aether_voxel_render_tests --example sky
use bevy::math::{Vec3, Vec3Swizzles, vec3};
use image::RgbImage;

fn ray(face: usize, u: f32, v: f32) -> Vec3 {
    // WebGPU cube order, with Bevy's left-handed sampling Z flip undone.
    match face {
        0 => vec3(1., -v, u),
        1 => vec3(-1., -v, -u),
        2 => vec3(u, 1., -v),
        3 => vec3(u, -1., v),
        4 => vec3(u, -v, -1.),
        _ => vec3(-u, -v, 1.),
    }
    .normalize()
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn noise(p: Vec3) -> f32 {
    let i = p.floor();
    let d = p - i;
    let f = d * d * (3. - 2. * d);
    let [x, y, z] = i.as_ivec3().to_array();
    let n = (x as u32)
        .wrapping_add((y as u32).wrapping_mul(157))
        .wrapping_add((z as u32).wrapping_mul(11317));
    let h = |k: u32| {
        let a = n.wrapping_add(k).wrapping_mul(0x9e3779b9);
        let b = (a ^ (a >> 16)).wrapping_mul(0x7feb352d);
        (b ^ (b >> 15)) as f32 / 4294967296.
    };
    let row = |k| mix(h(k), h(k + 1), f.x);
    let plane = |k| mix(row(k), row(k + 157), f.y);
    mix(plane(0), plane(11317), f.z)
}
fn fbm(mut p: Vec3, count: usize) -> f32 {
    let mut value = 0.;
    let mut weight = 0.52;
    for _ in 0..count {
        value += weight * noise(p);
        p = p.yzx() * 2.07 + vec3(31., 13., 2.);
        weight *= 0.49;
    }
    value
}
fn cloud(p: Vec3, detail: usize) -> f32 {
    let bank = smooth(
        0.52,
        0.83,
        noise(p * vec3(0.35, 0.06, 0.35) + vec3(34., 1., 14.)),
    );
    let h = p.y + 2.55 - bank * 2.35 * smooth(0.5, 4., p.length());
    let profile = h.abs() * 0.16 + h.max(0.) * 0.05;
    let base = noise(p * 0.43 + vec3(11., 8., 12.));
    let shape = 0.34 * base + 0.66 * fbm(p * 2.35, detail);
    shape - profile - 0.298
}
fn sky(d: Vec3) -> Vec3 {
    let sun = vec3(-0.2, 0.65, 0.73).normalize();
    let toward = d.dot(sun).max(0.);
    let mut color = vec3(157., 203., 249.)
        .lerp(vec3(43., 109., 215.), smooth(-0.07, 0.39, d.y))
        .lerp(vec3(22., 59., 148.), smooth(0.27, 1., d.y));
    let warm = vec3(255., 212., 165.);
    color = color.lerp(warm, 0.34 * toward.powi(6) + 0.15 * smooth(0., -0.17, d.y));
    if d.y > 0.015 {
        let uv = d / (d.y + 0.07);
        let wisps = fbm(uv * vec3(1.2, 2., 4.) + Vec3::splat(18.), 7);
        color = color.lerp(
            vec3(250., 231., 224.),
            smooth(0.50, 0.82, wisps) * 0.47 * smooth(0.015, 0.19, d.y),
        );
    }
    color += vec3(143., 128., 89.) * toward.powi(34) + Vec3::splat(170.) * toward.powi(650);
    let mut t = 0.1;
    let mut trans = 1.;
    let mut result = Vec3::ZERO;
    let jitter = (noise(d * 1800.) - 0.5) * 0.6;
    while t < 16. && trans > 0.008 {
        let p = d * t;
        if p.y > 2.65 || p.y < -5.8 {
            break;
        }
        let density = cloud(p, 8);
        let step = (0.012 + 0.002 * t + (-density * 0.58).clamp(0., 0.19)) * (1. + jitter);
        if density > 0. {
            let shadow = cloud(p + sun * 0.085, 6).max(0.) * 10.
                + cloud(p + sun * 0.39, 4).max(0.) * 6.
                + cloud(p + sun * 0.89, 4).max(0.) * 3.;
            let light = (-shadow).exp();
            let shade = vec3(66., 90., 168.).lerp(vec3(160., 152., 196.), smooth(-2.8, -0.8, p.y));
            let cloud_color =
                shade.lerp(vec3(255., 243., 223.), light) + vec3(37., 26., 12.) * toward.powi(4);
            let alpha = 1. - (-density * 125. * step).exp();
            result += trans * alpha * cloud_color.lerp(color, smooth(2., 16., t) * 0.94);
            trans *= 1. - alpha;
        }
        t += step;
    }
    result + trans * color
}
fn main() {
    let n = 1024;
    let mut img = RgbImage::new(n, n * 6);
    let row = n as usize * 3;
    std::thread::scope(|scope| {
        for (band, chunk) in img.as_mut().chunks_mut(row * n as usize / 4).enumerate() {
            scope.spawn(move || {
                let coord = |i: usize| (i as f32 + 0.5) * 2. / n as f32 - 1.;
                for (i, pixel) in chunk.chunks_exact_mut(3).enumerate() {
                    let x = i % n as usize;
                    let y = i / n as usize + (band % 4) * n as usize / 4;
                    let d = ray(band / 4, coord(x), coord(y));
                    pixel.copy_from_slice(&sky(d).to_array().map(|x| x.round() as u8));
                }
            });
        }
    });
    img.save("assets/textures/sky/aether-sky.png").unwrap();
}
