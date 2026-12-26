mod cloudrunner;
mod fittings;
mod gizmo;
mod harbor;
mod hierarchy;
mod library;
mod objects;
mod play;
mod rig;
mod studio;
mod water;
use aether_voxels::{BlockKind, terrain};
use objects::{Body, Selection};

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

#[cfg(any(test, not(target_arch = "wasm32")))]
const BLUEPRINT_FILE: &str = "shipwright-ship.vox";

pub fn configure(app: &mut App) {
    app.add_plugins(AetherAppPlugin {
        title: "Aether Shipwright",
    })
    .add_plugins(bevy_egui::EguiPlugin::default())
    .add_plugins(aether_voxels::wind::WindPlugin)
    .add_systems(
        PreUpdate,
        |sim: Res<rig::Simulation>, mut wind: ResMut<aether_voxels::wind::Wind>| {
            if wind.0 != sim.wind {
                wind.0 = sim.wind;
            }
        },
    )
    .init_resource::<studio::Studio>()
    .init_resource::<rig::Simulation>()
    .add_systems(
        PreUpdate,
        studio::reserve_tab
            .after(bevy_egui::EguiPreUpdateSet::ProcessInput)
            .before(bevy_egui::EguiPreUpdateSet::BeginPass),
    )
    .init_resource::<play::Session>()
    .init_resource::<aether_sandbox::Build>()
    .add_systems(Startup, play::markers)
    .add_systems(
        bevy_egui::EguiPrimaryContextPass,
        (
            studio::ui.run_if(play::editing),
            aether_sandbox::ui::draw.run_if(play::playing),
        ),
    )
    .insert_resource(ClearColor(Color::NONE))
    .insert_resource(BlueprintStatus::default())
    .insert_resource(DebugState::default())
    .init_resource::<harbor::Scenes>()
    .init_resource::<water::Water>()
    .init_resource::<water::underwater::Immersion>()
    .init_resource::<objects::EditViews>()
    .add_systems(Startup, (setup, objects::spawn))
    .add_systems(
        PostUpdate,
        aether_voxels::filtering::filter_voxel_textures.after(bevy::asset::AssetEventSystems),
    )
    .add_systems(
        Update,
        (
            play::transition,
            (
                studio::keys,
                harbor::switch_scene,
                objects::mode,
                studio::actions,
                orbit_camera,
                update_hover,
                edit_voxels,
            )
                .chain()
                .run_if(play::editing),
            (
                aether_sandbox::controls,
                play::follow,
                aether_sandbox::flight::scan,
                aether_sandbox::flight::update,
                aether_sandbox::movement::drive,
                aether_sandbox::edit,
                aether_sandbox::indicators,
                play::apply,
                play::finish,
            )
                .chain()
                .run_if(play::playing),
            water::update,
            water::underwater::update,
            harbor::load,
            water::render::animate,
            sync_voxel_scene,
            studio::lighting,
            rig::render,
            rig::rigid_meshes,
            rig::spin_rotors,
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
        8..=88 => Block {
            kind: aether_sandbox::ITEMS
                .into_iter()
                .find(|k| *k as u8 == (value - 8) / 3)
                .unwrap_or_default(),
            axis: [GrainAxis::X, GrainAxis::Y, GrainAxis::Z][((value - 8) % 3) as usize],
        },
        _ => BlockKind::WoodenPlank.into(),
    }
}

#[cfg(test)]
fn new_ship_world() -> VoxelWorld {
    cloudrunner::build().0
}

#[derive(Clone, Copy)]
struct ReleasedPin {
    owner: Entity,
    line: usize,
    end: usize,
    pin: rig::Pin,
}

#[derive(Clone)]
struct Edit {
    released: Vec<ReleasedPin>,
    local: Option<usize>,
    changes: Vec<hierarchy::Change>,
    // Keep node indices stable for the hierarchy and mesh cache. The part
    // moves into history while its cells are back on the grid.
    detached: Option<(usize, Option<Box<rig::Part>>)>,
}

#[derive(Clone)]
struct EditorState {
    flight: Option<aether_sandbox::flight::State>,
    tree: hierarchy::Tree,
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
    no_ao: bool,
    samples: bool,
    topology: bool,
    uv_view: bool,
    wireframe: bool,
    tech_map: TechMapView,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            flight: None,
            tree: default(),
            material: BlockKind::WoodenPlank,
            hover: None,
            undo: Vec::new(),
            redo: Vec::new(),
            drag_distance: 0.0,
            rotate_click: false,
        }
    }
}

use aether_voxels::Hit;

#[derive(Component)]
struct VoxelEntity;

#[derive(Component)]
struct WireframeEntity;

#[derive(Component)]
struct HoverGhost;

const SHIP_FOV: f32 = 0.55;

#[derive(Component, Clone, Copy)]
struct OrbitCamera {
    yaw: f32,
    pitch: f32,
    radius: f32,
    target_radius: f32,
    center: Vec3,
}

fn setup(
    mut settings: ResMut<bevy_egui::EguiGlobalSettings>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    assets: Res<AssetServer>,
) {
    commands
        .spawn((
            Camera3d::default(),
            aether_app::skybox::CloudSky::load(&assets),
            Projection::Perspective(PerspectiveProjection {
                fov: SHIP_FOV,
                ..default()
            }),
            Transform::from_xyz(8.5, 7.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
            OrbitCamera {
                yaw: -0.63,
                pitch: -0.135,
                radius: 234.0,
                target_radius: 234.0,
                center: Vec3::new(-6., 43., 0.),
            },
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
        harbor::WorkshopOnly,
        Mesh3d(
            meshes.add(
                Plane3d::default()
                    .mesh()
                    .size(GRID_WIDTH as f32, GRID_WIDTH as f32),
            ),
        ),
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

    settings.auto_create_primary_context = false;
    commands.spawn((
        bevy_egui::PrimaryEguiContext,
        Camera2d,
        bevy::camera::visibility::RenderLayers::none(),
        Camera {
            order: 1,
            output_mode: bevy::camera::CameraOutputMode::Write {
                blend_state: Some(bevy::render::render_resource::BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}

const GRID_WIDTH: u32 = 160;
fn make_grid_texture() -> Image {
    const CELL: u32 = 8;
    const SIZE: u32 = GRID_WIDTH * CELL;
    const METRE: u32 = CELL * aether_voxels::BLOCKS_PER_METRE as u32;
    // The plane is centred on cell zero. Lines go between block centres.
    let line = |pixel: u32, spacing: u32| (pixel + CELL / 2) % spacing;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let major = line(x, METRE) < 2 || line(y, METRE) < 2;
            let minor = line(x, CELL) == 0 || line(y, CELL) == 0;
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
    // SIZE and XYZI only encode local offsets. Keep the editing origin
    // in an optional chunk so even-width models round trip without drift.
    let origin = min
        .to_array()
        .into_iter()
        .flat_map(i32::to_le_bytes)
        .collect();
    let mut children = Vec::new();
    for (id, content) in [
        (b"SIZE", size_chunk),
        (b"XYZI", xyzi_chunk),
        (b"AORG", origin),
    ] {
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
    let mut origin = None;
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
        } else if id == b"AORG" && content.len() == 12 {
            let mut cursor = 0;
            let p = IVec3::new(
                read_u32(content, &mut cursor)? as i32,
                read_u32(content, &mut cursor)? as i32,
                read_u32(content, &mut cursor)? as i32,
            );
            if p.min_element() < -100000 || p.max_element() > 100000 {
                return Err("Invalid blueprint origin".into());
            }
            origin = Some(p);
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
        let cell = origin.unwrap_or(IVec3::new(-size.x / 2, 0, -size.z / 2))
            + IVec3::new(voxel[0] as i32, voxel[1] as i32, voxel[2] as i32);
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
            editor.tree = hierarchy::Tree::new("Imported ship", "Hull");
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

fn replay(world: &mut VoxelWorld, editor: &mut EditorState, forward: bool) {
    let (from, to) = if forward {
        (&mut editor.redo, &mut editor.undo)
    } else {
        (&mut editor.undo, &mut editor.redo)
    };
    let Some(mut edit) = from.pop() else { return };
    let tree = &mut editor.tree;
    if let Some(id) = edit.local {
        hierarchy::apply_local(tree, id, &edit.changes, forward);
        to.push(edit);
        return;
    }
    hierarchy::apply(world, tree, &edit.changes, forward);
    if let Some((id, saved)) = &mut edit.detached {
        std::mem::swap(saved, &mut tree.nodes[*id].part);
        if tree.nodes[*id].part.is_some() {
            tree.select(*id)
        } else {
            if edit.changes.is_empty() {
                tree.deselect();
            } else {
                tree.select(0);
            }
            tree.picked.extend(edit.changes.iter().map(|c| c.pos));
        }
    }
    to.push(edit);
    world.revision += 1;
}
fn undo(world: &mut VoxelWorld, editor: &mut EditorState) {
    replay(world, editor, false)
}
fn redo(world: &mut VoxelWorld, editor: &mut EditorState) {
    replay(world, editor, true)
}

fn orbit_camera(
    studio: Res<studio::Studio>,
    debug: Res<DebugState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    selection: Res<Selection>,
    mut bodies: Query<&mut Body>,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform, &mut Projection)>,
    time: Res<Time>,
) {
    let Ok(window) = windows.single() else { return };
    let editor = &mut bodies
        .get_mut(selection.active)
        .unwrap()
        .into_inner()
        .editor;
    let delta = motion.read().map(|event| event.delta).sum::<Vec2>();
    if buttons.just_pressed(MouseButton::Left) {
        editor.drag_distance = if studio.over(window) { 0. } else { 100. };
        editor.rotate_click = keys.pressed(KeyCode::AltLeft);
    }
    if buttons.pressed(MouseButton::Left) {
        editor.drag_distance += delta.length();
    }
    let scroll = wheel.read().map(|event| event.y).sum::<f32>();
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (mut orbit, mut transform, mut projection) in &mut cameras {
        if let Projection::Perspective(lens) = &mut *projection {
            let distance = if debug.samples { 30. } else { orbit.radius };
            let near = (distance * 0.001).clamp(0.002, 0.5);
            // Keep the surrounding harbor visible even when framing a small part.
            let far = distance * 2. + 950.;
            if lens.near != near || lens.far != far {
                lens.near = near;
                lens.far = far;
            }
        }
        if debug.samples {
            let center = Vec3::new(0., 4., 0.);
            *transform = Transform::from_translation(center + Vec3::new(4.8, 7.2, 20.) * 1.46)
                .looking_at(center, Vec3::Y);
            continue;
        }
        let active =
            studio.over(window) && !studio.gizmo.as_ref().is_some_and(|g| g.drag.is_some());
        let panning =
            buttons.pressed(MouseButton::Middle) || (buttons.pressed(MouseButton::Left) && shift);
        if panning && active && delta != Vec2::ZERO {
            let pan_speed = orbit.radius * 0.56 / studio.rect.height().max(1.);
            let right = transform.rotation * Vec3::X;
            let up = transform.rotation * Vec3::Y;
            orbit.center -= (right * delta.x - up * delta.y) * pan_speed;
        } else if buttons.pressed(MouseButton::Left) && !shift && active && delta != Vec2::ZERO {
            orbit.yaw -= delta.x * 0.007;
            // Stay just shy of the poles so look_at always has an unambiguous up axis.
            let limit = std::f32::consts::FRAC_PI_2 - 0.01;
            orbit.pitch = (orbit.pitch - delta.y * 0.007).clamp(-limit, limit);
        }
        if active && scroll != 0.0 {
            let scroll = scroll.clamp(-3.0, 3.0);
            orbit.target_radius = (orbit.target_radius * 0.92_f32.powf(scroll)).clamp(2.0, 1200.0);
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
    buttons: Res<ButtonInput<MouseButton>>,
    mut studio: ResMut<studio::Studio>,
    scenes: Res<harbor::Scenes>,
    keys: Res<ButtonInput<KeyCode>>,
    debug: Res<DebugState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    mut selection: ResMut<Selection>,
    mut bodies: Query<(Entity, &mut Body, &Transform), Without<HoverGhost>>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<HoverGhost>>,
) {
    let Ok(window) = windows.single() else { return };
    let Ok((camera, cam)) = cameras.single() else {
        return;
    };
    let Ok((mut transform, mut visibility)) = ghost.single_mut() else {
        return;
    };
    *visibility = Visibility::Hidden;
    studio.can_deselect = false;
    studio.hover_part = None;
    studio.hover_pin = None;
    selection.hovered = None;
    bodies.get_mut(selection.active).unwrap().1.editor.hover = None;
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    if debug.samples || !studio.over(window) {
        return;
    }
    let Ok(ray) = camera.viewport_to_world(cam, cursor) else {
        return;
    };
    // Edit picking filters out other objects and can look through water.
    // Only a miss against the entire visible scene is a sky click.
    if buttons.just_released(MouseButton::Left) {
        studio.can_deselect = !selection.editing
            || !bodies.iter().any(|(id, body, pose)| {
                if !scenes.island && id != selection.ship {
                    return false;
                }
                let inv = pose.rotation.inverse();
                let origin = inv * (ray.origin - pose.translation);
                let dir = inv * ray.direction.as_vec3();
                aether_voxels::trace(origin, dir, &body.world.blocks).is_some()
                    || body.editor.tree.pick_part(origin, dir, 2000.).is_some()
            });
    }
    if selection.editing && studio.placing.is_none() {
        let (id, mut body, pose) = bodies.get_mut(selection.active).unwrap();
        let tree = &body.editor.tree;
        if tree.nodes[tree.focus].part.is_some() {
            let Some(grid) = tree.free_grid() else { return };
            let frame = *pose * tree.local_pose(tree.focus);
            let inv = frame.rotation.inverse();
            let Some((_, hit)) = aether_voxels::trace(
                inv * (ray.origin - frame.translation),
                inv * ray.direction.as_vec3(),
                &grid.blocks,
            ) else {
                return;
            };
            selection.hovered = Some(id);
            body.editor.hover = Some(hit);
            let source = studio.select
                || keys.any_pressed([KeyCode::AltLeft, KeyCode::ShiftLeft, KeyCode::ShiftRight]);
            let target = if source {
                hit.cell
            } else {
                hit.cell + hit.normal
            };
            if source || !grid.blocks.contains_key(&target) {
                *transform = aether_sandbox::machines::highlight(&grid.blocks, target, frame);
                *visibility = Visibility::Visible;
            }
            return;
        }
    }
    let voxel = objects::pick(
        ray.origin,
        ray.direction.as_vec3(),
        bodies
            .iter()
            .filter(|(id, _, _)| scenes.island || *id == selection.ship),
        selection.editing && !studio.select && studio.placing.is_none(),
    );
    let grid_distance = voxel.map_or(2000., |(other, h)| {
        let tr = bodies.get(other).unwrap().2;
        let n = tr.rotation * h.normal.as_vec3();
        (tr.transform_point(h.cell.as_vec3()) + n * 0.5 - ray.origin).dot(n) / ray.direction.dot(n)
    });
    let placing_rope = studio.placing.as_ref().is_some_and(|p| p.height == 1);
    if placing_rope {
        let mut limit = grid_distance;
        studio.hover_pin = voxel.map(|(body, h)| rig::Pin {
            body,
            target: None,
            point: h.cell.as_vec3() + h.normal.as_vec3() * 0.5,
        });
        for (id, body, pose) in bodies
            .iter()
            .filter(|(id, _, _)| scenes.island || *id == selection.ship)
        {
            let inv = pose.rotation.inverse();
            if let Some((distance, pin)) = body.editor.tree.pick_pin(
                id,
                inv * (ray.origin - pose.translation),
                inv * ray.direction.as_vec3(),
                limit,
            ) {
                limit = distance;
                studio.hover_pin = Some(pin);
            }
        }
        selection.hovered = studio.hover_pin.map(|pin| pin.body);
        return;
    }
    if !selection.editing && studio.placing.is_none() {
        let mut distance = grid_distance;
        let ship = selection.ship;
        for (id, body, pose) in bodies
            .iter()
            .filter(|(id, _, _)| scenes.island || *id == ship)
        {
            let inv = pose.rotation.inverse();
            if let Some((d, i)) = body.editor.tree.pick_part(
                inv * (ray.origin - pose.translation),
                inv * ray.direction.as_vec3(),
                distance,
            ) {
                distance = d;
                studio.hover_part = Some(i);
                selection.hovered = Some(id);
            }
        }
        if studio.hover_part.is_some() {
            return;
        }
    }
    let Some((id, hit)) = voxel else { return };
    selection.hovered = Some(id);
    if !selection.editing && studio.placing.is_none() {
        bodies.get_mut(id).unwrap().1.editor.hover = Some(hit);
        return;
    }
    if selection.active != id {
        return;
    }
    let (_, mut body, pose) = bodies.get_mut(id).unwrap();
    if !body.editor.tree.contains(hit.cell) && studio.armed.is_none() && studio.placing.is_none() {
        return;
    }
    body.editor.hover = Some(hit);
    let source = studio.select
        || keys.pressed(KeyCode::AltLeft)
        || keys.pressed(KeyCode::ShiftLeft)
        || keys.pressed(KeyCode::ShiftRight);
    let target = if source {
        hit.cell
    } else {
        hit.cell + hit.normal
    };
    if (!source
        && body
            .world
            .blocks
            .get(&target)
            .is_some_and(|b| !water::liquid(b)))
        || (id == selection.island && !harbor::inside(target))
    {
        return;
    }
    *transform = aether_sandbox::machines::highlight(&body.world.blocks, target, *pose);
    *visibility = Visibility::Visible;
}

fn edit_voxels(
    water: Res<water::Water>,
    mut studio: ResMut<studio::Studio>,
    time: Res<Time<Real>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut selection: ResMut<Selection>,
    mut bodies: Query<&mut Body>,
    poses: Query<&Transform, With<Body>>,
    mut status: ResMut<BlueprintStatus>,
) {
    if buttons.just_released(MouseButton::Left)
        && studio.can_deselect
        && selection.hovered.is_none()
        && studio.placing.is_none()
        && !studio.gizmo.as_ref().is_some_and(|g| g.drag.is_some())
        && bodies.get(selection.active).unwrap().editor.drag_distance <= 4.
    {
        studio.cancel();
        let mut body = bodies.get_mut(selection.active).unwrap();
        body.editor.tree.deselect();
        if selection.editing {
            studio.toggle = true;
        }
        status.0.clear();
        return;
    }
    if studio.gizmo.is_some() {
        return;
    }
    if selection.editing && studio.placing.is_none() {
        let Body { world, editor, .. } = &mut *bodies.get_mut(selection.active).unwrap();
        let cell = editor.hover.map(|h| h.cell);
        if !buttons.pressed(MouseButton::Right) || cell != studio.held.map(|p| p.0) {
            studio.held = None;
        }
        if buttons.just_pressed(MouseButton::Right) && studio.armed.is_none() {
            studio.held = cell.map(|p| (p, 0.));
        }
        if let Some((_, secs)) = &mut studio.held {
            if !buttons.just_pressed(MouseButton::Right) {
                *secs += time.delta_secs();
            }
            if *secs >= 1. {
                studio.held = None;
                let mut local = editor.tree.free_grid();
                apply_click(
                    local.as_mut().unwrap_or(world),
                    editor,
                    editor.hover.unwrap(),
                    false,
                    true,
                    false,
                );
                return;
            }
        }
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some(id) = selection.hovered else { return };
    let owner = selection.active;
    if bodies.get(owner).unwrap().editor.drag_distance > 4. {
        return;
    }
    if let Some(pattern) = &studio.placing {
        if pattern.height != 1 && owner != id {
            status.0 = "Pick both fabric pins on the active body".into();
            return;
        }
        let Some(pin) = studio.hover_pin.or_else(|| {
            bodies.get(owner).ok()?.editor.hover.map(|h| rig::Pin {
                body: owner,
                target: None,
                point: h.cell.as_vec3() + h.normal.as_vec3() * 0.62,
            })
        }) else {
            return;
        };
        if let Some((line, end)) = studio.rebind {
            bodies
                .get_mut(owner)
                .unwrap()
                .editor
                .tree
                .bind(line, end, Some(pin));
            studio.cancel();
            status.0 = "Rope attachment updated".into();
            return;
        }
        if let Some(first) = studio.pin {
            let frame = poses.get(owner).copied().unwrap_or_default();
            let local = |p: rig::Pin| {
                let body = bodies.get(p.body).ok()?;
                let point = body.editor.tree.pin_position(p)?;
                let pose = poses.get(p.body).copied().unwrap_or_default();
                Some(frame.rotation.inverse() * (pose.transform_point(point) - frame.translation))
            };
            let (Some(a), Some(b)) = (local(first), local(pin)) else {
                studio.cancel();
                return;
            };
            if a.distance(b) < 0.2 {
                return;
            }
            let sheet = studio.placing.take().unwrap();
            let rope = sheet.height == 1;
            let name = if rope { "Rope" } else { "Fabric" };
            let mut active = bodies.get_mut(owner).unwrap();
            let tree = &mut active.editor.tree;
            tree.attach(name, rig::Part::span(a, b, sheet), false);
            if rope {
                for (end, p) in [first, pin].into_iter().enumerate() {
                    if p.target.is_some() || first.body != pin.body || p.body != owner {
                        let line = tree.focus;
                        tree.bind(line, end, Some(p));
                    }
                }
            }
            status.0 = format!("Created {name}");
            studio.cancel();
        } else {
            studio.pin = Some(pin);
        }
        return;
    }
    if !selection.editing {
        selection.active = id;
        let mut body = bodies.get_mut(id).unwrap();
        if let Some(i) = studio.hover_part {
            body.editor.tree.select(i);
        } else if let Some(h) = body.editor.hover {
            let i = body.editor.tree.owner(h.cell);
            body.editor.tree.select(i);
        }

        status.0.clear();
        return;
    }
    if selection.active != id {
        return;
    }
    let mut active = bodies.get_mut(owner).unwrap();
    let Body { world, editor, .. } = &mut *active;
    let Some(hit) = editor.hover else { return };
    if let Some(kind) = studio.machine {
        let local = editor.tree.free_grid();
        let grid = local.as_ref().unwrap_or(world);
        let Some(face) = kind.mount(hit.normal, aether_sandbox::machines::FACES[studio.facing])
        else {
            status.0 = "Wheels mount on sides. Other machinery mounts on top.".into();
            return;
        };
        let cells = kind.footprint(hit.cell + hit.normal, face);
        if cells.iter().any(|(p, _)| {
            grid.blocks.contains_key(p)
                || local.is_none() && id == selection.island && !harbor::inside(*p)
        }) {
            status.0 = "Choose a clear face with room for the whole machine".into();
            return;
        }
        let owner = editor.tree.owner(hit.cell);
        let changes = cells
            .into_iter()
            .map(|(pos, b)| hierarchy::Change {
                pos,
                before: None,
                after: Some((b, owner)),
            })
            .collect();
        hierarchy::commit(world, editor, changes);
        studio.cancel();
        status.0 = format!("Installed {}", kind.name());
        return;
    }
    let removing = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if let Some(mut local) = editor.tree.free_grid() {
        if studio.armed.is_some() {
            status.0 = "Select the ship or island to place a grid asset".into();
        } else if studio.select {
            editor.tree.pick(
                &local,
                hit.cell,
                removing,
                keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
            );
        } else {
            let rotate = editor.rotate_click || keys.pressed(KeyCode::AltLeft);
            if !rotate && !removing && matches!(editor.material, BlockKind::Water | BlockKind::Foam)
            {
                status.0 = "Water belongs to the simulation grid".into();
                return;
            }
            apply_click(&mut local, editor, hit, rotate, removing, false);
        }
        return;
    }
    if let Some(index) = studio.armed {
        status.0 = studio.assets[index].place(world, editor, hit, id == selection.island);
        studio.cancel();
        return;
    }
    if studio.select {
        editor.tree.pick(
            world,
            hit.cell,
            removing,
            keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        );
        return;
    }
    let rotate = editor.rotate_click || keys.pressed(KeyCode::AltLeft);
    if id == selection.island && !removing && !rotate && !harbor::inside(hit.cell + hit.normal) {
        status.0 = "Island boundary reached".into();
        return;
    }
    let derived = id == selection.island && water.flows.contains_key(&(hit.cell + hit.normal));
    apply_click(world, editor, hit, rotate, removing, derived);
}

fn apply_click(
    world: &mut VoxelWorld,
    editor: &mut EditorState,
    hit: Hit,
    rotate: bool,
    removing: bool,
    derived: bool,
) {
    let Some(&source) = world.blocks.get(&hit.cell) else {
        return;
    };
    if removing && let Some(m) = aether_sandbox::machines::at(&world.blocks, hit.cell) {
        let changes = m
            .cells()
            .map(|pos| hierarchy::Change {
                pos,
                before: Some((world.blocks[&pos], editor.tree.owner(pos))),
                after: None,
            })
            .collect();
        hierarchy::commit(world, editor, changes);
        return;
    }
    let owner = editor.tree.owner(hit.cell);
    let before = Some((source, owner));
    let (pos, before, after) = if rotate {
        let axis = match source.axis {
            GrainAxis::X => GrainAxis::Y,
            GrainAxis::Y => GrainAxis::Z,
            GrainAxis::Z => GrainAxis::X,
        };
        (hit.cell, before, Some((Block { axis, ..source }, owner)))
    } else if removing {
        if world.blocks.len() <= 1 {
            return;
        }
        (hit.cell, before, None)
    } else {
        let target = hit.cell + hit.normal;
        let displaced = world.blocks.get(&target);
        if displaced.is_some_and(|b| !water::liquid(b)) {
            return;
        }
        (
            target,
            // Generated flow is recreated by the solver on undo. Restoring it
            // as an authored block would turn a temporary stream into a spring.
            displaced
                .filter(|_| !derived)
                .map(|&b| (b, editor.tree.owner(target))),
            Some((
                Block {
                    kind: editor.material,
                    axis: source.axis,
                },
                owner,
            )),
        )
    };
    hierarchy::commit(
        world,
        editor,
        vec![hierarchy::Change { pos, before, after }],
    );
}

fn sync_voxel_scene(
    mut commands: Commands,
    selection: Res<Selection>,
    bodies: Query<&Body>,
    entities: Query<Entity, With<VoxelEntity>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
    debug: Res<DebugState>,
    fitting_maps: Res<fittings::Maps>,
    mut last_render: Local<Option<(u64, DebugState)>>,
) {
    let world = &bodies.get(selection.ship).unwrap().world;
    if *last_render == Some((world.revision, *debug)) {
        return;
    }
    for entity in &entities {
        commands.entity(entity).despawn();
    }
    let samples = debug.samples.then(terrain::samples);
    let blocks = samples.as_ref().unwrap_or(&world.blocks);
    let parent = commands
        .spawn((
            VoxelEntity,
            Transform::IDENTITY,
            Visibility::Inherited,
            ChildOf(selection.ship),
        ))
        .id();
    let mut blocks = blocks.clone();
    let devices = aether_sandbox::machines::detect(&blocks);
    aether_sandbox::models::spawn(
        &mut commands,
        parent,
        &mut blocks,
        &devices,
        &mut meshes,
        &mut materials,
    );
    spawn_blocks(
        &mut commands,
        parent,
        &blocks,
        *debug,
        &mut meshes,
        &mut materials,
        &asset_server,
        &fitting_maps,
    );
    *last_render = Some((world.revision, *debug));
}

// Static grids and independently moving assets share the same local-space meshing.
fn spawn_blocks(
    commands: &mut Commands,
    parent: Entity,
    blocks: &HashMap<IVec3, Block>,
    debug: DebugState,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asset_server: &AssetServer,
    fitting_maps: &fittings::Maps,
) {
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
            .map(|maps| load_clamped_texture(asset_server, maps.normal.clone(), false));
        let depth_map = technical_maps
            .as_ref()
            .map(|maps| load_clamped_texture(asset_server, maps.height.clone(), false));
        let orm_texture = technical_maps
            .as_ref()
            .map(|maps| load_clamped_texture(asset_server, maps.orm.clone(), false));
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
                asset_server,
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
            asset_server,
            "voxel_materials/wooden_plank/textures/end_grain.png".to_owned(),
            true,
        )),
        perceptual_roughness: 0.68,
        reflectance: 0.32,
        base_color: Color::srgb(1.0, 0.87, 0.76),
        ..default()
    });
    let mut layers = Vec::new();
    if debug.topology {
        let diagnostic = materials.add(StandardMaterial {
            unlit: true,
            ..default()
        });
        layers.push((inspect_surfaces(blocks), diagnostic, false));
    } else {
        let border = materials.add(border_material());
        let brass = materials.add(StandardMaterial {
            base_color_texture: Some(fitting_maps.get(aether_voxels::detail::Detail::Brass)),
            ..brass_material()
        });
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
        if !terrain.faces.positions.is_empty()
            || !terrain.skin.positions.is_empty()
            || !terrain.foliage.positions.is_empty()
        {
            let material = StandardMaterial {
                base_color_texture: Some(load_clamped_texture(
                    asset_server,
                    "voxel_materials/terrain/textures/base_color.png".into(),
                    true,
                )),
                normal_map_texture: Some(load_clamped_texture(
                    asset_server,
                    "voxel_materials/terrain/textures/normal.png".into(),
                    false,
                )),
                occlusion_texture: Some(load_clamped_texture(
                    asset_server,
                    "voxel_materials/terrain/textures/orm.png".into(),
                    false,
                )),
                metallic_roughness_texture: Some(load_clamped_texture(
                    asset_server,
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
            layers.push((terrain.foliage, atlas.clone(), true));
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
                    base_color_texture: Some(
                        asset_server.load("voxel_materials/iron/textures/base_color.png"),
                    ),
                    metallic: 0.65,
                    perceptual_roughness: 0.42,
                    ..default()
                }),
                false,
            ));
        }
        for (batch, material) in fittings::build(blocks, fitting_maps) {
            layers.push((batch, materials.add(material), false));
        }
        for m in greedy_mesh_filtered(blocks, |_| true, |m| m.kind == BlockKind::Glass) {
            let handle = material_handles[&m.material.kind].clone();
            layers.push((SurfaceBatch::clamped(m), handle, false));
        }
    }
    for (batch, material, tangents) in layers {
        if batch.positions.is_empty() {
            continue;
        }
        if debug.no_ao
            && let Some(m) = materials.get_mut(&material)
        {
            m.occlusion_texture = None;
        }
        if debug.wireframe {
            commands.spawn((
                Mesh3d(meshes.add(wire(&batch))),
                MeshMaterial3d(materials.add(wire_material())),
                ChildOf(parent),
                WireframeEntity,
            ));
        }
        let mut mesh = batch.into_mesh();
        if tangents {
            mesh.generate_tangents()
                .expect("textured surfaces have non-degenerate UVs");
        }
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            ChildOf(parent),
        ));
    }
}

// SurfaceBatch stores a quad as two triangles with a shared diagonal.
// Individual triangular facets have their own vertices and keep all three edges.
fn wire_indices(mut indices: &[u32]) -> Vec<u32> {
    let mut lines = Vec::with_capacity(indices.len() * 4 / 3);
    while let [a, b, c, rest @ ..] = indices {
        if let [d, e, f, tail @ ..] = rest
            && a == d
            && c == e
        {
            lines.extend([*a, *b, *b, *c, *c, *f, *f, *a]);
            indices = tail;
        } else {
            lines.extend([*a, *b, *b, *c, *c, *a]);
            indices = rest;
        }
    }
    lines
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

fn wire_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.13, 0.85, 0.92),
        unlit: true,
        depth_bias: 2.,
        ..default()
    }
}
fn wire(batch: &SurfaceBatch) -> Mesh {
    Mesh::new(
        bevy::mesh::PrimitiveTopology::LineList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, batch.positions.clone())
    .with_inserted_indices(bevy::mesh::Indices::U32(wire_indices(&batch.indices)))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_block_has_a_textured_surface_in_a_free_entity() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let assets = app.world().resource::<AssetServer>().clone();
        let maps = fittings::Maps::new(&mut app.world_mut().resource_mut::<Assets<Image>>());
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let world = app.world_mut();
        for kind in BlockKind::ALL.into_iter().chain(harbor::PALETTE) {
            let parent = world.spawn_empty().id();
            let blocks = HashMap::from([(IVec3::ZERO, Block::from(kind))]);
            spawn_blocks(
                &mut world.commands(),
                parent,
                &blocks,
                default(),
                &mut meshes,
                &mut materials,
                &assets,
                &maps,
            );
            world.flush();
            let textured = world
                .get::<Children>(parent)
                .into_iter()
                .flatten()
                .any(|child| {
                    let handle = world
                        .get::<MeshMaterial3d<StandardMaterial>>(*child)
                        .unwrap();
                    let mat = materials.get(&handle.0).unwrap();
                    mat.alpha_mode != AlphaMode::Add && mat.base_color_texture.is_some()
                });
            assert!(textured, "Missing texture for {kind:?}");
        }
    }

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
            apply_click(&mut world, &mut editor, hit, true, false, false);
            assert_eq!(world.blocks.len(), 1);
            assert_eq!(
                world.blocks[&hit.cell],
                Block {
                    kind: BlockKind::Trunk,
                    axis
                }
            );
            apply_click(&mut world, &mut editor, hit, false, false, false);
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
        for kind in aether_sandbox::ITEMS {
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
        assert!(!world.blocks.values().any(|b| b.kind == BlockKind::Rope));
    }

    #[test]
    fn oriented_hull_survives_history_and_blueprint_round_trip() {
        let mut world = new_ship_world();
        let original = world.blocks.clone();
        let mut editor = EditorState::default();
        let cell = IVec3::new(-12, 19, 6);
        apply_click(
            &mut world,
            &mut editor,
            Hit {
                cell,
                normal: IVec3::Y,
            },
            false,
            true,
            false,
        );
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
        let (_, hit) = objects::trace(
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
    fn wireframe_omits_quad_diagonals_and_preserves_triangles() {
        assert_eq!(
            wire_indices(&[0, 1, 2, 0, 2, 3, 4, 5, 6]),
            [0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 4]
        );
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
