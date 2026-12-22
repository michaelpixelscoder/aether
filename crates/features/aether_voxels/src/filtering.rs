//! Runtime mipmaps for PNG materials. Bevy loads these as single-level images.
use bevy::{
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::TextureFormat,
};

pub fn filter_voxel_textures(
    mut events: MessageReader<AssetEvent<Image>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        let Some(path) = server.get_path(id) else {
            continue;
        };
        if !path.path().starts_with("voxel_materials") {
            continue;
        }
        // Run before render extraction. The existing event already invalidates the GPU copy.
        if let Some(image) = images.get_mut_untracked(id) {
            add_levels(image);
        }
    }
}

fn add_levels(image: &mut Image) {
    let desc = &mut image.texture_descriptor;
    let (mut width, mut height) = (desc.size.width as usize, desc.size.height as usize);
    if desc.mip_level_count != 1
        || desc.size.depth_or_array_layers != 1
        || !matches!(
            desc.format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
    {
        return;
    }
    let Some(data) = image.data.as_mut() else {
        return;
    };
    if data.len() != width * height * 4 {
        return;
    }
    let srgb = desc.format == TextureFormat::Rgba8UnormSrgb;
    // Keep filters within the atlas cell at the coarsest level. A 256px
    // board still occupies eight texels at level five.
    let mut offset = 0;
    while width >= 64
        && height >= 64
        && width % 2 == 0
        && height % 2 == 0
        && desc.mip_level_count < 6
    {
        let next = data.len();
        data.reserve(width * height);
        for y in (0..height).step_by(2) {
            for x in (0..width).step_by(2) {
                let i = offset + (y * width + x) * 4;
                for c in 0..4 {
                    let j = i + c;
                    let samples = [
                        data[j],
                        data[j + 4],
                        data[j + width * 4],
                        data[j + width * 4 + 4],
                    ];
                    let value = if srgb && c < 3 {
                        // Gamma-2 approximation for color. Packed channels
                        // and normal components must stay linear.
                        let sum = samples
                            .map(|a| u32::from(a).pow(2))
                            .into_iter()
                            .sum::<u32>();
                        (sum as f32 * 0.25).sqrt().round() as u8
                    } else {
                        ((samples.map(u16::from).into_iter().sum::<u16>() + 2) / 4) as u8
                    };
                    data.push(value);
                }
            }
        }
        offset = next;
        width /= 2;
        height /= 2;
        desc.mip_level_count += 1;
    }
    if desc.mip_level_count > 1 {
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mip_chain_keeps_base_and_averages_linear_channels_once() {
        let mut image = Image::default();
        image.texture_descriptor.size.width = 128;
        image.texture_descriptor.size.height = 128;
        image.texture_descriptor.format = TextureFormat::Rgba8Unorm;
        image.data = Some([0, 8, 0, 255, 200, 8, 0, 255].repeat(128 * 64));
        add_levels(&mut image);
        add_levels(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 3);
        let data = image.data.unwrap();
        assert_eq!(data.len(), 4 * (128 * 128 + 64 * 64 + 32 * 32));
        assert_eq!(&data[data.len() - 4..], &[100, 8, 0, 255]);
    }
}
