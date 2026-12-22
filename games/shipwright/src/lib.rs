mod cloudrunner;
mod fittings;
mod terrain;

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, path::Path};

use aether_app::AetherAppPlugin;
use aether_voxels::surface::GrainAxis;
use aether_voxels::{
    VoxelWorld as AetherVoxelWorld, greedy_mesh_filtered,
    surface::{
        SurfaceBatch, SurfaceMaterial, WOOD, board_surfaces, border_material, brass_material,
        inspect_surfaces,
    },
};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

const NAVY: Color = Color::srgb(0.025, 0.055, 0.095);
const PANEL: Color = Color::srgba(0.025, 0.055, 0.095, 0.96);
const BRASS: Color = Color::srgb(0.78, 0.55, 0.23);
const PARCHMENT: Color = Color::srgb(0.96, 0.87, 0.68);
const VIOLET: Color = Color::srgb(0.55, 0.25, 0.94);
#[cfg(any(test, not(target_arch = "wasm32")))]
const BLUEPRINT_FILE: &str = "shipwright-ship.vox";

pub fn configure(app: &mut App) {
    app.add_plugins(AetherAppPlugin {
        title: "Aether Shipwright",
    })
    .insert_resource(ClearColor(Color::NONE))
    .insert_resource(EditorState::default())
    .insert_resource(BlueprintStatus::default())
    .insert_resource(DebugState::default())
    .insert_resource(new_ship_world())
    .add_systems(Startup, setup)
    .add_systems(
        PostUpdate,
        aether_voxels::filtering::filter_voxel_textures.after(bevy::asset::AssetEventSystems),
    )
    .add_systems(
        Update,
        (
            material_buttons,
            action_buttons,
            keyboard_shortcuts,
            orbit_camera,
            update_hover,
            edit_voxels,
            sync_voxel_scene,
            sync_hud,
            style_buttons,
        )
            .chain(),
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum BlockKind {
    #[default]
    WoodenPlank,
    Stone,
    Grass,
    Iron,
    Glass,
    Dirt,
    StoneWall,
    BrickWall,
    Trunk,
    Branch,
    ReinforcedWood,
    ReinforcedStone,
    Canvas,
    Brass,
    Crystal,
    Lantern,
    Rope,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TechMapView {
    #[default]
    BaseColor,
    Height,
    Normal,
    AmbientOcclusion,
    Orm,
    EndGrain,
}

impl TechMapView {
    fn next(self) -> Self {
        match self {
            Self::BaseColor => Self::Height,
            Self::Height => Self::Normal,
            Self::Normal => Self::AmbientOcclusion,
            Self::AmbientOcclusion => Self::Orm,
            Self::Orm => Self::EndGrain,
            Self::EndGrain => Self::BaseColor,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::BaseColor => "Base color",
            Self::Height => "Height",
            Self::Normal => "Normal",
            Self::AmbientOcclusion => "Ambient occlusion",
            Self::Orm => "ORM",
            Self::EndGrain => "End grain",
        }
    }

    fn texture_path(self) -> &'static str {
        match self {
            Self::BaseColor => "voxel_materials/wooden_plank/textures/walnut/base_color.png",
            Self::Height => "voxel_materials/wooden_plank/textures/walnut/height.png",
            Self::Normal => "voxel_materials/wooden_plank/textures/walnut/normal.png",
            Self::AmbientOcclusion => "voxel_materials/wooden_plank/textures/walnut/ao.png",
            Self::Orm => "voxel_materials/wooden_plank/textures/walnut/orm.png",
            Self::EndGrain => "voxel_materials/wooden_plank/textures/end_grain.png",
        }
    }
}

type Block = SurfaceMaterial<BlockKind>;
type VoxelWorld = AetherVoxelWorld<Block>;

#[cfg(any(test, not(target_arch = "wasm32")))]
fn blueprint_index(block: Block) -> u8 {
    // Preserve the five original colors and the existing oriented plank IDs.
    match (block.kind, block.axis) {
        (BlockKind::WoodenPlank, GrainAxis::Y) => 6,
        (BlockKind::WoodenPlank, GrainAxis::Z) => 7,
        (k, GrainAxis::X) if (k as u8) < 5 => k as u8 + 1,
        (k, axis) => 8 + 3 * k as u8 + axis as u8,
    }
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn blueprint_block(value: u8) -> Block {
    match value {
        1..=5 => BlockKind::ALL[value as usize - 1].into(),
        6 | 7 => Block {
            kind: BlockKind::WoodenPlank,
            axis: if value == 6 {
                GrainAxis::Y
            } else {
                GrainAxis::Z
            },
        },
        8..=58 => Block {
            kind: BlockKind::ALL[((value - 8) / 3) as usize],
            axis: [GrainAxis::X, GrainAxis::Y, GrainAxis::Z][((value - 8) % 3) as usize],
        },
        _ => BlockKind::WoodenPlank.into(),
    }
}

impl BlockKind {
    const ALL: [Self; 17] = [
        Self::WoodenPlank,
        Self::Stone,
        Self::Grass,
        Self::Iron,
        Self::Glass,
        Self::Dirt,
        Self::StoneWall,
        Self::BrickWall,
        Self::Trunk,
        Self::Branch,
        Self::ReinforcedWood,
        Self::ReinforcedStone,
        Self::Canvas,
        Self::Brass,
        Self::Crystal,
        Self::Lantern,
        Self::Rope,
    ];
    const KEYS: [KeyCode; 17] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
        KeyCode::Minus,
        KeyCode::Equal,
        KeyCode::KeyC,
        KeyCode::KeyG,
        KeyCode::KeyV,
        KeyCode::KeyL,
        KeyCode::KeyT,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::WoodenPlank => "Wooden plank",
            Self::Stone => "Natural stone",
            Self::Dirt => "Dirt",
            Self::StoneWall => "Stone wall",
            Self::BrickWall => "Brick wall",
            Self::Trunk => "Tree trunk",
            Self::Branch => "Branch",
            Self::ReinforcedWood => "Reinforced wood",
            Self::ReinforcedStone => "Reinforced stone wall",
            Self::Grass => "Grass",
            Self::Iron => "Iron",
            Self::Glass => "Glass",
            Self::Canvas => "Navy canvas",
            Self::Brass => "Brass",
            Self::Crystal => "Aether crystal",
            Self::Lantern => "Lantern",
            Self::Rope => "Rope",
        }
    }

    fn color(self) -> Color {
        match self {
            Self::WoodenPlank => Color::srgb(0.34, 0.17, 0.075),
            Self::Dirt => Color::srgb(0.52, 0.27, 0.12),
            Self::StoneWall => Color::srgb(0.63, 0.59, 0.55),
            Self::BrickWall => Color::srgb(0.77, 0.30, 0.15),
            Self::Trunk => Color::srgb(0.27, 0.12, 0.055),
            Self::Branch => Color::srgb(0.66, 0.36, 0.17),
            Self::ReinforcedWood => Color::srgb(0.48, 0.30, 0.20),
            Self::ReinforcedStone => Color::srgb(0.33, 0.38, 0.42),
            Self::Stone => Color::srgb(0.40, 0.43, 0.46),
            Self::Grass => Color::srgb(0.28, 0.48, 0.16),
            Self::Iron => Color::srgb(0.24, 0.28, 0.34),
            Self::Canvas => Color::srgb(0.038, 0.078, 0.205),
            Self::Brass => Color::srgb(0.89, 0.57, 0.19),
            Self::Crystal => Color::srgb(0.36, 0.045, 0.85),
            Self::Rope => Color::srgb(0.54, 0.33, 0.13),
            Self::Lantern => Color::srgb(1., 0.63, 0.17),
            Self::Glass => Color::srgba(0.38, 0.72, 0.82, 0.46),
        }
    }
}

fn new_ship_world() -> VoxelWorld {
    cloudrunner::build()
}

#[derive(Clone)]
enum Edit {
    Rotate(IVec3, Block, Block),
    Place(IVec3, Block),
    Remove(IVec3, Block),
}

#[derive(Resource)]
struct EditorState {
    material: BlockKind,
    hover: Option<Hit>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    drag_distance: f32,
    rotate_click: bool,
}

#[derive(Resource, Default)]
struct BlueprintStatus(String);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DebugState {
    samples: bool,
    topology: bool,
    uv_view: bool,
    wireframe: bool,
    tech_map: TechMapView,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            material: BlockKind::WoodenPlank,
            hover: None,
            undo: Vec::new(),
            redo: Vec::new(),
            drag_distance: 0.0,
            rotate_click: false,
        }
    }
}

#[derive(Clone, Copy)]
struct Hit {
    cell: IVec3,
    normal: IVec3,
}

#[derive(Component)]
struct VoxelEntity;

#[derive(Component)]
struct WireframeEntity;

#[derive(Component)]
struct HoverGhost;

const SHIP_FOV: f32 = 0.55;
const SKY_DISTANCE: f32 = 475.;
#[derive(Component)]
struct SkyBackdrop;

#[derive(Component)]
struct OrbitCamera {
    yaw: f32,
    pitch: f32,
    radius: f32,
    target_radius: f32,
    center: Vec3,
}

#[derive(Component)]
struct ShipName;

#[derive(Component)]
struct MaterialButton(BlockKind);

#[derive(Component, Clone, Copy)]
enum ActionButton {
    Undo,
    Redo,
    New,
    Import,
    Export,
    ToggleUvDebug,
    ToggleTopology,
    ToggleWireframe,
    CycleTechMap,
    Capture,
}

#[derive(Component)]
struct CountText;

#[derive(Component)]
struct MaterialText;

#[derive(Component)]
struct HelpText;

#[derive(Component)]
struct BlueprintStatusText;

#[derive(Component)]
struct DebugStatusText;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
) {
    commands
        .spawn((
            Camera3d::default(),
            Projection::Perspective(PerspectiveProjection {
                fov: SHIP_FOV,
                ..default()
            }),
            Transform::from_xyz(8.5, 7.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
            OrbitCamera {
                yaw: -0.63,
                pitch: -0.135,
                radius: 117.0,
                target_radius: 117.0,
                center: Vec3::new(-3., 21.5, 0.),
            },
        ))
        .with_child((
            SkyBackdrop,
            bevy::light::NotShadowCaster,
            Mesh3d(meshes.add(Rectangle::new(1., 1.))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(assets.load("textures/shipwright/sky.png")),
                unlit: true,
                ..default()
            })),
            Transform::from_xyz(0., 0., -SKY_DISTANCE),
        ))
        .with_child((
            PointLight {
                color: Color::srgb(0.94, 0.94, 1.0),
                intensity: 840_000.0,
                range: 42.0,
                radius: 7.0,
                shadows_enabled: false,
                ..default()
            },
            // A broad camera-relative fill keeps the far side readable throughout orbiting.
            Transform::from_xyz(-3.5, 4.0, 2.0),
        ));

    commands.spawn((
        DirectionalLight {
            illuminance: 11_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.11, -0.26, 0.0)),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.62, 0.71, 0.86),
        brightness: 620.0,
        affects_lightmapped_meshes: true,
    });

    commands.insert_resource(fittings::Maps::new(&mut images));
    let grid_texture = images.add(make_grid_texture());
    let grid_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.3, 0.58, 0.75, 0.17),
        base_color_texture: Some(grid_texture),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        unlit: true,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(42.0, 42.0))),
        MeshMaterial3d(grid_material),
        Transform::from_xyz(0.0, -0.505, 0.0),
    ));

    let ghost_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.25, 0.94, 0.38),
        emissive: LinearRgba::new(0.4, 0.08, 1.0, 1.0),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::from_size(Vec3::splat(1.025)))),
        MeshMaterial3d(ghost_material),
        Transform::from_xyz(0.0, 1.0, 0.0),
        Visibility::Hidden,
        HoverGhost,
    ));

    spawn_ui(&mut commands);
}

fn make_grid_texture() -> Image {
    const SIZE: u32 = 512;
    const CELL: u32 = 32;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let major = x % (CELL * 5) < 2 || y % (CELL * 5) < 2;
            let minor = x % CELL < 1 || y % CELL < 1;
            let rgba = if major {
                [157, 214, 240, 170]
            } else if minor {
                [116, 177, 205, 88]
            } else {
                [0, 0, 0, 0]
            };
            pixels.extend_from_slice(&rgba);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[derive(Component)]
struct EditorPanel;

fn spawn_ui(commands: &mut Commands) {
    commands
        .spawn((EditorPanel,
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    height: px(76),
                    width: percent(100),
                    padding: UiRect::horizontal(px(24)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    border: UiRect::bottom(px(2)),
                    ..default()
                },
                BackgroundColor(NAVY),
                BorderColor::all(BRASS),
            ))
            .with_children(|bar| {
                bar.spawn((
                    Text::new("AETHER SHIPWRIGHT"),
                    TextFont::from_font_size(28.0),
                    TextColor(PARCHMENT),
                ));
                bar.spawn((
                    ShipName,Text::new("CLOUDRUNNER"),
                    TextFont::from_font_size(14.0),
                    TextColor(Color::srgb(0.70, 0.76, 0.82)),
                ));
                bar.spawn(Node {
                    column_gap: px(10),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|actions| {
                    spawn_action(actions, "Undo", ActionButton::Undo, false);
                    spawn_action(actions, "Redo", ActionButton::Redo, false);
                    spawn_action(actions, "New", ActionButton::New, false);
                    spawn_action(actions, "Import", ActionButton::Import, false);
                    spawn_action(actions, "Export", ActionButton::Export, true);
                    spawn_action(actions, "Capture", ActionButton::Capture, true);
                });
            });

            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: px(18),
                    top: px(406),
                    width: px(250),
                    padding: UiRect::all(px(10)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(8),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(Color::srgb(0.25, 0.55, 0.72)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::new("DEBUG RENDER"),
                    TextFont::from_font_size(13.0),
                    TextColor(Color::srgb(0.45, 0.78, 1.0)),
                ));
                panel.spawn(Node { column_gap: px(8), ..default() }).with_children(|row| {
                    spawn_action(row, "UV zones", ActionButton::ToggleUvDebug, false);
                    spawn_action(row, "Wireframe", ActionButton::ToggleWireframe, false);
                });
                panel.spawn(Node { column_gap: px(8), ..default() }).with_children(|row| {
                    spawn_action(row, "Next map", ActionButton::CycleTechMap, false);
                    spawn_action(row, "Surface", ActionButton::ToggleTopology, false);
                });
                panel.spawn((
                    Text::new("UV: off · Wire: off · Map: Base color"),
                    TextFont::from_font_size(12.0),
                    TextColor(Color::srgb(0.68, 0.76, 0.84)),
                    DebugStatusText,
                ));
            });

            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(18),
                    top: px(94),
                    width: px(284),
                    padding: UiRect::all(px(12)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(BRASS),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::new("BLOCKS"),
                    TextFont::from_font_size(13.0),
                    TextColor(BRASS),
                ));
                for kind in BlockKind::ALL {
                    panel
                        .spawn((
                            Button,
                            MaterialButton(kind),
                            Node {
                                height: px(26),
                                width: percent(100),
                                padding: UiRect::horizontal(px(8)),
                                align_items: AlignItems::Center,
                                column_gap: px(8),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(6)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.045, 0.085, 0.13)),
                            BorderColor::all(Color::srgb(0.18, 0.26, 0.34)),
                        ))
                        .with_children(|button| {
                            button.spawn((
                                Node {
                                    width: px(21),
                                    height: px(21),
                                    border: UiRect::all(px(2)),
                                    border_radius: BorderRadius::all(px(4)),
                                    ..default()
                                },
                                BackgroundColor(kind.color()),
                                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.22)),
                            ));
                            button.spawn((
                                Text::new(format!("{}  {}", b"1234567890-=CGVLT"[kind as usize] as char, kind.name())),
                                TextFont::from_font_size(14.0),
                                TextColor(Color::WHITE),
                            ));
                        });
                }
            });

            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: px(18),
                    top: px(94),
                    width: px(250),
                    padding: UiRect::all(px(18)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(8),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(BRASS),
            ))
            .with_children(|panel| {
                panel.spawn((Text::new("SHIP STATUS"), TextFont::from_font_size(13.0), TextColor(BRASS)));
                panel.spawn((Text::new("1 voxel"), TextFont::from_font_size(25.0), TextColor(PARCHMENT), CountText));
                panel.spawn((Text::new("Selected: Wooden plank"), TextFont::from_font_size(16.0), TextColor(Color::WHITE), MaterialText));
                panel.spawn((
                    Text::new("Blueprint ready"),
                    TextFont::from_font_size(13.0),
                    TextColor(Color::srgb(0.65, 0.72, 0.79)),
                    BlueprintStatusText,
                ));
                panel.spawn((
                    Text::new("R + click   Cycle axis\nClick       Inherit axis\nShift-click Remove\nDrag        Orbit\nShift-drag  Pan\nWheel       Zoom\nB Surface | H Hide UI\nM Material samples"),
                    TextFont::from_font_size(14.0),
                    TextColor(Color::srgb(0.65, 0.72, 0.79)),
                    HelpText,
                ));
            });

            root.spawn((
                Node {
                    align_self: AlignSelf::Center,
                    margin: UiRect::bottom(px(18)),
                    padding: UiRect::axes(px(20), px(10)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(22)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(Color::srgba(0.78, 0.55, 0.23, 0.7)),
                Pickable::IGNORE,
            ))
            .with_child((
                Text::new("Click to build    R + click to rotate    Shift-click to remove    Ctrl Z to undo"),
                TextFont::from_font_size(13.0),
                TextColor(Color::srgb(0.75, 0.79, 0.83)),
            ));
        });
}

fn spawn_action(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    action: ActionButton,
    primary: bool,
) {
    parent
        .spawn((
            Button,
            action,
            Node {
                min_width: px(if primary { 112 } else { 72 }),
                height: px(40),
                padding: UiRect::horizontal(px(14)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(if primary {
                VIOLET
            } else {
                Color::srgb(0.06, 0.10, 0.15)
            }),
            BorderColor::all(if primary {
                PARCHMENT
            } else {
                Color::srgb(0.22, 0.29, 0.36)
            }),
        ))
        .with_child((
            Text::new(label),
            TextFont::from_font_size(15.0),
            TextColor(Color::WHITE),
        ));
}

fn material_buttons(
    interactions: Query<(&Interaction, &MaterialButton), Changed<Interaction>>,
    mut editor: ResMut<EditorState>,
) {
    for (interaction, button) in &interactions {
        if *interaction == Interaction::Pressed {
            editor.material = button.0;
        }
    }
}

fn action_buttons(
    interactions: Query<(&Interaction, &ActionButton), Changed<Interaction>>,
    mut world: ResMut<VoxelWorld>,
    mut editor: ResMut<EditorState>,
    mut blueprint_status: ResMut<BlueprintStatus>,
    mut camera: Query<&mut OrbitCamera>,
    mut name: Query<&mut Text, With<ShipName>>,
    mut debug: ResMut<DebugState>,
) {
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        if debug.samples
            && matches!(
                action,
                ActionButton::Undo
                    | ActionButton::Redo
                    | ActionButton::New
                    | ActionButton::Import
                    | ActionButton::Export
            )
        {
            continue;
        }
        let before = world.revision;
        match action {
            ActionButton::Undo => undo(&mut world, &mut editor),
            ActionButton::Redo => redo(&mut world, &mut editor),
            ActionButton::New => {
                world.blocks.clear();
                world
                    .blocks
                    .insert(IVec3::ZERO, BlockKind::WoodenPlank.into());
                world.revision += 1;
                editor.undo.clear();
                editor.redo.clear();
                blueprint_status.0 = "New empty ship".into();
            }
            ActionButton::Export => export_blueprint(&world, &mut blueprint_status),
            ActionButton::Import => {
                import_blueprint(&mut world, &mut editor, &mut blueprint_status)
            }
            ActionButton::ToggleUvDebug => debug.uv_view = !debug.uv_view,
            ActionButton::ToggleTopology => debug.topology = !debug.topology,
            ActionButton::ToggleWireframe => debug.wireframe = !debug.wireframe,
            ActionButton::CycleTechMap => debug.tech_map = debug.tech_map.next(),
            ActionButton::Capture => {}
        }
        if matches!(action, ActionButton::New | ActionButton::Import) && before != world.revision {
            if let Ok(mut title) = name.single_mut() {
                **title = if matches!(action, ActionButton::New) {
                    "UNTITLED SHIP"
                } else {
                    "IMPORTED SHIP"
                }
                .into();
            }
            if let Ok(mut orbit) = camera.single_mut() {
                let (mut lo, mut hi) = (IVec3::MAX, IVec3::MIN);
                for &p in world.blocks.keys() {
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                orbit.center = (lo + hi).as_vec3() * 0.5;
                orbit.target_radius = ((hi - lo).as_vec3().length() * 1.55).clamp(12., 210.);
                orbit.radius = orbit.target_radius;
            }
        }
    }
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend(value.to_le_bytes());
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, String> {
    let end = offset.checked_add(4).ok_or("VOX offset overflow")?;
    let chunk = bytes
        .get(*offset..end)
        .ok_or("unexpected end of VOX file")?;
    *offset = end;
    Ok(u32::from_le_bytes(chunk.try_into().expect("four bytes")))
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn serialize_blueprint(world: &VoxelWorld) -> Result<Vec<u8>, String> {
    let mut blocks = world.blocks.iter().collect::<Vec<_>>();
    blocks.sort_by_key(|(cell, _)| (cell.x, cell.y, cell.z));
    let min = blocks
        .iter()
        .map(|(cell, _)| **cell)
        .reduce(|a, b| a.min(b))
        .ok_or("cannot export an empty ship")?;
    let max = blocks
        .iter()
        .map(|(cell, _)| **cell)
        .reduce(|a, b| a.max(b))
        .expect("non-empty blocks");
    let size = max - min + IVec3::ONE;
    if size.x > 256 || size.y > 256 || size.z > 256 {
        return Err("MagicaVoxel .vox export supports a maximum 256×256×256 model".into());
    }
    let mut size_chunk = Vec::new();
    for value in [size.x, size.y, size.z] {
        write_u32(&mut size_chunk, value as u32);
    }
    let mut xyzi_chunk = Vec::with_capacity(4 + blocks.len() * 4);
    write_u32(&mut xyzi_chunk, blocks.len() as u32);
    for (cell, kind) in blocks {
        let local = *cell - min;
        xyzi_chunk.extend([
            local.x as u8,
            local.y as u8,
            local.z as u8,
            blueprint_index(*kind),
        ]);
    }
    let mut children = Vec::new();
    for (id, content) in [(b"SIZE", size_chunk), (b"XYZI", xyzi_chunk)] {
        children.extend(id);
        write_u32(&mut children, content.len() as u32);
        write_u32(&mut children, 0);
        children.extend(content);
    }
    let mut output = Vec::with_capacity(20 + children.len());
    output.extend(b"VOX ");
    write_u32(&mut output, 150);
    output.extend(b"MAIN");
    write_u32(&mut output, 0);
    write_u32(&mut output, children.len() as u32);
    output.extend(children);
    Ok(output)
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn parse_blueprint(bytes: &[u8]) -> Result<HashMap<IVec3, Block>, String> {
    if bytes.get(0..4) != Some(b"VOX ") {
        return Err("expected MagicaVoxel `VOX ` header".into());
    }
    let mut offset = 4;
    let version = read_u32(bytes, &mut offset)?;
    if version < 150 {
        return Err(format!("unsupported VOX version {version}"));
    }
    if bytes.get(offset..offset + 4) != Some(b"MAIN") {
        return Err("missing MAIN VOX chunk".into());
    }
    offset += 4;
    let main_content = read_u32(bytes, &mut offset)? as usize;
    let main_children = read_u32(bytes, &mut offset)? as usize;
    offset = offset
        .checked_add(main_content)
        .ok_or("invalid MAIN chunk")?;
    let end = offset
        .checked_add(main_children)
        .ok_or("invalid MAIN child length")?
        .min(bytes.len());
    let mut size = None;
    let mut voxels = None;
    while offset < end {
        let id = bytes
            .get(offset..offset + 4)
            .ok_or("truncated VOX chunk id")?;
        offset += 4;
        let content_len = read_u32(bytes, &mut offset)? as usize;
        let child_len = read_u32(bytes, &mut offset)? as usize;
        let content_end = offset
            .checked_add(content_len)
            .ok_or("invalid VOX content length")?;
        let content = bytes
            .get(offset..content_end)
            .ok_or("truncated VOX content")?;
        if id == b"SIZE" && content.len() >= 12 {
            let mut cursor = 0;
            size = Some(IVec3::new(
                read_u32(content, &mut cursor)? as i32,
                read_u32(content, &mut cursor)? as i32,
                read_u32(content, &mut cursor)? as i32,
            ));
        } else if id == b"XYZI" && content.len() >= 4 {
            let mut cursor = 0;
            let count = read_u32(content, &mut cursor)? as usize;
            if content.len() < 4 + count * 4 {
                return Err("truncated XYZI voxel list".into());
            }
            voxels = Some(content[4..4 + count * 4].to_vec());
        }
        offset = content_end
            .checked_add(child_len)
            .ok_or("invalid VOX child length")?;
    }
    let size = size.ok_or("VOX file has no SIZE chunk")?;
    let voxels = voxels.ok_or("VOX file has no XYZI chunk")?;
    if size.x <= 0 || size.y <= 0 || size.z <= 0 || size.x > 256 || size.y > 256 || size.z > 256 {
        return Err("VOX dimensions must be in 1..=256".into());
    }
    let mut blocks = HashMap::new();
    for voxel in voxels.chunks_exact(4) {
        let cell = IVec3::new(
            voxel[0] as i32 - size.x / 2,
            voxel[1] as i32,
            voxel[2] as i32 - size.z / 2,
        );
        blocks.insert(cell, blueprint_block(voxel[3]));
    }
    if blocks.is_empty() {
        return Err("blueprint contains no voxels".into());
    }
    Ok(blocks)
}

#[cfg(not(target_arch = "wasm32"))]
fn export_blueprint(world: &VoxelWorld, status: &mut BlueprintStatus) {
    match serialize_blueprint(world)
        .and_then(|bytes| fs::write(BLUEPRINT_FILE, bytes).map_err(|error| error.to_string()))
    {
        Ok(()) => status.0 = format!("Exported {} voxels to {BLUEPRINT_FILE}", world.blocks.len()),
        Err(error) => status.0 = format!("Export failed: {error}"),
    }
}

#[cfg(target_arch = "wasm32")]
fn export_blueprint(_world: &VoxelWorld, status: &mut BlueprintStatus) {
    status.0 = "Export is available in the native Shipwright build".into();
}

#[cfg(not(target_arch = "wasm32"))]
fn import_blueprint(
    world: &mut VoxelWorld,
    editor: &mut EditorState,
    status: &mut BlueprintStatus,
) {
    match fs::read(BLUEPRINT_FILE)
        .map_err(|error| error.to_string())
        .and_then(|bytes| parse_blueprint(&bytes))
    {
        Ok(blocks) => {
            let count = blocks.len();
            world.blocks = blocks;
            world.revision += 1;
            editor.undo.clear();
            editor.redo.clear();
            status.0 = format!("Imported {count} voxels from {BLUEPRINT_FILE}");
        }
        Err(error) => status.0 = format!("Import failed: {error}"),
    }
}

#[cfg(target_arch = "wasm32")]
fn import_blueprint(
    _world: &mut VoxelWorld,
    _editor: &mut EditorState,
    status: &mut BlueprintStatus,
) {
    status.0 = "Import is available in the native Shipwright build".into();
}

fn keyboard_shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<VoxelWorld>,
    mut editor: ResMut<EditorState>,
    mut debug: ResMut<DebugState>,
    mut panel: Query<&mut Visibility, With<EditorPanel>>,
) {
    if keys.just_pressed(KeyCode::KeyM) {
        debug.samples = !debug.samples;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        debug.topology = !debug.topology;
    }
    if keys.just_pressed(KeyCode::KeyH) {
        if let Ok(mut visibility) = panel.single_mut() {
            *visibility = if *visibility == Visibility::Hidden {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
    for (key, kind) in BlockKind::KEYS.into_iter().zip(BlockKind::ALL) {
        if keys.just_pressed(key) {
            editor.material = kind;
        }
    }
    let control = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if !debug.samples && control && keys.just_pressed(KeyCode::KeyZ) {
        if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
            redo(&mut world, &mut editor);
        } else {
            undo(&mut world, &mut editor);
        }
    }
}

fn undo(world: &mut VoxelWorld, editor: &mut EditorState) {
    if let Some(edit) = editor.undo.pop() {
        match edit {
            Edit::Rotate(cell, before, after) => {
                world.blocks.insert(cell, before);
                editor.redo.push(Edit::Rotate(cell, before, after));
            }
            Edit::Place(cell, kind) => {
                world.blocks.remove(&cell);
                editor.redo.push(Edit::Place(cell, kind));
            }
            Edit::Remove(cell, kind) => {
                world.blocks.insert(cell, kind);
                editor.redo.push(Edit::Remove(cell, kind));
            }
        }
        world.revision += 1;
    }
}

fn redo(world: &mut VoxelWorld, editor: &mut EditorState) {
    if let Some(edit) = editor.redo.pop() {
        match edit {
            Edit::Rotate(cell, before, after) => {
                world.blocks.insert(cell, after);
                editor.undo.push(Edit::Rotate(cell, before, after));
            }
            Edit::Place(cell, kind) => {
                world.blocks.insert(cell, kind);
                editor.undo.push(Edit::Place(cell, kind));
            }
            Edit::Remove(cell, kind) => {
                world.blocks.remove(&cell);
                editor.undo.push(Edit::Remove(cell, kind));
            }
        }
        world.revision += 1;
    }
}

fn cursor_in_viewport(window: &Window) -> bool {
    window.cursor_position().is_some_and(|p| {
        p.x > 310.0 && p.x < window.width() - 285.0 && p.y > 78.0 && p.y < window.height() - 58.0
    })
}

fn orbit_camera(
    debug: Res<DebugState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    mut editor: ResMut<EditorState>,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform)>,
    mut backdrop: Query<&mut Transform, (With<SkyBackdrop>, Without<OrbitCamera>)>,
    time: Res<Time>,
) {
    let Ok(window) = windows.single() else { return };
    // Fit the painted sky to the frustum, preserving its aspect on resize.
    if let Ok(mut sky) = backdrop.single_mut() {
        let aspect = window.width() / window.height().max(1.);
        let height = 2. * SKY_DISTANCE * (SHIP_FOV * 0.5).tan() * 1.002;
        let width = height * aspect.max(16. / 9.);
        sky.scale = Vec3::new(width, width * 9. / 16., 1.);
    }
    let delta = motion.read().map(|event| event.delta).sum::<Vec2>();
    if buttons.just_pressed(MouseButton::Left) {
        editor.drag_distance = 0.0;
        editor.rotate_click = keys.pressed(KeyCode::KeyR);
    }
    if buttons.pressed(MouseButton::Left) {
        editor.drag_distance += delta.length();
    }
    let scroll = wheel.read().map(|event| event.y).sum::<f32>();
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (mut orbit, mut transform) in &mut cameras {
        if debug.samples {
            let center = Vec3::new(0., 4., 0.);
            *transform = Transform::from_translation(center + Vec3::new(4.8, 7.2, 20.) * 1.46)
                .looking_at(center, Vec3::Y);
            continue;
        }
        let panning =
            buttons.pressed(MouseButton::Middle) || (buttons.pressed(MouseButton::Left) && shift);
        if panning && cursor_in_viewport(window) && delta != Vec2::ZERO {
            const PAN_SPEED: f32 = 0.01;
            let right = transform.rotation * Vec3::X;
            let up = transform.rotation * Vec3::Y;
            orbit.center -= (right * delta.x - up * delta.y) * PAN_SPEED;
        } else if buttons.pressed(MouseButton::Left)
            && !shift
            && cursor_in_viewport(window)
            && delta != Vec2::ZERO
        {
            orbit.yaw -= delta.x * 0.007;
            orbit.pitch = (orbit.pitch - delta.y * 0.007).clamp(-1.25, -0.08);
        }
        if cursor_in_viewport(window) && scroll != 0.0 {
            let scroll = scroll.clamp(-3.0, 3.0);
            orbit.target_radius = (orbit.target_radius * 0.92_f32.powf(scroll)).clamp(5.0, 210.0);
        }
        let smoothing = 1.0 - (-12.0 * time.delta_secs()).exp();
        orbit.radius += (orbit.target_radius - orbit.radius) * smoothing;
        let offset = Quat::from_euler(EulerRot::YXZ, orbit.yaw, orbit.pitch, 0.0)
            * Vec3::new(0.0, 0.0, orbit.radius);
        *transform =
            Transform::from_translation(orbit.center + offset).looking_at(orbit.center, Vec3::Y);
    }
}

fn update_hover(
    keys: Res<ButtonInput<KeyCode>>,
    debug: Res<DebugState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    world: Res<VoxelWorld>,
    mut editor: ResMut<EditorState>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<HoverGhost>>,
) {
    let Ok(window) = windows.single() else { return };
    let Ok((camera, camera_transform)) = cameras.single() else {
        return;
    };
    let Ok((mut transform, mut visibility)) = ghost.single_mut() else {
        return;
    };
    if debug.samples || !cursor_in_viewport(window) {
        editor.hover = None;
        *visibility = Visibility::Hidden;
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(camera_transform, cursor) else {
        return;
    };
    editor.hover = raycast_voxels(ray.origin, ray.direction.as_vec3(), &world.blocks);
    if let Some(hit) = editor.hover {
        let rotating = keys.pressed(KeyCode::KeyR);
        let target = if rotating {
            hit.cell
        } else {
            hit.cell + hit.normal
        };
        transform.translation = target.as_vec3();
        *visibility = if !rotating && world.blocks.contains_key(&target) {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
    } else {
        *visibility = Visibility::Hidden;
    }
}

fn edit_voxels(
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<VoxelWorld>,
    mut editor: ResMut<EditorState>,
) {
    let Ok(window) = windows.single() else { return };
    if !buttons.just_released(MouseButton::Left)
        || !cursor_in_viewport(window)
        || editor.drag_distance > 4.0
    {
        return;
    }
    let Some(hit) = editor.hover else { return };
    let removing = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let rotate = editor.rotate_click || keys.pressed(KeyCode::KeyR);
    apply_click(&mut world, &mut editor, hit, rotate, removing);
}

fn apply_click(
    world: &mut VoxelWorld,
    editor: &mut EditorState,
    hit: Hit,
    rotate: bool,
    removing: bool,
) {
    let Some(&source) = world.blocks.get(&hit.cell) else {
        return;
    };
    let edit = if rotate {
        let axis = match source.axis {
            GrainAxis::X => GrainAxis::Y,
            GrainAxis::Y => GrainAxis::Z,
            GrainAxis::Z => GrainAxis::X,
        };
        let after = Block { axis, ..source };
        world.blocks.insert(hit.cell, after);
        Edit::Rotate(hit.cell, source, after)
    } else if removing {
        if world.blocks.len() <= 1 {
            return;
        }
        world.blocks.remove(&hit.cell);
        Edit::Remove(hit.cell, source)
    } else {
        let target = hit.cell + hit.normal;
        if world.blocks.contains_key(&target) {
            return;
        }
        let block = Block {
            kind: editor.material,
            axis: source.axis,
        };
        world.blocks.insert(target, block);
        Edit::Place(target, block)
    };
    editor.undo.push(edit);
    editor.redo.clear();
    world.revision += 1;
}

fn raycast_voxels(origin: Vec3, direction: Vec3, blocks: &HashMap<IVec3, Block>) -> Option<Hit> {
    let mut best: Option<(f32, Hit)> = None;
    for &cell in blocks.keys() {
        let center = cell.as_vec3();
        let min = center - Vec3::splat(0.5);
        let max = center + Vec3::splat(0.5);
        if let Some((distance, normal)) = ray_box(origin, direction, min, max) {
            if distance >= 0.0 && best.is_none_or(|(current, _)| distance < current) {
                best = Some((distance, Hit { cell, normal }));
            }
        }
    }
    best.map(|(_, hit)| hit)
}

fn ray_box(origin: Vec3, direction: Vec3, min: Vec3, max: Vec3) -> Option<(f32, IVec3)> {
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    let mut normal = IVec3::ZERO;
    for axis in 0..3 {
        let d = direction[axis];
        if d.abs() < 1e-7 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let mut t1 = (min[axis] - origin[axis]) / d;
        let mut t2 = (max[axis] - origin[axis]) / d;
        let sign = if d > 0.0 { -1 } else { 1 };
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        if t1 > near {
            near = t1;
            normal = match axis {
                0 => IVec3::new(sign, 0, 0),
                1 => IVec3::new(0, sign, 0),
                _ => IVec3::new(0, 0, sign),
            };
        }
        far = far.min(t2);
        if near > far {
            return None;
        }
    }
    (far >= 0.0).then_some((near.max(0.0), normal))
}

fn sync_voxel_scene(
    mut commands: Commands,
    world: Res<VoxelWorld>,
    entities: Query<Entity, With<VoxelEntity>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
    debug: Res<DebugState>,
    fitting_maps: Res<fittings::Maps>,
    mut last_render: Local<Option<(u64, DebugState)>>,
) {
    if *last_render == Some((world.revision, *debug)) {
        return;
    }
    for entity in &entities {
        commands.entity(entity).despawn();
    }
    let mut material_handles = HashMap::new();
    for kind in [BlockKind::WoodenPlank, BlockKind::Iron, BlockKind::Glass] {
        let glass = kind == BlockKind::Glass;
        let texture_path = match kind {
            BlockKind::WoodenPlank if debug.uv_view => {
                "voxel_materials/wooden_plank/textures/debug_atlas.png"
            }
            BlockKind::WoodenPlank => debug.tech_map.texture_path(),
            BlockKind::Iron => "voxel_materials/iron/textures/base_color.png",
            BlockKind::Glass => "textures/shipwright/glass.png",
            _ => unreachable!(),
        };
        let show_technical_map = kind == BlockKind::WoodenPlank
            && (debug.uv_view || debug.tech_map != TechMapView::BaseColor);
        let technical_maps = (!show_technical_map)
            .then(|| technical_map_paths(texture_path))
            .flatten();
        let normal_map_texture = technical_maps
            .as_ref()
            .map(|maps| load_clamped_texture(&asset_server, maps.normal.clone(), false));
        let depth_map = technical_maps
            .as_ref()
            .map(|maps| load_clamped_texture(&asset_server, maps.height.clone(), false));
        let orm_texture = technical_maps
            .as_ref()
            .map(|maps| load_clamped_texture(&asset_server, maps.orm.clone(), false));
        let uses_orm = orm_texture.is_some();
        let handle = materials.add(StandardMaterial {
            base_color: if glass {
                Color::srgba(0.58, 0.88, 0.96, 0.48)
            } else {
                if show_technical_map {
                    Color::WHITE
                } else {
                    Color::srgb(0.81, 0.76, 0.70)
                }
            },
            base_color_texture: Some(load_clamped_texture(
                &asset_server,
                texture_path.to_owned(),
                true,
            )),
            normal_map_texture,
            depth_map,
            // Keep the authored bevel visible at grazing angles without making
            // a single voxel appear deeply displaced.
            parallax_depth_scale: if show_technical_map { 0.0 } else { 0.004 },
            metallic_roughness_texture: orm_texture.clone(),
            occlusion_texture: orm_texture,
            metallic: if uses_orm {
                1.0
            } else if kind == BlockKind::Iron {
                0.72
            } else {
                0.0
            },
            perceptual_roughness: if uses_orm {
                1.0
            } else {
                match kind {
                    BlockKind::Iron => 0.38,
                    BlockKind::Glass => 0.10,
                    BlockKind::WoodenPlank => 0.72,
                    _ => 0.82,
                }
            },
            alpha_mode: if glass {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            },
            reflectance: if glass { 0.7 } else { 0.35 },
            unlit: show_technical_map,
            ..default()
        });
        material_handles.insert(kind, handle);
    }
    let wooden_end_grain = materials.add(StandardMaterial {
        base_color_texture: Some(load_clamped_texture(
            &asset_server,
            "voxel_materials/wooden_plank/textures/end_grain.png".to_owned(),
            true,
        )),
        perceptual_roughness: 0.68,
        reflectance: 0.32,
        base_color: Color::srgb(1.0, 0.87, 0.76),
        ..default()
    });
    let wire_mesh = debug
        .wireframe
        .then(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0)));
    let wire_material = debug.wireframe.then(|| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.92, 1.0),
            emissive: Color::srgb(0.08, 0.45, 0.55).into(),
            unlit: true,
            ..default()
        })
    });
    let mut layers = Vec::new();
    let samples = debug.samples.then(terrain::samples);
    let blocks = samples.as_ref().unwrap_or(&world.blocks);
    if debug.topology {
        let diagnostic = materials.add(StandardMaterial {
            unlit: true,
            ..default()
        });
        layers.push((inspect_surfaces(blocks), diagnostic, false));
    } else {
        let border = materials.add(border_material());
        let brass = materials.add(brass_material());
        for kind in [BlockKind::WoodenPlank, BlockKind::ReinforcedWood] {
            let mut style = WOOD;
            style.fasteners = kind == BlockKind::WoodenPlank;
            let wood = board_surfaces(blocks, kind, style);
            layers.push((
                wood.grain,
                material_handles[&BlockKind::WoodenPlank].clone(),
                true,
            ));
            layers.push((wood.cuts, wooden_end_grain.clone(), false));
            if !debug.uv_view && debug.tech_map == TechMapView::BaseColor {
                layers.push((wood.borders, border.clone(), false));
                layers.push((wood.pins, brass.clone(), false));
            }
        }
        let terrain = terrain::build(blocks);
        if !terrain.faces.positions.is_empty() || !terrain.skin.positions.is_empty() {
            let material = StandardMaterial {
                base_color_texture: Some(load_clamped_texture(
                    &asset_server,
                    "voxel_materials/terrain/textures/base_color.png".into(),
                    true,
                )),
                normal_map_texture: Some(load_clamped_texture(
                    &asset_server,
                    "voxel_materials/terrain/textures/normal.png".into(),
                    false,
                )),
                occlusion_texture: Some(load_clamped_texture(
                    &asset_server,
                    "voxel_materials/terrain/textures/orm.png".into(),
                    false,
                )),
                metallic_roughness_texture: Some(load_clamped_texture(
                    &asset_server,
                    "voxel_materials/terrain/textures/orm.png".into(),
                    false,
                )),
                perceptual_roughness: 1.0,
                ..default()
            };
            if !terrain.vegetation.positions.is_empty() {
                let vegetation = materials.add(StandardMaterial {
                    alpha_mode: AlphaMode::Blend,
                    depth_bias: 1.0,
                    ..material.clone()
                });
                layers.push((terrain.vegetation, vegetation, true));
            }
            let atlas = materials.add(material);
            layers.push((terrain.faces, atlas.clone(), true));
            layers.push((terrain.skin, atlas, true));
        }

        layers.push((
            terrain.plates,
            material_handles[&BlockKind::Iron].clone(),
            true,
        ));
        if !terrain.iron.positions.is_empty() {
            layers.push((
                terrain.iron,
                materials.add(StandardMaterial {
                    metallic: 0.65,
                    perceptual_roughness: 0.42,
                    ..default()
                }),
                false,
            ));
        }
        for (batch, material) in fittings::build(blocks, &fitting_maps) {
            layers.push((batch, materials.add(material), false));
        }
        for m in greedy_mesh_filtered(blocks, |_| true, |m| m.kind == BlockKind::Glass) {
            let handle = material_handles[&m.material.kind].clone();
            layers.push((SurfaceBatch::from(m), handle, false));
        }
    }
    for (batch, material, tangents) in layers {
        if batch.positions.is_empty() {
            continue;
        }
        let wire_edges = (debug.wireframe && batch.indices.len() * 2 == batch.positions.len() * 3)
            .then(|| quad_edges(&batch.positions));
        let mut mesh = batch.into_mesh();
        if tangents {
            mesh.generate_tangents()
                .expect("textured surfaces have non-degenerate UVs");
        }
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            VoxelEntity,
        ));
        if let (Some(wire_mesh), Some(wire_material), Some(wire_edges)) =
            (&wire_mesh, &wire_material, wire_edges)
        {
            for (start, end) in wire_edges {
                let delta = end - start;
                let length = delta.length();
                if length <= f32::EPSILON {
                    continue;
                }
                commands.spawn((
                    Mesh3d(wire_mesh.clone()),
                    MeshMaterial3d(wire_material.clone()),
                    Transform {
                        translation: (start + end) * 0.5,
                        rotation: Quat::from_rotation_arc(Vec3::Y, delta / length),
                        scale: Vec3::new(0.022, length + 0.035, 0.022),
                    },
                    VoxelEntity,
                    WireframeEntity,
                ));
            }
        }
    }
    *last_render = Some((world.revision, *debug));
}

fn quad_edges(positions: &[[f32; 3]]) -> Vec<(Vec3, Vec3)> {
    positions
        .chunks_exact(4)
        .flat_map(|quad| {
            let vertices = [
                Vec3::from_array(quad[0]),
                Vec3::from_array(quad[1]),
                Vec3::from_array(quad[2]),
                Vec3::from_array(quad[3]),
            ];
            [
                (vertices[0], vertices[1]),
                (vertices[1], vertices[2]),
                (vertices[2], vertices[3]),
                (vertices[3], vertices[0]),
            ]
        })
        .collect()
}

struct TechnicalMapPaths {
    height: String,
    normal: String,
    orm: String,
}

fn technical_map_paths(base_color: &str) -> Option<TechnicalMapPaths> {
    let directory = base_color.strip_suffix("/base_color.png")?;
    let maps = TechnicalMapPaths {
        height: format!("{directory}/height.png"),
        normal: format!("{directory}/normal.png"),
        orm: format!("{directory}/orm.png"),
    };
    technical_maps_exist(&maps).then_some(maps)
}

#[cfg(not(target_arch = "wasm32"))]
fn technical_maps_exist(maps: &TechnicalMapPaths) -> bool {
    let asset_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    asset_root.join(&maps.height).is_file()
        && asset_root.join(&maps.normal).is_file()
        && asset_root.join(&maps.orm).is_file()
}

#[cfg(target_arch = "wasm32")]
fn technical_maps_exist(_maps: &TechnicalMapPaths) -> bool {
    // Web assets are declared in web/games.json and preloaded before the game starts.
    true
}

fn load_clamped_texture(asset_server: &AssetServer, path: String, is_srgb: bool) -> Handle<Image> {
    asset_server.load_with_settings(path, move |settings: &mut ImageLoaderSettings| {
        settings.is_srgb = is_srgb;
        settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            ..default()
        });
    })
}

fn sync_hud(
    world: Res<VoxelWorld>,
    editor: Res<EditorState>,
    blueprint_status: Res<BlueprintStatus>,
    debug: Res<DebugState>,
    mut count: Query<
        &mut Text,
        (
            With<CountText>,
            Without<MaterialText>,
            Without<BlueprintStatusText>,
        ),
    >,
    mut selected: Query<
        &mut Text,
        (
            With<MaterialText>,
            Without<CountText>,
            Without<BlueprintStatusText>,
        ),
    >,
    mut status: Query<
        &mut Text,
        (
            With<BlueprintStatusText>,
            Without<CountText>,
            Without<MaterialText>,
        ),
    >,
    mut debug_status: Query<
        &mut Text,
        (
            With<DebugStatusText>,
            Without<CountText>,
            Without<MaterialText>,
            Without<BlueprintStatusText>,
        ),
    >,
) {
    if world.is_changed() || debug.is_changed() {
        if let Ok(mut text) = count.single_mut() {
            **text = if debug.samples {
                "10 materials".into()
            } else {
                format!(
                    "{} voxel{}",
                    world.blocks.len(),
                    if world.blocks.len() == 1 { "" } else { "s" }
                )
            };
        }
    }
    if editor.is_changed() || world.is_changed() || debug.is_changed() {
        if let Ok(mut text) = selected.single_mut() {
            let axis = editor
                .hover
                .and_then(|h| world.blocks.get(&h.cell))
                .map(|b| format!(" · {:?}", b.axis))
                .unwrap_or_default();
            **text = if debug.samples {
                "Samples - M to return".into()
            } else {
                format!("{}{}", editor.material.name(), axis)
            };
        }
    }
    if blueprint_status.is_changed() {
        if let Ok(mut text) = status.single_mut() {
            **text = blueprint_status.0.clone();
        }
    }
    if debug.is_changed() {
        if let Ok(mut text) = debug_status.single_mut() {
            **text = if debug.topology {
                "X red   Y green   Z blue\nRim white  Step black  Join gold".into()
            } else {
                format!(
                    "UV: {} · Wire: {} · Map: {}",
                    if debug.uv_view { "on" } else { "off" },
                    if debug.wireframe { "on" } else { "off" },
                    debug.tech_map.label(),
                )
            };
        }
    }
}

fn style_buttons(
    editor: Res<EditorState>,
    mut materials: Query<
        (
            &Interaction,
            &MaterialButton,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<Button>,
    >,
) {
    for (interaction, material, mut background, mut border) in &mut materials {
        let selected = material.0 == editor.material;
        match *interaction {
            Interaction::Pressed => background.0 = Color::srgb(0.20, 0.12, 0.34),
            Interaction::Hovered => background.0 = Color::srgb(0.10, 0.14, 0.21),
            Interaction::None => {
                background.0 = if selected {
                    Color::srgb(0.13, 0.08, 0.22)
                } else {
                    Color::srgb(0.045, 0.085, 0.13)
                }
            }
        }
        *border = BorderColor::all(if selected {
            VIOLET
        } else {
            Color::srgb(0.18, 0.26, 0.34)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_inherit_and_undo_across_materials() {
        let mut world = VoxelWorld::single(IVec3::ZERO, Block::from(BlockKind::Trunk));
        let mut editor = EditorState {
            material: BlockKind::Branch,
            ..default()
        };
        let hit = Hit {
            cell: IVec3::ZERO,
            normal: IVec3::Z,
        };
        for axis in [GrainAxis::Y, GrainAxis::Z, GrainAxis::X] {
            apply_click(&mut world, &mut editor, hit, true, false);
            assert_eq!(world.blocks.len(), 1);
            assert_eq!(
                world.blocks[&hit.cell],
                Block {
                    kind: BlockKind::Trunk,
                    axis
                }
            );
            apply_click(&mut world, &mut editor, hit, false, false);
            assert_eq!(
                world.blocks[&IVec3::Z],
                Block {
                    kind: BlockKind::Branch,
                    axis
                }
            );
            undo(&mut world, &mut editor);
            undo(&mut world, &mut editor);
            assert_ne!(world.blocks[&hit.cell].axis, axis);
            redo(&mut world, &mut editor);
            redo(&mut world, &mut editor);
            assert_eq!(world.blocks[&IVec3::Z].axis, axis);
            undo(&mut world, &mut editor);
        }
    }

    #[test]
    fn palette_preserves_every_kind_and_axis() {
        let mut indices = std::collections::HashSet::new();
        for kind in BlockKind::ALL {
            for axis in [GrainAxis::X, GrainAxis::Y, GrainAxis::Z] {
                let b = Block { kind, axis };
                let index = blueprint_index(b);
                assert!(indices.insert(index));
                assert_eq!(blueprint_block(index), b);
            }
        }
        assert_eq!(blueprint_block(6).axis, GrainAxis::Y);
        assert_eq!(blueprint_block(7).axis, GrainAxis::Z);
    }

    #[test]
    fn new_world_starts_with_cloudrunner() {
        let world = new_ship_world();
        for kind in [
            BlockKind::Canvas,
            BlockKind::Crystal,
            BlockKind::Lantern,
            BlockKind::Brass,
            BlockKind::WoodenPlank,
        ] {
            assert!(world.blocks.values().any(|b| b.kind == kind));
        }
        assert_eq!(world.blocks[&IVec3::new(-9, 27, 7)].kind, BlockKind::Brass);
    }

    #[test]
    fn oriented_hull_survives_history_and_blueprint_round_trip() {
        let mut world = new_ship_world();
        let original = world.blocks.clone();
        let mut editor = EditorState::default();
        let cell = IVec3::new(-6, 9, 3);
        editor
            .undo
            .push(Edit::Remove(cell, world.blocks.remove(&cell).unwrap()));
        undo(&mut world, &mut editor);
        assert_eq!(world.blocks, original);
        redo(&mut world, &mut editor);
        assert!(!world.blocks.contains_key(&cell));
        undo(&mut world, &mut editor);
        let bytes = serialize_blueprint(&world).unwrap();
        assert_eq!(parse_blueprint(&bytes).unwrap(), original);
    }

    #[test]
    fn ray_hits_front_face_of_starter_boat() {
        let hit = raycast_voxels(
            Vec3::new(0.0, 7.0, 20.0),
            Vec3::NEG_Z,
            &new_ship_world().blocks,
        )
        .expect("starter boat should be hit");
        assert_eq!(hit.normal, IVec3::Z);
    }

    #[test]
    fn blueprint_round_trip_preserves_cells_and_materials() {
        // The portable MagicaVoxel subset stores model-local coordinates; the
        // importer centers X/Z in the editor, matching a centered export.
        let mut world =
            VoxelWorld::single(IVec3::new(-3, 1, 2), Block::from(BlockKind::WoodenPlank));
        world
            .blocks
            .insert(IVec3::new(2, 0, -3), BlockKind::Iron.into());
        world.blocks.insert(IVec3::ZERO, blueprint_block(6));
        world.blocks.insert(IVec3::X, blueprint_block(7));
        let restored = parse_blueprint(&serialize_blueprint(&world).expect("blueprint writes"))
            .expect("blueprint parses");
        assert_eq!(restored, world.blocks);
    }

    #[test]
    fn blueprint_rejects_non_vox_data() {
        assert!(
            parse_blueprint(b"not a voxel file")
                .unwrap_err()
                .contains("VOX")
        );
    }

    #[test]
    fn tech_map_cycle_returns_to_base_color() {
        let mut map = TechMapView::BaseColor;
        for _ in 0..6 {
            map = map.next();
        }
        assert_eq!(map, TechMapView::BaseColor);
    }

    #[test]
    fn quad_edge_builder_emits_four_edges_per_quad() {
        let edges = quad_edges(&[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ]);
        assert_eq!(edges.len(), 4);
        assert_eq!(edges[0], (Vec3::ZERO, Vec3::X));
    }

    #[test]
    fn generated_technical_maps_are_discovered_beside_base_color() {
        let maps =
            technical_map_paths("voxel_materials/wooden_plank/textures/walnut/base_color.png")
                .expect("checked-in wooden plank maps should be discovered");
        assert_eq!(
            maps.height,
            "voxel_materials/wooden_plank/textures/walnut/height.png"
        );
        assert_eq!(
            maps.normal,
            "voxel_materials/wooden_plank/textures/walnut/normal.png"
        );
        assert_eq!(
            maps.orm,
            "voxel_materials/wooden_plank/textures/walnut/orm.png"
        );
        assert!(technical_map_paths("textures/shipwright/stone.png").is_none());
    }
}
