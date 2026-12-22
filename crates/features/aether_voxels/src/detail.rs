//! Neutral modulation maps for tinted materials without authored image files.
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Detail {
    Brass,
    Crystal,
    Rope,
    Lantern,
    Water,
    Foam,
    Plaster,
    Foliage,
    Flower,
}

impl Detail {
    pub fn image(self) -> Image {
        let pixels = (0..4096u32)
            .flat_map(|i| {
                let (x, y) = (i % 64, i / 64);
                let noise = |a: u32, b: u32| (a * 137 + b * 179 + a * b * 43) % 31;
                let (u, v) = ((x as f32 + 0.5) / 64., (y as f32 + 0.5) / 64.);
                let wave = (std::f32::consts::TAU
                    * (v * 4. + 0.19 * (u * std::f32::consts::TAU).sin()))
                .cos();
                let r = Vec2::new(u - 0.5, v - 0.5).length();
                let value = match self {
                    Self::Brass => 213 + noise(x / 16, y) + noise(x / 4, y) / 3,
                    Self::Crystal => {
                        if (x + y * 2) % 32 < 2 {
                            255
                        } else {
                            185 + (x + y * 2) % 32 * 2
                        }
                    }
                    Self::Rope => 157 + ((x + 2 * y) % 16).min(16 - (x + 2 * y) % 16) * 12,
                    Self::Lantern => (255. - 145. * r * r) as u32,
                    Self::Water => (221. + 25. * wave) as u32 + noise(x / 8, y / 2) / 4,
                    Self::Foam => {
                        if noise(x / 4, y / 4) < 5 {
                            174
                        } else {
                            242 + noise(x, y) / 3
                        }
                    }
                    Self::Plaster => 212 + noise(x / 3, y / 3) + noise(x, y) / 3,
                    Self::Foliage => 184 + noise(x / 8, y / 8) * 2 + noise(x / 3, y / 3) / 3,
                    Self::Flower => (225. + 29. * (r * 20.).cos()) as u32,
                } as u8;
                [value, value, value, 255]
            })
            .collect();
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
    }
}
