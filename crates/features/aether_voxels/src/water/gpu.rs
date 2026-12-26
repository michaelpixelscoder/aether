//! Static plate vertices. Only the time epoch changes after upload.
use super::{Layer, STEP, THICKNESS};
use bevy::{
    asset::{load_internal_asset, uuid_handle},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

const SHADER: Handle<Shader> = uuid_handle!("9e8561fc-389d-4202-bbb6-0d49a121dfc0");
#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct Waves {
    #[uniform(100)]
    params: Vec4,
}
impl MaterialExtension for Waves {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}
type Surface = ExtendedMaterial<StandardMaterial, Waves>;
pub struct TilePlugin;
impl Plugin for TilePlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, SHADER, "tiles.wgsl", Shader::from_wgsl);
        app.add_plugins(MaterialPlugin::<Surface>::default())
            .add_systems(PostUpdate, bind);
    }
}
#[derive(Component)]
pub struct TileSurface(pub Handle<Image>);
fn bind(
    mut commands: Commands,
    pending: Query<(Entity, &TileSurface), Added<TileSurface>>,
    time: Res<Time>,
    mut assets: ResMut<Assets<Surface>>,
    mut shared: Local<Option<Handle<Surface>>>,
) {
    // All sheets use the same procedural ripple texture. Globals wrap hourly,
    // while arrival and the CPU curtain lip use absolute simulation seconds.
    let epoch = (time.elapsed_secs_f64() / time.wrap_period().as_secs_f64()).floor() as f32
        * time.wrap_period().as_secs_f32();
    for (id, texture) in &pending {
        let handle = shared.get_or_insert_with(|| {
            assets.add(ExtendedMaterial {
                base: StandardMaterial {
                    base_color_texture: Some(texture.0.clone()),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    ..default()
                },
                extension: Waves {
                    params: Vec4::new(STEP, THICKNESS, epoch, 0.),
                },
            })
        });
        commands.entity(id).insert(MeshMaterial3d(handle.clone()));
    }
    if let Some(h) = shared.as_ref()
        && assets.get(h).is_some_and(|s| s.extension.params.z != epoch)
    {
        assets.get_mut(h).unwrap().extension.params.z = epoch;
    }
}
impl Layer {
    pub fn spawn_surface(
        &self,
        commands: &mut Commands,
        parent: Entity,
        meshes: &mut Assets<Mesh>,
        texture: &Handle<Image>,
        marker: impl Bundle,
    ) -> bool {
        let Self::Surface(tiles) = self else {
            return false;
        };
        if tiles.is_empty() {
            return true;
        }
        let mut batch = crate::surface::SurfaceBatch::default();
        for tile in tiles {
            let base = batch.positions.len() as u32;
            // Each vertex carries the same pivot and wave data. UV and the
            // third normal component identify its corner and underside.
            for bottom in [0., 1.] {
                batch.positions.extend([tile.center.to_array(); 4]);
                batch
                    .normals
                    .extend([[tile.slope.x, tile.slope.y, bottom]; 4]);
                batch
                    .colors
                    .extend([[tile.seed, tile.foam, tile.depth, tile.arrival]; 4]);
                batch.uvs.extend([[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
            }
            batch
                .indices
                .extend([0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7].map(|i| base + i));
            for j in 0..4 {
                let a = base + j;
                let b = base + (j + 1) % 4;
                batch.indices.extend([a, a + 4, b + 4, a, b + 4, b]);
            }
        }
        commands.spawn((
            marker,
            ChildOf(parent),
            bevy::camera::visibility::NoFrustumCulling,
            TileSurface(texture.clone()),
            Mesh3d(meshes.add(batch.into_mesh())),
        ));
        true
    }
}
