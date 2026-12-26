mod render;
use aether_app::AetherAppPlugin;
#[cfg(test)]
use aether_sandbox::ITEMS;
use aether_sandbox::{
    Build, FirstPersonPlayer, Grid, controls, edit, grid, indicators, movement, ui,
};
use aether_voxels::{BlockKind, BlockKind::*, terrain, wind::WindPlugin};
use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};
pub fn configure(app: &mut App) {
    app.add_plugins(AetherAppPlugin {
        title: "Aether Isles — Skyforge",
    })
    .add_plugins((EguiPlugin::default(), WindPlugin))
    .add_plugins(aether_voxels::water::TilePlugin)
    .init_resource::<Build>()
    .add_plugins(aether_sandbox::profile::Diagnostics)
    .init_resource::<aether_voxels::immersion::Immersion>()
    .add_systems(Update, aether_voxels::water::animate.after(render::rebuild))
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (
            controls,
            aether_sandbox::flight::update,
            movement::drive,
            edit,
            aether_sandbox::flight::scan,
            render::rebuild,
            render::spin_rotors,
            render::bob,
            render::immersion,
            render::moorings,
            indicators,
        )
            .chain(),
    )
    .add_systems(EguiPrimaryContextPass, ui::draw)
    .add_systems(
        PostUpdate,
        aether_voxels::filtering::filter_voxel_textures.after(bevy::asset::AssetEventSystems),
    );
}

fn setup(
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut player = FirstPersonPlayer::default();
    player.pitch = 0.075;
    player.yaw = -std::f32::consts::FRAC_PI_2;
    commands.spawn((
        Camera3d::default(),
        aether_app::skybox::CloudSky::load(&assets),
        Transform::from_translation(grid::SPAWN).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            player.yaw,
            player.pitch,
            0.,
        )),
        player,
        movement::Motion::default(),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 11500.,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.97, -0.48, 0.)),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 560.,
        color: Color::srgb(0.82, 0.89, 1.),
        ..default()
    });
    grid::harbor(&mut commands);
    render::setup(
        &mut images,
        &mut commands,
        &assets,
        &mut meshes,
        &mut materials,
    );
}
pub fn run() {
    let mut app = App::new();
    configure(&mut app);
    app.run();
}

#[cfg(not(target_arch = "wasm32"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aether_register_game(app: *mut App) {
    let app = unsafe { app.as_mut() }.expect("game loader passed a null app pointer");
    configure(app);
}
