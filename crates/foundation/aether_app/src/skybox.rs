//! Convert the six stacked PNG faces before the camera first samples them.
use bevy::{
    core_pipeline::Skybox,
    prelude::*,
    render::render_resource::{TextureViewDescriptor, TextureViewDimension},
};

pub const DAY_BRIGHTNESS: f32 = 1000.;

#[derive(Component)]
pub struct CloudSky(Handle<Image>);

impl CloudSky {
    pub fn load(assets: &AssetServer) -> Self {
        Self(assets.load("textures/sky/aether-sky.png"))
    }
}

pub(super) fn prepare(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    cameras: Query<(Entity, &CloudSky), Without<Skybox>>,
) {
    for (camera, source) in &cameras {
        let Some(image) = images.get_mut(&source.0) else {
            continue;
        };
        if image.texture_descriptor.array_layer_count() == 1 {
            assert_eq!(
                image.height(),
                6 * image.width(),
                "Expected six square sky faces"
            );
            image
                .reinterpret_stacked_2d_as_array(6)
                .expect("2D sky atlas");
            image.texture_view_descriptor = Some(TextureViewDescriptor {
                dimension: Some(TextureViewDimension::Cube),
                ..default()
            });
        }
        commands
            .entity(camera)
            .insert(Skybox {
                image: source.0.clone(),
                brightness: DAY_BRIGHTNESS,
                ..default()
            })
            .remove::<CloudSky>();
    }
}
