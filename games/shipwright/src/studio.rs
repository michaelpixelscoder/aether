//! Shared web/native workspace. UI requests are applied in Update before picking.
use super::*;
use bevy_egui::{EguiContexts, egui};
use egui::{Color32 as C, RichText as TextStyle, Ui, pos2, vec2};
use hierarchy::{Bounds, Change, Tree};
use library::Asset;
#[derive(Default, Copy, Clone, PartialEq)]
enum Action {
    #[default]
    None,
    Undo,
    Redo,
    Frame,
    Save,
    Paint,
    Rotate,
    Delete,
    Extract,
    Detach(bool),
    Release(usize, usize),
    Group,
    EntityGroup,
    Skiff,
    Copy(usize),
    Float(usize),
    Import,
    Export,
    Reset,
    New,
    Arm(usize),
}
#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum DockTab {
    #[default]
    Library,
    Fabric,
}
impl DockTab {
    const TABS: [(Self, &'static str); 2] =
        [(Self::Library, "Library"), (Self::Fabric, "Fabric Editor")];
}
#[derive(Resource)]
pub struct Studio {
    tab: DockTab,
    pub can_deselect: bool,
    pub hover_part: Option<usize>,
    pub machine: Option<aether_sandbox::machines::Kind>,
    pub facing: usize,
    pub gizmo: Option<gizmo::Gizmo>,
    pub placing: Option<rig::Pattern>,
    pub pin: Option<rig::Pin>,
    pub hover_pin: Option<rig::Pin>,
    pub rebind: Option<(usize, usize)>,
    cloud: library::Cloud,
    brush: [u8; 3],
    dimensions: [usize; 2],
    filter: u8,
    pub toggle: bool,
    pub switch: bool,
    pub select: bool,
    pub rect: egui::Rect,
    pub held: Option<(IVec3, f32)>,
    pub armed: Option<usize>,
    pub assets: Vec<Asset>,
    action: Action,
    typing: bool,
    blocked: bool,
    hidden: bool,
    pub(super) hour: f32,
    pub(super) cycle: bool,

    search: String,
}
impl Default for Studio {
    fn default() -> Self {
        Self {
            tab: default(),
            switch: true,
            toggle: false,
            select: false,
            rect: egui::Rect::NOTHING,
            held: None,
            armed: None,
            assets: vec![],
            can_deselect: false,
            hover_part: None,
            machine: None,
            facing: 0,
            gizmo: None,
            placing: None,
            pin: None,
            hover_pin: None,
            rebind: None,
            cloud: default(),
            brush: [240, 170, 56],
            dimensions: [12, 8],
            filter: 0,
            action: default(),
            typing: false,
            blocked: false,
            hidden: false,
            hour: 12.,
            cycle: false,

            search: String::new(),
        }
    }
}
impl Studio {
    pub fn aspect(&self) -> f32 {
        if self.rect.is_positive() {
            self.rect.width() / self.rect.height()
        } else {
            1.7
        }
    }
    pub fn over(&self, w: &Window) -> bool {
        !self.blocked
            && w.cursor_position()
                .is_some_and(|p| self.rect.contains(pos2(p.x, p.y)))
    }
    pub fn focus_edit(&mut self) {
        if self.action == Action::None {
            self.action = Action::Frame;
        }
    }
    pub fn cancel(&mut self) {
        self.machine = None;
        self.gizmo = None;
        self.placing = None;
        self.pin = None;
        self.rebind = None;
        self.hover_pin = None;
        self.armed = None;
        self.held = None;
    }
}
// Keep Tab from also moving egui focus to a menu and consuming the next shortcut.
pub fn reserve_tab(studio: Res<Studio>, mut contexts: Query<&mut bevy_egui::EguiInput>) {
    if !studio.typing {
        for mut input in &mut contexts {
            input.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Tab,
                        ..
                    }
                )
            });
        }
    }
}
pub fn keys(
    mut s: ResMut<Studio>,
    keys: Res<ButtonInput<KeyCode>>,
    sel: Res<Selection>,
    scenes: Res<harbor::Scenes>,
    mut bodies: Query<&mut Body>,
    mut debug: ResMut<DebugState>,
    mut status: ResMut<BlueprintStatus>,
) {
    if s.typing {
        return;
    }
    use KeyCode::*;
    let key = |k| keys.just_pressed(k);
    let ctrl = keys.pressed(ControlLeft)
        || keys.pressed(ControlRight)
        || keys.pressed(SuperLeft)
        || keys.pressed(SuperRight);
    if key(KeyI) {
        s.switch = true
    }
    if key(Tab) {
        s.toggle = true;
    }
    if key(KeyH) {
        s.hidden = !s.hidden
    }
    if key(KeyF) {
        s.action = Action::Frame
    }
    if key(KeyB) {
        debug.topology = !debug.topology;
    }
    if key(KeyW) {
        debug.wireframe = !debug.wireframe;
    }
    if key(KeyM) && !scenes.island && sel.editing {
        debug.samples = !debug.samples;
    }
    let Ok(mut body) = bodies.get_mut(sel.active) else {
        return;
    };
    if key(Escape) {
        s.cancel();
        body.editor.tree.clear();
        status.0.clear();
    }
    if ctrl && key(KeyS) {
        s.action = Action::Save;
        return;
    }
    if s.placing.is_some() {
        return;
    }
    if ctrl {
        if key(KeyZ) {
            s.action = if keys.pressed(ShiftLeft) || keys.pressed(ShiftRight) {
                Action::Redo
            } else {
                Action::Undo
            }
        }
        return;
    }
    if !sel.editing && !body.editor.tree.deselected && (key(KeyR) || key(KeyG)) {
        s.cancel();
        s.gizmo = Some(gizmo::Gizmo {
            rotate: key(KeyR),
            ..default()
        });
        return;
    }
    if key(Delete) || key(Backspace) {
        s.action = Action::Delete
    }
    if !sel.editing {
        return;
    }
    if key(KeyS) || key(KeyA) {
        s.select = key(KeyS);
        s.cancel();
    }
    for (k, &kind) in BlockKind::KEYS.into_iter().zip(body.palette) {
        if key(k) {
            body.editor.material = kind;
            s.select = false;
            s.cancel();
        }
    }
}
pub fn actions(
    mut s: ResMut<Studio>,
    sel: Res<Selection>,
    mut bodies: Query<(&mut Body, &Transform)>,
    mut camera: Query<&mut OrbitCamera>,
    mut status: ResMut<BlueprintStatus>,
    mut debug: ResMut<DebugState>,
) {
    let _time = aether_sandbox::profile::scope("editor.actions");
    let st = &mut *s;
    if st.armed.is_none() && st.action == Action::None {
        st.cloud.poll(&mut st.assets, &mut status);
    }
    for (mut body, _) in &mut bodies {
        let Body { editor, world, .. } = &mut *body;
        editor.tree.refresh(world);
    }
    let (mut body, pose) = bodies.get_mut(sel.active).unwrap();
    let Body {
        editor: e,
        world: w,
        palette,
        ..
    } = &mut *body;
    let t = &mut e.tree;
    if !sel.editing && (!t.picked.is_empty() || t.anchor.is_some()) {
        t.clear();
    } else if sel.editing && t.deselected {
        t.select(0);
    }
    let action = std::mem::take(&mut s.action);
    if t.deselected && matches!(action, Action::Frame | Action::Delete | Action::Save) {
        return;
    }
    if action == Action::Delete
        && (!sel.editing
            || t.nodes[t.focus]
                .part
                .as_ref()
                .is_some_and(|p| !p.voxels.is_empty() && p.voxels.len() == t.picked.len()))
    {
        let id = t.focus;
        if id == 0 || t.nodes[id].group {
            status.0 = "Select an individual entity to delete".into();
            return;
        }
        s.cancel();
        if let Some(part) = t.nodes[id].part.take() {
            // Keep node indices stable for the hierarchy, undo history and remote pins.
            e.tree.deselect();
            let mut released = vec![];
            for owner in [sel.ship, sel.island] {
                let Ok((mut other, _)) = bodies.get_mut(owner) else {
                    continue;
                };
                let tree = &mut other.editor.tree;
                for line in 0..tree.nodes.len() {
                    let Some(rope) = tree.nodes[line].part.as_ref() else {
                        continue;
                    };
                    for (end, pin) in rope.pins.into_iter().enumerate() {
                        if let Some(pin) = pin
                            && pin.body == sel.active
                            && pin.target == Some(id)
                        {
                            released.push(ReleasedPin {
                                owner,
                                line,
                                end,
                                pin,
                            });
                            tree.bind(line, end, None);
                        }
                    }
                }
            }
            let mut active = bodies.get_mut(sel.active).unwrap().0;
            active.editor.undo.push(Edit {
                changes: vec![],
                local: None,
                detached: Some((id, Some(part))),
                released,
            });
            active.editor.redo.clear();
        } else {
            let changes = w
                .blocks
                .iter()
                .filter(|(p, _)| t.owner(**p) == id)
                .map(|(&pos, &b)| Change {
                    pos,
                    before: Some((b, id)),
                    after: None,
                })
                .collect::<Vec<_>>();
            if changes.len() == w.blocks.len() {
                status.0 = "Keep at least one block in the scene grid".into();
                return;
            }
            hierarchy::commit(w, e, changes);
            e.tree.deselect();
        }
        if sel.editing {
            s.toggle = true;
        }
        status.0 = "Entity deleted".into();
        return;
    }
    if action == Action::None {
        return;
    }
    status.0.clear();
    match action {
        Action::Release(line, end) => {
            s.cancel();
            t.bind(line, end, None);
        }
        Action::Frame => {
            let b = t.bounds();
            if b.count == 0 {
                return;
            }
            let mut cam = camera.single_mut().unwrap();
            cam.center = pose.transform_point(b.center());
            let span = b.size().as_vec3();
            let rot = Quat::from_euler(EulerRot::YXZ, cam.yaw, cam.pitch, 0.);
            let size = |axis: Vec3| span.dot((pose.rotation.inverse() * rot * axis).abs());
            cam.target_radius = (size(Vec3::Y).max(size(Vec3::X) / s.aspect()) * 2.05
                + size(Vec3::Z) * 0.5)
                .clamp(2., 1200.);
            cam.radius = cam.target_radius;
            debug.samples = false;
        }
        Action::Save => {
            if t.bounds().count == 0 {
                return;
            }
            let name = if t.picked.is_empty() {
                t.nodes[t.focus].name.clone()
            } else {
                format!(
                    "Selection {}",
                    s.assets.iter().filter(|a| a.custom).count() + 1
                )
            };
            let asset = if let Some(part) = &t.nodes[t.focus].part {
                if t.nodes[t.focus].group {
                    status.0 = "Select a child to save its asset".into();
                    return;
                }
                Asset {
                    name,
                    cells: part
                        .voxels
                        .iter()
                        .copied()
                        .filter(|(p, _)| t.picked.is_empty() || t.picked.contains(p))
                        .collect(),
                    pattern: part.sheet.clone(),
                    custom: true,
                    key: String::new(),
                    preview: None,
                }
            } else {
                Asset::capture(name, w, t, t.focus, true)
            };
            s.cancel();
            s.tab = DockTab::Library;
            s.search.clear();
            s.filter = 0;
            s.cloud.save(asset);
            status.0 = "Saving to server…".into();
        }
        Action::Copy(i) => {
            s.cloud
                .request("/copy", Some(serde_json::to_vec(&s.assets[i].key).unwrap()));
            status.0 = "Copying to code…".into();
        }
        Action::Skiff => {
            let mut berth = if sel.active == sel.island {
                aether_sandbox::machines::BERTH + Vec3::Y * 4.
            } else {
                Vec3::new(0., 29., 46.)
            };
            let cells = aether_sandbox::machines::skiff();
            while t.nodes.iter().enumerate().any(|(i, n)| {
                n.part.as_ref().is_some_and(|p| !p.voxels.is_empty())
                    && t.local_pose(i).translation.distance(berth) < 23.
            }) || cells
                .keys()
                .any(|p| w.blocks.contains_key(&(*p + berth.as_ivec3())))
            {
                berth.z += 24.;
            }
            t.select(0);
            t.attach(
                "Aether skiff",
                rig::Part {
                    dynamic: true,
                    pose: Transform::from_translation(berth),
                    voxels: cells.into_iter().collect(),
                    ..default()
                },
                false,
            );
            s.cancel();
            s.action = Action::Frame;
            status.0 = "Skiff ready · Play, click to focus, E at the helm".into();
        }
        Action::EntityGroup => {
            let center = t.bounds().center();
            t.attach(
                "Entity group",
                rig::Part {
                    pose: Transform::from_translation(center),
                    ..default()
                },
                true,
            );
        }
        Action::Float(i) => {
            let a = &s.assets[i];
            if a.cells.len() > 12000 {
                status.0 = "Select a smaller prefab (12k maximum)".into();
                return;
            }
            let center = t.bounds().center() + Vec3::Y * (t.bounds().size().y as f32 * 0.5 + 1.);
            t.attach(
                &a.name,
                rig::Part {
                    pose: Transform::from_translation(center),
                    voxels: a.cells.clone(),
                    ..default()
                },
                false,
            );
        }
        Action::Arm(i) => {
            if let Some(pattern) = s.assets[i].pattern.clone() {
                s.cancel();
                s.placing = Some(pattern);
                return;
            }
            if s.assets[i]
                .cells
                .iter()
                .any(|(_, b)| !palette.contains(&b.kind))
            {
                status.0 = "Select a compatible ship or island first".into();
                return;
            }
            if !sel.editing {
                s.toggle = true;
                s.action = Action::Arm(i);
                return;
            }
            s.armed = Some(i);
            s.select = false;
            debug.samples = false;
        }
        Action::Group => {
            let id = t.add(
                if t.nodes[t.focus].part.is_some() {
                    0
                } else {
                    t.parent()
                },
                "Voxel group",
                true,
            );
            t.select(id);
        }
        Action::Import if sel.active == sel.ship => import_blueprint(w, e, &mut status),
        Action::Export if sel.active == sel.ship => export_blueprint(w, &mut status),
        Action::New | Action::Reset if sel.active == sel.ship => {
            let rev = w.revision + 1;
            let (world, tree) = if action == Action::New {
                (
                    VoxelWorld::single(IVec3::ZERO, BlockKind::WoodenPlank.into()),
                    Tree::new("Untitled ship", "Hull"),
                )
            } else {
                cloudrunner::build()
            };
            *w = world;
            w.revision = rev;
            *e = EditorState { tree, ..default() };
        }
        Action::Detach(dynamic) if sel.editing => {
            if let Err(message) = hierarchy::detach(w, e, dynamic) {
                status.0 = message.into();
            } else {
                s.select = false;
                status.0 = if dynamic {
                    "Dynamic voxels · Start simulation in Dynamic".into()
                } else {
                    "Free voxels · Choose Static or Dynamic in Details".into()
                };
            }
        }
        Action::Undo | Action::Redo => {
            s.cancel();
            let restoring = action == Action::Undo;
            let history = if restoring { &e.undo } else { &e.redo };
            let Some(edit) = history.last() else { return };
            let released = edit.released.clone();
            if restoring {
                undo(w, e)
            } else {
                redo(w, e)
            }
            e.tree.refresh(w);
            for ReleasedPin {
                owner,
                line,
                end,
                pin,
            } in released
            {
                let Ok((mut other, _)) = bodies.get_mut(owner) else {
                    continue;
                };
                let tree = &mut other.editor.tree;
                if line >= tree.nodes.len() || !tree.is_rope(line) {
                    continue;
                }
                let current = tree.nodes[line].part.as_ref().unwrap().pins[end];
                if restoring && current.is_none() {
                    tree.bind(line, end, Some(pin));
                } else if !restoring
                    && current.is_some_and(|p| p.body == pin.body && p.target == pin.target)
                {
                    tree.bind(line, end, None);
                }
            }
            return;
        }
        Action::Paint | Action::Rotate | Action::Delete | Action::Extract if sel.editing => {
            let mut local = t.free_grid();
            if local.is_some()
                && (action == Action::Extract
                    || action == Action::Paint
                        && matches!(e.material, BlockKind::Water | BlockKind::Foam))
            {
                return;
            }
            let w = local.as_mut().unwrap_or(w);
            if action == Action::Delete && t.picked.len() == w.blocks.len() {
                status.0 = "Keep at least one block in the scene grid".into();
                return;
            }
            if t.picked.is_empty() {
                return;
            }
            let owner = if action == Action::Extract {
                Some(t.add(t.parent(), "Grid item", false))
            } else {
                None
            };
            let changes = t
                .picked
                .iter()
                .filter_map(|&pos| {
                    let b = *w.blocks.get(&pos)?;
                    let old = t.owner(pos);
                    let after = match action {
                        Action::Delete => None,
                        Action::Paint => Some((
                            Block {
                                kind: e.material,
                                ..b
                            },
                            old,
                        )),
                        Action::Rotate => Some((
                            Block {
                                axis: match b.axis {
                                    GrainAxis::X => GrainAxis::Y,
                                    GrainAxis::Y => GrainAxis::Z,
                                    GrainAxis::Z => GrainAxis::X,
                                },
                                ..b
                            },
                            old,
                        )),
                        _ => Some((b, owner.unwrap())),
                    };
                    Some(Change {
                        pos,
                        before: Some((b, old)),
                        after,
                    })
                })
                .collect();
            if let Some(i) = owner {
                t.select(i)
            }
            hierarchy::commit(w, e, changes);
        }
        _ => {}
    }
    e.tree.refresh(w);
    if matches!(action, Action::Import | Action::New | Action::Reset) {
        s.cancel();
        debug.samples = false;
        camera.single_mut().unwrap().frame(w, pose);
    }
}
pub fn lighting(
    mut s: ResMut<Studio>,
    time: Res<Time>,
    mut sun: Query<(&mut DirectionalLight, &mut Transform)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fill: Query<&mut PointLight>,
    mut skies: Query<&mut bevy::core_pipeline::Skybox>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    baked: Query<
        &MeshMaterial3d<StandardMaterial>,
        (With<harbor::IslandMesh>, Without<WireframeEntity>),
    >,
) {
    let _time = aether_sandbox::profile::scope("scene.lighting");
    if s.cycle {
        s.hour = (s.hour + time.delta_secs() * 0.4) % 24.;
    }
    let angle = (s.hour - 12.) * std::f32::consts::PI / 12.;
    let day = (angle.cos() * 0.85 + 0.15).clamp(0., 1.);
    let warm = (1. - angle.cos().abs() * 2.5).max(0.);
    let tint = Color::linear_rgb(
        0.09 + 0.91 * day + 0.38 * warm,
        0.14 + 0.86 * day + 0.1 * warm,
        0.31 + 0.69 * day,
    );
    for (mut l, mut tr) in &mut sun {
        l.illuminance = 800. + 10200. * day;
        l.color = tint;
        tr.rotation = Quat::from_euler(EulerRot::YXZ, angle - 0.26, -0.23 - 0.88 * day, 0.);
    }
    for mut sky in &mut skies {
        sky.brightness = aether_app::skybox::DAY_BRIGHTNESS * (0.045 + 0.955 * day + 0.16 * warm);
    }
    ambient.brightness = 145. + 475. * day;
    for mut l in &mut fill {
        l.intensity = 840000. * (0.12 + 0.88 * day);
    }
    for handle in &baked {
        if materials
            .get(handle)
            .is_some_and(|m| m.unlit && m.base_color != tint)
        {
            materials.get_mut(handle).unwrap().base_color = tint;
        }
    }
}

const ACCENT: C = C::from_rgb(99, 222, 204);
const DIM: C = C::from_rgb(148, 164, 186);
const GOLD: C = C::from_rgb(235, 184, 106);
const BG: C = C::from_rgb(22, 27, 36);
const HEADER: C = C::from_rgb(31, 38, 50);
fn label(ui: &mut Ui, s: &str) {
    ui.label(TextStyle::new(s).strong().color(DIM).size(11.));
}
fn panel(color: C) -> egui::Frame {
    egui::Frame::new()
        .fill(color)
        .inner_margin(egui::Margin::symmetric(10, 6))
}
fn cube(painter: &egui::Painter, c: egui::Pos2, r: f32, col: C) {
    let a = c + vec2(-r, -r * 0.5);
    let b = c + vec2(0., -r);
    let d = c + vec2(r, -r * 0.5);
    for (points, k) in [
        (vec![a, b, d, c], 1.3),
        (vec![a, c, c + vec2(0., r), a + vec2(0., r)], 1.),
        (vec![c, d, d + vec2(0., r), c + vec2(0., r)], 0.68),
    ] {
        painter.add(egui::Shape::convex_polygon(
            points,
            col.gamma_multiply(k),
            egui::Stroke::NONE,
        ));
    }
}
fn branch(
    ui: &mut Ui,
    tree: &mut Tree,
    i: usize,
    level: usize,
    active: bool,
    click: &mut Option<(usize, bool)>,
) {
    let n = &tree.nodes[i];
    if n.part.is_none() && !n.group && n.bounds.count == 0 {
        return;
    }
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 23.), egui::Sense::click());
    let chosen = active && !tree.deselected && i == tree.focus;
    let c = pos2(row.left() + 10. + level as f32 * 15., row.center().y);
    let p = ui.painter();
    if chosen || response.hovered() {
        p.rect_filled(
            row,
            4.,
            if chosen {
                C::from_rgb(32, 75, 79)
            } else {
                HEADER
            },
        );
    }
    if n.group {
        let a = if n.open {
            [(-4., -2.), (4., -2.), (0., 3.)]
        } else {
            [(-2., -4.), (-2., 4.), (3., 0.)]
        };
        p.add(egui::Shape::convex_polygon(
            a.map(|(x, y)| c + vec2(x, y)).to_vec(),
            DIM,
            egui::Stroke::NONE,
        ));
        p.rect_filled(
            egui::Rect::from_center_size(c + vec2(17., 1.), vec2(14., 10.)),
            2.,
            GOLD,
        );
        p.rect_filled(
            egui::Rect::from_center_size(c + vec2(14., -4.), vec2(8., 4.)),
            1.,
            GOLD,
        );
    } else {
        cube(p, c + vec2(17., 0.), 6., DIM);
    }
    p.text(
        c + vec2(32., 0.),
        egui::Align2::LEFT_CENTER,
        &n.name,
        egui::FontId::proportional(13.),
        if chosen { ACCENT } else { C::from_gray(215) },
    );
    if response.clicked() {
        if n.group
            && response
                .interact_pointer_pos()
                .is_some_and(|p| p.x < c.x + 10.)
        {
            tree.nodes[i].open = !n.open;
        } else {
            *click = Some((i, response.double_clicked()));
        }
    }
    if tree.nodes[i].open {
        for j in 1..tree.nodes.len() {
            if tree.nodes[j].parent == Some(i) {
                branch(ui, tree, j, level + 1, active, click)
            }
        }
    }
}
fn transform_fields(ui: &mut Ui, pose: &mut Transform, pivot: Vec3) -> bool {
    let mut changed = false;
    for rotation in [false, true] {
        let (x, y, z) = pose.rotation.to_euler(EulerRot::XYZ);
        let mut values = if rotation {
            [x.to_degrees(), y.to_degrees(), z.to_degrees()]
        } else {
            pose.translation.to_array()
        };
        let mut edited = false;
        ui.horizontal(|ui| {
            for (axis, value) in ["X", "Y", "Z"].into_iter().zip(&mut values) {
                let field = egui::DragValue::new(value)
                    .prefix(axis)
                    .speed(if rotation { 0.5 } else { 0.1 })
                    .suffix(if rotation { "°" } else { "" });
                edited |= ui.add(field).changed();
            }
        });
        if edited {
            changed = true;
            if rotation {
                let [x, y, z] = values.map(f32::to_radians);
                rig::rigid::rotate_to(pose, pivot, Quat::from_euler(EulerRot::XYZ, x, y, z));
            } else {
                pose.translation = Vec3::from_array(values);
            }
        }
    }
    changed
}
fn details(ui: &mut Ui, body: &mut Body, root: &mut Transform, s: &mut Studio, sel: &Selection) {
    let editing = sel.editing;
    let t = &mut body.editor.tree;
    let id = t.focus;
    if t.deselected {
        label(ui, "DETAILS");
        ui.label("Nothing selected");
        return;
    }
    let selected_machine = t.anchor.filter(|p| t.picked.contains(p)).and_then(|p| {
        let local = t.free_grid();
        aether_sandbox::machines::at(&local.as_ref().unwrap_or(&body.world).blocks, p)
            .filter(|m| m.cells().count() == t.picked.len())
    });
    ui.horizontal(|ui| {
        label(ui, "DETAILS");
        ui.separator();
        ui.colored_label(
            ACCENT,
            if let Some(machine) = selected_machine {
                machine.kind.name()
            } else if !t.picked.is_empty() {
                "Voxel selection"
            } else if let Some(part) = &t.nodes[id].part {
                if t.nodes[id].group {
                    "Entity group"
                } else if let Some(p) = &part.sheet {
                    if p.height == 1 { "Rope" } else { "Fabric" }
                } else {
                    "Free voxels"
                }
            } else if t.nodes[id].group {
                "Voxel group"
            } else {
                "Grid item"
            },
        );
    });
    if !editing && !t.nodes[id].group && ui.button("Delete entity").clicked() {
        s.action = Action::Delete;
    }
    if editing
        && !t.picked.is_empty()
        && ui
            .button(selected_machine.map_or_else(
                || format!("Delete {} selected voxels", t.picked.len()),
                |m| format!("Delete {}", m.kind.name()),
            ))
            .clicked()
    {
        s.action = Action::Delete;
    }
    s.typing |= ui
        .add(egui::TextEdit::singleline(&mut t.nodes[id].name).desired_width(f32::INFINITY))
        .has_focus();
    if let Some(parent) = t.nodes[id].parent {
        let mut target = parent;
        egui::ComboBox::from_id_salt("parent")
            .selected_text(format!("In   {}", t.nodes[parent].name))
            .show_ui(ui, |ui| {
                for (j, n) in t.nodes.iter().enumerate() {
                    if n.group
                        && (j == 0 || n.part.is_some() == t.nodes[id].part.is_some())
                        && !t.path(j).any(|a| a == id)
                    {
                        ui.selectable_value(&mut target, j, &n.name);
                    }
                }
            });
        if parent != target {
            let world = t.local_pose(id);
            let frame = t.local_pose(target);
            if let Some(part) = t.nodes[id].part.as_mut() {
                part.pose.rotation = frame.rotation.inverse() * world.rotation;
                part.pose.translation =
                    frame.rotation.inverse() * (world.translation - frame.translation);
            }
            t.nodes[id].parent = Some(target);
            t.nodes[target].open = true;
            body.world.revision += 1;
        }
    }
    if let Some(kind) = s.machine {
        ui.colored_label(ACCENT, format!("Place {}", kind.name()));
        if !matches!(
            kind,
            aether_sandbox::machines::Kind::Gravity | aether_sandbox::machines::Kind::Wheel
        ) {
            ui.horizontal(|ui| {
                for (i, name) in ["+X", "+Z", "−X", "−Z"].into_iter().enumerate() {
                    ui.selectable_value(&mut s.facing, i, name);
                }
            });
        }
        ui.label(if kind == aether_sandbox::machines::Kind::Wheel {
            "Click a side face · Esc cancels"
        } else {
            "Click a top face · Esc cancels"
        });
    }
    label(ui, "SIMULATION OPTIONS");
    ui.horizontal_wrapped(|ui| {
        let n = &mut t.nodes[id];
        ui.checkbox(&mut n.collide, "Collide");
        if !n.group
            && let Some(part) = n.part.as_mut()
        {
            if ui
                .selectable_value(&mut part.dynamic, false, "Static")
                .clicked()
            {
                part.freeze();
            }
            ui.selectable_value(&mut part.dynamic, true, "Dynamic");
        } else if n.part.is_none() {
            ui.label("Static grid")
                .on_hover_text("Grid items share the parent grid and transform");
            if editing
                && (!n.group || !t.picked.is_empty())
                && ui
                    .button("Make dynamic")
                    .on_hover_text("Detach the selection as free voxels and enable gravity")
                    .clicked()
            {
                s.action = Action::Detach(true);
            }
        }
    });
    if let Some(part) = t.nodes[id].part.as_mut()
        && !part.voxels.is_empty()
    {
        let bus = aether_sandbox::flight::Bus::inspect(&part.voxels.iter().copied().collect());
        if !bus.devices.is_empty() {
            label(ui, "AETHER · UNLIMITED");
            if bus.lift > 0. {
                ui.label(format!("Lift {:.0} / {:.0} mass", bus.lift, bus.mass));
            } else {
                ui.label(format!("Mass {:.0}", bus.mass));
            }
            if bus.lift > 0. && bus.lift < bus.mass {
                ui.colored_label(GOLD, "Insufficient lift");
            }
            if bus.station().is_none() {
                ui.colored_label(GOLD, "No helm or seat");
            }
            if !part.dynamic {
                ui.colored_label(GOLD, "Enable Dynamic to drive");
            }
            let state = part.flight.get_or_insert_default();
            if bus.lift > 0. {
                ui.checkbox(&mut state.level, "Gravity stabilization");
            }
            if bus
                .devices
                .iter()
                .any(|m| m.kind == aether_sandbox::machines::Kind::Propeller)
            {
                ui.checkbox(&mut state.brake, "Propeller stabilization");
            }
            for m in bus.devices {
                let face = if m.kind == aether_sandbox::machines::Kind::Gravity {
                    "+Y"
                } else {
                    ["+X", "+Z", "−X", "−Z"][aether_sandbox::machines::FACES
                        .iter()
                        .position(|f| *f == m.face)
                        .unwrap()]
                };
                ui.small(format!(
                    "{}   {}    {:?}",
                    m.kind.name(),
                    face,
                    m.base.to_array()
                ));
            }
        }
    }
    if t.is_rope(id) {
        for end in 0..2 {
            let rope = t.nodes[id].part.as_ref().unwrap();
            let pin = rope.pins[end];
            let fixed = rope.graph.nodes[end * (rope.graph.nodes.len() - 1)].is_fixed();
            let name = match pin {
                Some(p) if p.body != sel.active => {
                    if p.body == sel.ship {
                        "Ship"
                    } else {
                        "Island"
                    }
                }
                Some(p) => p
                    .target
                    .and_then(|i| t.nodes.get(i))
                    .map_or("Grid", |n| n.name.as_str()),
                None if fixed => "Fixed",
                None => "Free",
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} · {}",
                    if end == 0 { "Start" } else { "End" },
                    name
                ));
                if ui.button("Pick face").clicked() {
                    s.cancel();
                    s.placing = rope.sheet.clone();
                    s.rebind = Some((id, end));
                }
                if fixed && ui.button("Release").clicked() {
                    s.action = Action::Release(id, end);
                }
            });
        }
    } else if t.nodes[id]
        .part
        .as_ref()
        .is_some_and(|p| !p.voxels.is_empty())
    {
        if ui
            .button("Connect rope")
            .on_hover_text("Click a face on each object or support")
            .clicked()
        {
            s.cancel();
            s.placing = Some(rig::Pattern::new(s.dimensions[0], 1));
        }
        for (i, node) in t.nodes.iter().enumerate() {
            let Some(part) = &node.part else { continue };
            for (end, pin) in part.pins.iter().enumerate() {
                if pin.is_some_and(|pin| pin.body == sel.active && pin.target == Some(id))
                    && ui
                        .button(format!(
                            "Release {} #{} · {}",
                            node.name,
                            i,
                            if end == 0 { "start" } else { "end" }
                        ))
                        .clicked()
                {
                    s.action = Action::Release(i, end);
                }
            }
        }
    }
    if id == 0 && t.picked.is_empty() || t.nodes[id].part.is_some() {
        let pivot = t.pivot();
        if let Some(part) = t.nodes[id].part.as_mut() {
            if transform_fields(ui, &mut part.pose, pivot) {
                part.freeze();
            }
        } else {
            transform_fields(ui, root, pivot);
        }
    }
    if let Some(part) = t.nodes[id].part.as_mut() {
        if let Some(m) = part.mass() {
            ui.label(format!(
                "Mass {:.2} · COM {:.2}, {:.2}, {:.2}",
                m.total, m.center.x, m.center.y, m.center.z
            ))
            .on_hover_text("Relative mass and local center of mass in blocks");
        }
        if let Some(p) = &mut part.sheet {
            if p.height > 1 && ui.button("Paint fabric").clicked() {
                s.tab = DockTab::Fabric;
            }
            let d = &mut p.dynamics;
            egui::Grid::new("flexible_properties")
                .num_columns(2)
                .show(ui, |ui| {
                    for (name, value, min, max) in [
                        ("Thickness", &mut d.thickness, 0.01, 1.),
                        ("Gap ratio", &mut d.gap, 0., 0.8),
                        ("Damping", &mut d.damping, 0., 0.5),
                        ("Wind scale", &mut d.wind, 0., 4.),
                        ("Gravity scale", &mut d.gravity, 0., 4.),
                    ] {
                        ui.label(name);
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.005)
                                .range(min..=max)
                                .max_decimals(3),
                        );
                        ui.end_row();
                    }
                });
        }
        if editing && !part.voxels.is_empty() {
            ui.label(format!(
                "{} voxels · {} selected",
                part.voxels.len(),
                t.picked.len()
            ));
            if !t.picked.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (label, a) in [("Paint", Action::Paint), ("Rotate", Action::Rotate)] {
                        if ui.button(label).clicked() {
                            s.action = a;
                        }
                    }
                });
            }
        }
        ui.label(if !editing {
            "G  Move     R  Rotate"
        } else {
            "Tab for Object Mode"
        });
        ui.horizontal(|ui| {
            if ui.button("Frame  F").clicked() {
                s.action = Action::Frame;
            }
            if !t.nodes[id].group && ui.button("Save to Library").clicked() {
                s.action = Action::Save;
            }
        });
        return;
    }
    let b = t.bounds();
    let size = b.size();
    ui.label(format!(
        "{} voxels     {} × {} × {}",
        b.count, size.x, size.y, size.z
    ));
    let probe = t
        .anchor
        .filter(|a| t.picked.contains(a))
        .or_else(|| t.picked.iter().next().copied())
        .or_else(|| body.editor.hover.map(|h| h.cell));
    if let Some(pos) = probe
        && let Some(block) = body.world.blocks.get(&pos)
    {
        ui.colored_label(
            GOLD,
            if t.picked
                .iter()
                .any(|p| body.world.blocks.get(p) != Some(block))
            {
                "Mixed materials or axes".into()
            } else {
                format!("{}   ·   {:?} axis", block.kind.name(), block.axis)
            },
        );
        ui.monospace(format!(
            "X {}   Y {}   Z {}   ·   {} cm/block",
            pos.x,
            pos.y,
            pos.z,
            aether_voxels::BLOCK_CM
        ));
    }
    if editing && !t.picked.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for (name, a) in [
                ("Paint", Action::Paint),
                ("Rotate", Action::Rotate),
                ("Separate as free voxels", Action::Detach(false)),
                ("Group on grid", Action::Extract),
            ] {
                if ui.button(name).clicked() {
                    s.action = a;
                }
            }
        });
    }
    ui.horizontal(|ui| {
        if ui.button("Save to Library").clicked() {
            s.action = Action::Save;
        }
        if ui.button("Frame  F").clicked() {
            s.action = Action::Frame;
        }
    });
}
fn shelf(ui: &mut Ui, s: &mut Studio, body: &mut Body) {
    ui.horizontal(|ui| {
        for (tab, title) in DockTab::TABS {
            ui.selectable_value(
                &mut s.tab,
                tab,
                TextStyle::new(title).color(ACCENT).strong(),
            );
        }
        ui.separator();
        if s.tab == DockTab::Fabric {
            ui.color_edit_button_srgb(&mut s.brush);
            for rgb in [
                [42, 82, 145],
                [240, 170, 56],
                [246, 236, 206],
                [153, 39, 47],
                [33, 139, 112],
                [21, 30, 45],
            ] {
                let [r, g, b] = rgb;
                if ui
                    .add(egui::Button::new(" ").fill(C::from_rgb(r, g, b)))
                    .clicked()
                {
                    s.brush = rgb
                }
            }
            ui.label("Drag to paint");
            return;
        }
        for (i, text) in ["All", "Code", "User"].into_iter().enumerate() {
            ui.selectable_value(&mut s.filter, i as u8, text);
        }
        if ui.button("Refresh").clicked() {
            s.cloud.started = false;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("+  Save selection").clicked() {
                s.action = Action::Save;
            }
            s.typing |= ui
                .add(
                    egui::TextEdit::singleline(&mut s.search)
                        .hint_text("Search assets")
                        .desired_width(140.),
                )
                .has_focus();
        });
    });
    ui.separator();
    match s.tab {
        DockTab::Library => library_cards(ui, s),
        DockTab::Fabric => paint(ui, s, body),
    }
}
fn library_cards(ui: &mut Ui, s: &mut Studio) {
    let filter = s.search.to_lowercase();
    let h = ui.available_height().clamp(56., 210.);
    egui::ScrollArea::horizontal()
        .id_salt("library-cards")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, a) in s.assets.iter_mut().enumerate() {
                    if s.filter == 1 && a.custom
                        || s.filter == 2 && !a.custom
                        || !a.name.to_lowercase().contains(&filter)
                    {
                        continue;
                    }
                    let (r, response) =
                        ui.allocate_exact_size(vec2(h * 1.25, h), egui::Sense::click());
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        5.,
                        if s.armed == Some(i) {
                            C::from_rgb(32, 75, 79)
                        } else if response.hovered() {
                            C::from_rgb(47, 57, 72)
                        } else {
                            HEADER
                        },
                    );
                    let center = r.center() - vec2(0., 10.);
                    let image =
                        egui::Rect::from_center_size(center, vec2((h - 20.) * 1.428, h - 20.));
                    p.image(
                        a.image(ui.ctx()),
                        image,
                        egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        C::WHITE,
                    );
                    p.text(
                        r.center_bottom() - vec2(0., 5.),
                        egui::Align2::CENTER_BOTTOM,
                        &a.name,
                        egui::FontId::proportional(12.),
                        C::WHITE,
                    );
                    response.context_menu(|ui| {
                        if a.custom && ui.button("Copy to code").clicked() {
                            s.action = Action::Copy(i);
                            ui.close();
                        }
                        if a.pattern.is_none() && ui.button("Add as free entity").clicked() {
                            s.action = Action::Float(i);
                            ui.close();
                        }
                    });
                    if a.custom {
                        let button =
                            egui::Rect::from_min_size(r.min + vec2(3., 3.), vec2(78., 19.));
                        let hover = response.hover_pos().is_some_and(|p| button.contains(p));
                        p.rect_filled(
                            button,
                            3.,
                            if hover { C::from_rgb(39, 112, 103) } else { BG },
                        );
                        p.text(
                            button.center(),
                            egui::Align2::CENTER_CENTER,
                            "Copy to code",
                            egui::FontId::proportional(11.),
                            ACCENT,
                        );
                        if response.clicked()
                            && response
                                .interact_pointer_pos()
                                .is_some_and(|p| button.contains(p))
                        {
                            s.action = Action::Copy(i);
                            continue;
                        }
                    }
                    if response.clicked() {
                        s.action = Action::Arm(i);
                    }
                    response.on_hover_text(if let Some(p) = &a.pattern {
                        format!("{} × {} • Click to pin", p.width, p.height)
                    } else {
                        format!("{} voxels • Right-click for free placement", a.cells.len())
                    });
                }
            });
        });
}
fn palette(ui: &mut Ui, body: &mut Body, s: &mut Studio, editing: bool) {
    let size = ((ui.available_width() + 4.) / body.palette.len() as f32 - 4.).clamp(32., 51.);
    egui::ScrollArea::horizontal()
        .id_salt("blocks")
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.horizontal(|ui| {
                for (i, &k) in body.palette.iter().enumerate() {
                    let (r, res) = ui.allocate_exact_size(vec2(size, 40.), egui::Sense::click());
                    let p = ui.painter();
                    let on = body.editor.material == k;
                    p.rect_filled(
                        r,
                        4.,
                        if on {
                            C::from_rgb(43, 82, 85)
                        } else if res.hovered() {
                            C::from_rgb(52, 62, 73)
                        } else {
                            HEADER
                        },
                    );
                    if on {
                        p.rect_stroke(
                            r,
                            4.,
                            egui::Stroke::new(1.5_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let c = k.color().to_srgba();
                    cube(
                        p,
                        r.center() + vec2(2., 2.),
                        11.,
                        C::from_rgb(
                            (c.red * 295.) as u8,
                            (c.green * 295.) as u8,
                            (c.blue * 295.) as u8,
                        ),
                    );
                    p.text(
                        r.min + vec2(3., 1.),
                        egui::Align2::LEFT_TOP,
                        [
                            "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "−", "=", "C", "+G",
                            "V", "L", "T",
                        ][i],
                        egui::FontId::monospace(10.),
                        DIM,
                    );
                    if res.clicked() {
                        body.editor.material = k;
                        s.cancel();
                        s.select = false;
                        if !editing {
                            s.toggle = true;
                        }
                    }
                    res.on_hover_text(k.name());
                }
            });
        });
}

pub fn profile_scene(
    mut history: ResMut<aether_sandbox::profile::History>,
    selection: Res<Selection>,
    scenes: Res<harbor::Scenes>,
    bodies: Query<&Body>,
    water: Res<water::Water>,
) {
    if !history.visible {
        return;
    }
    let mut grids = 0;
    let mut cells = 0;
    for id in [
        Some(selection.ship),
        scenes.island.then_some(selection.island),
    ]
    .into_iter()
    .flatten()
    {
        let Ok(body) = bodies.get(id) else { continue };
        grids += 1;
        cells += body.world.blocks.len();
        for part in body
            .editor
            .tree
            .nodes
            .iter()
            .filter_map(|n| n.part.as_ref())
        {
            grids += usize::from(!part.voxels.is_empty());
            cells += part.voxels.len();
        }
    }
    history.scene = Some((
        grids,
        cells,
        if scenes.island { water.flows.len() } else { 0 },
    ));
}
pub fn ui(
    mut history: ResMut<aether_sandbox::profile::History>,
    water: Res<water::Water>,
    time: Res<Time>,
    mut play: ResMut<play::Session>,
    immersion: Res<water::underwater::Immersion>,
    mut contexts: EguiContexts,
    mut simulation: ResMut<rig::Simulation>,
    mut camera: Single<(&mut Camera, &GlobalTransform), With<OrbitCamera>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut s: ResMut<Studio>,
    mut sel: ResMut<Selection>,
    mut bodies: Query<(&mut Body, &mut Transform)>,
    scenes: Res<harbor::Scenes>,
    mut debug: ResMut<DebugState>,
    mut status: ResMut<BlueprintStatus>,
) -> Result {
    let _time = aether_sandbox::profile::scope("ui.editor");
    let ctx = contexts.ctx_mut()?;
    let s = &mut *s;
    let debug = &mut *debug;
    ctx.style_mut(|style| {
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = HEADER;
        style.visuals.widgets.inactive.weak_bg_fill = C::from_rgb(44, 53, 68);
        style.visuals.selection.bg_fill = C::from_rgb(35, 97, 96);
        style.visuals.selection.stroke.color = ACCENT;
        style.visuals.override_text_color = Some(C::from_rgb(221, 227, 236));
        style.spacing.interact_size.y = 22.;
        style.spacing.button_padding = vec2(8., 4.);
    });
    let mut groups = 0;
    let mut entities = 0;
    let mut total = 0;
    let ids = if scenes.island {
        vec![sel.island, sel.ship]
    } else {
        vec![sel.ship]
    };
    for &id in &ids {
        let body = bodies.get(id)?.0;
        total += body.world.blocks.len();
        for n in &body.editor.tree.nodes {
            if n.group {
                groups += 1
            } else if n.part.is_some() || n.bounds.count > 0 {
                entities += 1
            }
        }
    }
    s.typing = false;
    if !s.hidden {
        egui::TopBottomPanel::top("banner")
            .frame(panel(HEADER))
            .show(ctx, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(21., 22.), egui::Sense::hover());
                    cube(ui.painter(), r.center(), 9., ACCENT);
                    ui.label(TextStyle::new("SHIPWRIGHT").size(14.).strong());
                    ui.add_space(10.);
                    if ui
                        .button(
                            TextStyle::new(if play.has_snapshot() {
                                "▶ Resume"
                            } else {
                                "▶ Play"
                            })
                            .color(ACCENT)
                            .strong(),
                        )
                        .on_hover_text("Play this scene in first person. Esc returns to editing.")
                        .clicked()
                    {
                        s.cancel();
                        play.start = true;
                    }
                    if ui
                        .add_enabled(play.has_snapshot(), egui::Button::new("↺ Reset"))
                        .on_hover_text("Discard changes since the first Play and restore the scene")
                        .clicked()
                    {
                        s.cancel();
                        play.reset = true;
                    }
                    ui.separator();
                    ui.menu_button("File", |ui| {
                        if ui.button("Switch level     I").clicked() {
                            s.switch = true;
                            ui.close();
                        }
                        ui.add_enabled_ui(sel.active == sel.ship, |ui| {
                            for (text, a) in [
                                ("Import ship (.vox)", Action::Import),
                                ("Export ship (.vox)", Action::Export),
                            ] {
                                if ui.button(text).clicked() {
                                    s.action = a;
                                    ui.close();
                                }
                            }
                            ui.menu_button("Reset ship", |ui| {
                                if ui.button("Start with one block").clicked() {
                                    s.action = Action::New;
                                    ui.close();
                                }
                                if ui.button("Replace with Cloudrunner").clicked() {
                                    s.action = Action::Reset;
                                    ui.close();
                                }
                            });
                        });
                    });
                    ui.menu_button("Edit", |ui| {
                        for (text, a) in [
                            ("Undo     Ctrl Z", Action::Undo),
                            ("Redo     Ctrl Shift Z", Action::Redo),
                            ("New group", Action::Group),
                            ("Save to Library     Ctrl S", Action::Save),
                        ] {
                            if ui.button(text).clicked() {
                                s.action = a;
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("View", |ui| {
                        if ui.button("Frame selection     F").clicked() {
                            s.action = Action::Frame;
                            ui.close();
                        }
                        if ui.button("Hide panels     H").clicked() {
                            s.hidden = true;
                            ui.close();
                        }
                        ui.checkbox(&mut debug.wireframe, "Wireframe     W");
                        ui.checkbox(&mut debug.topology, "Surface debug     B");
                        if !scenes.island {
                            ui.checkbox(&mut debug.samples, "Material samples");
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        for text in [
                            "Tab    Object / Edit",
                            "Drag    Orbit  •  Middle drag    Pan",
                            "Scroll    Zoom  •  F    Frame",
                            "A    Build  •  S    Select",
                            "Object Mode    G Move  •  R Rotate",
                            "Add    Two clicks pin fabric or rope",
                            "Hold right for 1s    Remove",
                            "Build    Shift click removes, Alt click rotates",
                            "Select    Ctrl click toggles",
                            "Shift click    Box from last voxel",
                            "Ctrl + Shift click    Add box",
                            "Esc    Clear or cancel",
                        ] {
                            ui.label(text);
                        }
                    });
                    ui.separator();
                    ui.menu_button(
                        if scenes.island {
                            "Sky Harbor"
                        } else {
                            "Workshop"
                        },
                        |ui| {
                            for (island, name) in [(true, "Sky Harbor"), (false, "Workshop")] {
                                if ui.selectable_label(scenes.island == island, name).clicked() {
                                    s.switch = island != scenes.island;
                                    ui.close();
                                }
                            }
                        },
                    );
                    let mut body = bodies.get_mut(sel.active).unwrap().0;
                    let t = &mut body.editor.tree;
                    for i in t.path(t.focus).collect::<Vec<_>>().into_iter().rev() {
                        if t.deselected {
                            break;
                        }
                        ui.colored_label(DIM, "›");
                        if ui.button(&t.nodes[i].name).clicked() {
                            t.select(i);
                            s.cancel();
                        }
                    }
                });
            });
        egui::TopBottomPanel::bottom("status")
            .frame(panel(HEADER))
            .show(ctx, |ui| {
                let b = bodies.get(sel.active).unwrap().0.editor.tree.bounds();
                let size = b.size();
                ui.horizontal(|ui| {
                    for (axis, d, c) in [
                        ("X", size.x, C::from_rgb(246, 139, 145)),
                        ("Y", size.y, ACCENT),
                        ("Z", size.z, C::from_rgb(123, 181, 255)),
                    ] {
                        ui.colored_label(c, format!("{axis}  {d}"));
                    }
                    ui.separator();
                    ui.label(format!("{} selected", b.count));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{groups} groups"));
                        ui.separator();
                        ui.label(format!("{entities} entities"));
                        ui.separator();
                        ui.label(format!("{total} voxels"));
                        if !status.0.is_empty() {
                            ui.separator();
                            ui.colored_label(GOLD, &status.0);
                        }
                    });
                });
            });
        egui::SidePanel::left("sidebar")
            .default_width(255.)
            .width_range(205.0..=window.width().max(600.) * 0.49)
            .resizable(true)
            .frame(panel(BG))
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("details")
                    .resizable(true)
                    .default_height(267.)
                    .min_height(96.)
                    .frame(panel(HEADER))
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .id_salt("props")
                            .show(ui, |ui| {
                                let (mut body, mut root) = bodies.get_mut(sel.active).unwrap();
                                details(ui, &mut body, &mut root, s, &sel)
                            });
                    });
                ui.horizontal(|ui| {
                    label(ui, "HIERARCHY");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button("+  Add", |ui| {
                            for (name, action) in [
                                ("Flying skiff", Action::Skiff),
                                ("Voxel group", Action::Group),
                                ("Entity group", Action::EntityGroup),
                            ] {
                                if ui.button(name).clicked() {
                                    s.action = action;
                                    ui.close();
                                }
                            }
                            ui.separator();
                            ui.label("Machinery");
                            for kind in aether_sandbox::machines::Kind::ALL {
                                if ui.button(kind.name()).clicked() {
                                    s.cancel();
                                    s.select = false;
                                    s.machine = Some(kind);
                                    if !sel.editing {
                                        s.toggle = true;
                                    }
                                    ui.close();
                                }
                            }
                            ui.separator();
                            ui.label("Tiles / rope nodes");
                            ui.horizontal(|ui| {
                                for v in &mut s.dimensions {
                                    ui.add(egui::DragValue::new(v).range(2..=64));
                                }
                            });
                            for (label, h) in [("Fabric", s.dimensions[1]), ("Rope", 1)] {
                                if ui.button(label).clicked() {
                                    s.cancel();
                                    s.placing = Some(rig::Pattern::new(s.dimensions[0], h));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().id_salt("tree").show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    for &id in &ids {
                        let mut body = bodies.get_mut(id).unwrap().0;
                        let tree = &mut body.editor.tree;
                        let mut click = None;
                        branch(ui, tree, 0, 0, id == sel.active, &mut click);
                        if let Some((i, frame)) = click {
                            if id != sel.active && sel.editing {
                                s.toggle = true;
                            }
                            sel.active = id;
                            tree.select(i);
                            s.cancel();
                            if frame {
                                s.action = Action::Frame;
                            }
                        }
                    }
                });
            });
        egui::TopBottomPanel::bottom("library")
            .resizable(true)
            .default_height(149.)
            .height_range(97.0..=window.height().max(400.) * 0.5)
            .frame(panel(BG))
            .show(ctx, |ui| {
                ui.set_min_height(ui.available_height());
                shelf(ui, s, &mut bodies.get_mut(sel.active).unwrap().0)
            });
        egui::TopBottomPanel::bottom("palette")
            .frame(panel(C::from_rgb(17, 21, 29)))
            .show(ctx, |ui| {
                palette(
                    ui,
                    &mut bodies.get_mut(sel.active).unwrap().0,
                    s,
                    sel.editing,
                )
            });
        egui::TopBottomPanel::top("tools")
            .frame(panel(BG))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button(if sel.editing {
                            "Edit Mode   Tab"
                        } else {
                            "Object Mode   Tab"
                        })
                        .on_hover_text("Toggle with Tab")
                        .clicked()
                    {
                        s.toggle = true;
                    }
                    ui.separator();
                    for (mode, name) in [(true, "Select   S"), (false, "Build   A")] {
                        if ui
                            .selectable_label(
                                sel.editing && s.select == mode && s.armed.is_none(),
                                name,
                            )
                            .clicked()
                        {
                            s.select = mode;
                            s.cancel();
                            if !sel.editing {
                                s.toggle = true;
                            }
                        }
                    }
                    if ui.button("Frame   F").clicked() {
                        s.action = Action::Frame;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button(
                            format!(
                                "Light   {:02}:{:02}",
                                s.hour as i32,
                                ((s.hour.fract()) * 60.) as i32
                            ),
                            |ui| {
                                ui.checkbox(&mut s.cycle, "Day cycle");
                                ui.add(egui::Slider::new(&mut s.hour, 0.0..=24.).text("Hour"));
                                if ui.button("Noon").clicked() {
                                    s.hour = 12.;
                                    s.cycle = false;
                                }
                            },
                        );
                        ui.menu_button("Dynamic", |ui| {
                            let sim = &mut *simulation;
                            if ui
                                .button(if sim.running {
                                    "Stop simulation"
                                } else {
                                    "Start simulation"
                                })
                                .clicked()
                            {
                                sim.running = !sim.running;
                            }
                            ui.add(
                                egui::Slider::new(&mut sim.wind, 0.0..=30.)
                                    .text("Wind speed")
                                    .suffix(" m/s"),
                            );
                            ui.add(
                                egui::Slider::new(&mut sim.gravity, 0.0..=30.)
                                    .text("Gravity")
                                    .suffix(" m/s²"),
                            );
                        });
                        ui.menu_button("Shading ", |ui| {
                            if ui
                                .selectable_label(history.visible, "CPU profile & currents · F3")
                                .clicked()
                            {
                                history.toggle();
                            }
                            if ui.button("Reset shading").clicked() {
                                *debug = default();
                            }
                            ui.checkbox(&mut debug.wireframe, "Wireframe     W");
                            ui.checkbox(&mut debug.topology, "Surface debug     B");
                            let mut ao = !debug.no_ao;
                            if ui.checkbox(&mut ao, "Ambient occlusion").changed() {
                                debug.no_ao = !ao;
                            }
                            ui.separator();
                            label(ui, "SHIP MATERIALS");
                            ui.checkbox(&mut debug.uv_view, "UV atlas");
                            if ui
                                .button(format!("Map   {}  ›", debug.tech_map.label()))
                                .clicked()
                            {
                                debug.tech_map = debug.tech_map.next();
                            }
                        });
                        ui.separator();
                        ui.colored_label(
                            ACCENT,
                            if s.placing.is_some() {
                                if s.rebind.is_some() {
                                    "Pick a voxel face".into()
                                } else if s.pin.is_none() {
                                    "Click first pin".into()
                                } else {
                                    "Click second pin".into()
                                }
                            } else if let Some(i) = s.armed {
                                format!("Place {}", s.assets[i].name)
                            } else if !sel.editing {
                                "Click an object".into()
                            } else if s.select {
                                "Shift box  •  Ctrl Shift add".into()
                            } else {
                                bodies
                                    .get(sel.active)
                                    .unwrap()
                                    .0
                                    .editor
                                    .material
                                    .name()
                                    .into()
                            },
                        );
                    });
                });
            });
    }
    let r = ctx.available_rect();
    s.rect = r;
    immersion.paint(ctx, r);

    s.blocked = egui::Popup::is_any_open(ctx) || ctx.is_using_pointer();
    let scale = window.scale_factor();
    let min = Vec2::new(r.left(), r.top()).max(Vec2::ZERO);
    let origin = (min * scale)
        .round()
        .as_uvec2()
        .min(window.physical_size().saturating_sub(UVec2::ONE));
    let size = (Vec2::new(r.width(), r.height()) * scale)
        .round()
        .as_uvec2()
        .max(UVec2::ONE)
        .min(window.physical_size() - origin);
    if size.min_element() > 0
        && camera
            .0
            .viewport
            .as_ref()
            .is_none_or(|v| v.physical_position != origin || v.physical_size != size)
    {
        camera.0.viewport = Some(bevy::camera::Viewport {
            physical_position: origin,
            physical_size: size,
            ..default()
        });
    }
    let world_pin = |pin: rig::Pin| {
        let (body, pose) = bodies.get(pin.body).ok()?;
        Some(pose.transform_point(body.editor.tree.pin_position(pin)?))
    };
    let first = s.pin.and_then(world_pin);
    let hover = s.hover_pin.and_then(world_pin);
    if history.visible && scenes.island {
        let (body, pose) = bodies.get(sel.island)?;
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(r);
        for (&p, &v) in &water.currents {
            if p.x % 4 != 0 || p.z % 4 != 0 || water.current(p, time.elapsed_secs()) == Vec3::ZERO {
                continue;
            }
            let above = p + IVec3::Y;
            if v.y < 0. {
                if p.y % 4 != 0 {
                    continue;
                }
            } else if water.flows.contains_key(&above)
                || body.world.blocks.get(&above).is_some_and(water::liquid)
            {
                continue;
            }
            let project = |q| {
                camera
                    .0
                    .world_to_viewport(camera.1, pose.transform_point(q))
            };
            let start = p.as_vec3() + Vec3::Y * 0.65;
            if let (Ok(a), Ok(b)) = (project(start), project(start + v.normalize() * 2.5)) {
                let origin = pos2(a.x, a.y);
                if r.contains(origin) {
                    painter.arrow(
                        origin,
                        vec2(b.x - a.x, b.y - a.y),
                        egui::Stroke::new(1.5_f32, GOLD),
                    );
                }
            }
        }
    }
    let (mut body, mut pose) = bodies.get_mut(sel.active)?;
    if let Some(g) = &mut s.gizmo {
        if gizmo::show(g, ctx, r, &camera.0, camera.1, &mut body, &mut pose) == Some(false) {
            status.0 = "Move blocked by occupied cells or grid boundary".into();
        }
    } else if let Some(pin) = first
        && let Ok(p) = camera.0.world_to_viewport(camera.1, pin)
    {
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(r);
        let pt = pos2(p.x, p.y);
        painter.circle_filled(pt, 6., GOLD);
        if let Some(q) = ctx.pointer_hover_pos() {
            painter.line_segment([pt, q], egui::Stroke::new(2_f32, ACCENT));
        }
    }
    if let Some(pin) = hover
        && let Ok(p) = camera.0.world_to_viewport(camera.1, pin)
    {
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(r);
        let pt = pos2(p.x, p.y);
        painter.circle_filled(pt, 5., ACCENT);
        painter.circle_stroke(pt, 6., egui::Stroke::new(1.5_f32, BG));
    }
    if !debug.samples {
        overlay(ctx, s, &camera.0, camera.1, &body, &pose);
    }
    Ok(())
}
fn overlay(
    ctx: &egui::Context,
    s: &Studio,
    camera: &Camera,
    cam: &GlobalTransform,
    body: &Body,
    pose: &Transform,
) {
    let paint = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(s.rect);
    let project = |v: Vec3| {
        camera
            .world_to_viewport(cam, pose.transform_point(v))
            .ok()
            .map(|p| pos2(p.x, p.y))
    };
    if let Some((_, secs)) = s.held
        && let Some(q) = ctx.pointer_hover_pos()
    {
        let r = egui::Rect::from_min_size(q + vec2(-36., 22.), vec2(72., 5.));
        paint.rect_filled(r, 2., BG);
        paint.rect_filled(
            egui::Rect::from_min_size(r.min, vec2(72. * secs, 5.)),
            2.,
            GOLD,
        );
    }
    let tree = &body.editor.tree;
    if let Some(kind) = s.machine
        && let Some(h) = body.editor.hover
    {
        let Some(face) = kind.mount(h.normal, aether_sandbox::machines::FACES[s.facing]) else {
            return;
        };
        let base = h.cell + h.normal;
        let local = tree.free_grid();
        let grid = local.as_ref().unwrap_or(&body.world);
        let frame = tree.local_pose(tree.focus);
        let cells = kind.footprint(base, face);
        let valid = cells.iter().all(|(p, _)| !grid.blocks.contains_key(p));
        let color = if valid {
            ACCENT
        } else {
            egui::Color32::LIGHT_RED
        };
        for (p, _) in cells {
            if let Some(pixel) = project(frame.transform_point(p.as_vec3())) {
                paint.circle_filled(pixel, 4., color);
            }
        }
        let dir = if kind == aether_sandbox::machines::Kind::Gravity {
            IVec3::Y
        } else {
            face
        };
        if let (Some(a), Some(b)) = (
            project(frame.transform_point(base.as_vec3())),
            project(frame.transform_point((base + dir * 6).as_vec3())),
        ) {
            paint.arrow(a, b - a, egui::Stroke::new(3_f32, color));
        }
        return;
    }
    let mut bounds = tree.bounds();
    if let Some(i) = s.armed
        && let Some(h) = body.editor.hover
    {
        bounds = Bounds::default();
        for &(p, _) in &s.assets[i].cells {
            bounds.add(h.cell + h.normal + p);
        }
    } else if tree.focus == 0 && tree.picked.is_empty() {
        return;
    }
    if bounds.count == 0 {
        return;
    }
    let min = bounds.min.as_vec3() - Vec3::splat(0.52);
    let max = bounds.max.as_vec3() + Vec3::splat(0.52);
    let point = |i: i32| {
        project(Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        ))
    };
    for i in 0..8 {
        for d in [1, 2, 4] {
            if i & d == 0
                && let (Some(a), Some(b)) = (point(i), point(i | d))
            {
                paint.line_segment([a, b], egui::Stroke::new(1.5_f32, GOLD));
            }
        }
    }
    for &p in tree.picked.iter().take(5000) {
        if let Some(q) = project(tree.local_pose(tree.focus).transform_point(p.as_vec3())) {
            paint.circle_filled(q, 3., ACCENT);
        }
    }
}
fn paint(ui: &mut Ui, s: &mut Studio, body: &mut Body) {
    let t = &mut body.editor.tree;
    let Some(sheet) = t.nodes[t.focus]
        .part
        .as_mut()
        .and_then(|p| p.sheet.as_mut())
        .filter(|p| p.height > 1)
    else {
        ui.label("Select a fabric or choose Fabric from + Add and click two anchor points.");
        return;
    };
    let side = (ui.available_height() / sheet.height as f32)
        .min(ui.available_width() / sheet.width as f32)
        .max(3.);
    egui::ScrollArea::both().show(ui, |ui| {
        let (r, response) = ui.allocate_exact_size(
            vec2(side * sheet.width as f32, side * sheet.height as f32),
            egui::Sense::click_and_drag(),
        );
        let cursor = response
            .interact_pointer_pos()
            .filter(|_| response.is_pointer_button_down_on() || response.clicked());
        let last = response.id.with("previous brush position");
        let from = ui.data_mut(|d| {
            let old = d.remove_temp::<egui::Pos2>(last);
            if let Some(p) = cursor {
                d.insert_temp(last, p);
            }
            old
        });
        if let Some(p) = cursor {
            let start = if response.dragged() {
                from.unwrap_or(p)
            } else {
                p
            };
            let steps = (start.distance(p) * 2. / side).ceil().clamp(1., 4096.) as usize;
            for i in 0..=steps {
                let pt = start.lerp(p, i as f32 / steps as f32);
                if r.contains(pt) {
                    let x = (((pt.x - r.left()) / side) as usize).min(sheet.width - 1);
                    let y = (((pt.y - r.top()) / side) as usize).min(sheet.height - 1);
                    sheet.tiles[(sheet.height - 1 - y) * sheet.width + x].color = s.brush;
                }
            }
        }
        for (i, tile) in sheet.tiles.iter().enumerate() {
            let rect = egui::Rect::from_min_size(
                r.min
                    + vec2(
                        (i % sheet.width) as f32,
                        (sheet.height - 1 - i / sheet.width) as f32,
                    ) * side,
                vec2(side, side),
            );

            let [r, g, b] = tile.color;
            ui.painter()
                .rect_filled(rect.shrink(0.35), 0., C::from_rgb(r, g, b));
        }
    });
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    fn scene() -> (App, Entity) {
        let mut app = App::new();
        let mut tree = Tree::new("Ship", "Deck");
        tree.attach(
            "Weight",
            rig::Part {
                voxels: vec![(IVec3::ZERO, BlockKind::Iron.into())],
                ..default()
            },
            false,
        );
        let ship = app
            .world_mut()
            .spawn((
                Body {
                    world: VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into()),
                    editor: EditorState { tree, ..default() },
                    palette: &BlockKind::ALL,
                },
                Transform::default(),
            ))
            .id();
        app.init_resource::<Studio>()
            .init_resource::<DebugState>()
            .init_resource::<BlueprintStatus>()
            .init_resource::<harbor::Scenes>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Selection {
                active: ship,
                ship,
                island: Entity::PLACEHOLDER,
                hovered: None,
                editing: false,
            });
        (app, ship)
    }
    #[test]
    fn transforms_only_activate_in_object_mode() {
        let (mut app, _) = scene();
        app.add_systems(Update, keys);
        for editing in [true, false] {
            app.world_mut().resource_mut::<Selection>().editing = editing;
            for key in [KeyCode::KeyG, KeyCode::KeyR] {
                let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                input.reset_all();
                input.press(key);
                app.update();
                assert_eq!(
                    app.world_mut()
                        .resource_mut::<Studio>()
                        .gizmo
                        .take()
                        .map(|g| g.rotate),
                    (!editing).then_some(key == KeyCode::KeyR)
                );
            }
        }
    }
    #[test]
    fn delete_free_entity_and_undo_preserve_grid() {
        let (mut app, ship) = scene();
        let mut tree = Tree::new("Island", "Ground");
        tree.attach(
            "Line",
            rig::Part::span(Vec3::Y * 3., Vec3::ZERO, rig::Pattern::new(4, 1)),
            false,
        );
        let line = tree.focus;
        tree.bind(
            line,
            1,
            Some(rig::Pin {
                body: ship,
                target: Some(2),
                point: Vec3::Y * 0.5,
            }),
        );
        let island = app
            .world_mut()
            .spawn((
                Body {
                    world: VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into()),
                    editor: EditorState { tree, ..default() },
                    palette: &BlockKind::ALL,
                },
                Transform::default(),
            ))
            .id();
        app.world_mut().resource_mut::<Selection>().island = island;
        app.add_systems(Update, actions);
        for (action, exists) in [
            (Action::Delete, false),
            (Action::Undo, true),
            (Action::Redo, false),
        ] {
            app.world_mut().resource_mut::<Studio>().action = action;
            app.update();
            let body = app.world().get::<Body>(ship).unwrap();
            assert_eq!(body.world.blocks.len(), 1);
            assert_eq!(body.editor.tree.nodes[2].part.is_some(), exists);
            assert_eq!(body.editor.tree.deselected, !exists);
            let line = app.world().get::<Body>(island).unwrap().editor.tree.nodes[line]
                .part
                .as_ref()
                .unwrap();
            assert_eq!(line.pins[1].is_some(), exists);
        }
    }
    #[test]
    fn sky_click_clears_selection_but_camera_drag_does_not() {
        let (mut app, ship) = scene();
        app.init_resource::<Time<Real>>()
            .init_resource::<water::Water>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, edit_voxels);
        let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        input.press(MouseButton::Left);
        input.release(MouseButton::Left);
        app.world_mut().resource_mut::<Studio>().can_deselect = true;
        for distance in [18., 0.] {
            app.world_mut()
                .get_mut::<Body>(ship)
                .unwrap()
                .editor
                .drag_distance = distance;
            app.update();
            let t = &app.world().get::<Body>(ship).unwrap().editor.tree;
            assert_eq!(t.deselected, distance == 0.);
            if t.deselected {
                assert_eq!(t.bounds().count, 0);
            }
        }
    }
}
