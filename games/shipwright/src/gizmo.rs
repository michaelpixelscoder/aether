use super::*;
use bevy_egui::egui;
use hierarchy::Change;
#[derive(Default)]
pub struct Gizmo {
    pub rotate: bool,
    pub drag: Option<Drag>,
}
pub struct Drag {
    axis: usize,
    start: egui::Pos2,
    dir: egui::Vec2,
    pixels_per_unit: f32,
    applied: f32,
    history: usize,
    pivot: Vec3,
}
impl Drag {
    fn apply_grid(&mut self, body: &mut Body, steps: i32, rotate: bool) -> bool {
        if !move_voxels(body, self.axis, steps, rotate) {
            return false;
        }
        // Keep the original cells and the latest preview, dropping intermediate positions.
        let undo = &mut body.editor.undo;
        if undo.len() == self.history + 2 {
            let mut merged = HashMap::new();
            for change in undo.drain(self.history..).flat_map(|edit| edit.changes) {
                merged
                    .entry(change.pos)
                    .and_modify(|c: &mut Change| c.after = change.after)
                    .or_insert(change);
            }
            undo.push(Edit {
                local: None,
                detached: None,
                changes: merged
                    .into_values()
                    .filter(|c| c.before != c.after)
                    .collect(),
            });
        }
        true
    }
}
fn move_voxels(body: &mut Body, axis: usize, steps: i32, rotate: bool) -> bool {
    let Body {
        world: w,
        editor: e,
        ..
    } = body;
    let t = &e.tree;
    let center = t.bounds().center();
    let turn = Quat::from_axis_angle(Vec3::AXES[axis], steps as f32 * std::f32::consts::FRAC_PI_2);
    let map = |v: Vec3| {
        if rotate {
            turn * (v - center) + center
        } else {
            v + Vec3::AXES[axis] * steps as f32
        }
    };
    // One common offset preserves spacing when the pivot falls between grid points.
    let origin = map(Vec3::ZERO).round().as_ivec3();
    let mut changes = HashMap::new();
    for (&pos, &b) in &w.blocks {
        let selected = if t.picked.is_empty() {
            t.contains(pos)
        } else {
            t.picked.contains(&pos)
        };
        if selected {
            changes.insert(
                pos,
                Change {
                    pos,
                    before: Some((b, t.owner(pos))),
                    after: None,
                },
            );
        }
    }
    let mut dst = Vec::new();
    for (&p, c) in &changes {
        let q = origin
            + if rotate {
                (turn * p.as_vec3()).round().as_ivec3()
            } else {
                p
            };
        if (body.palette == harbor::PALETTE && !harbor::inside(q))
            || (w.blocks.contains_key(&q) && !changes.contains_key(&q))
        {
            return false;
        }
        let (mut b, id) = c.before.unwrap();
        if rotate {
            let v = (turn * b.axis.unit().as_vec3()).abs();
            b.axis = [GrainAxis::X, GrainAxis::Y, GrainAxis::Z][v.max_position()];
        }
        dst.push((q, b, id));
    }
    let picked = !t.picked.is_empty();
    e.tree.clear();
    for (pos, b, id) in dst {
        changes
            .entry(pos)
            .or_insert(Change {
                pos,
                before: None,
                after: None,
            })
            .after = Some((b, id));
        if picked {
            e.tree.picked.insert(pos);
        }
    }
    hierarchy::commit(w, e, changes.into_values().collect());
    true
}
pub fn show(
    g: &mut Gizmo,
    ctx: &egui::Context,
    rect: egui::Rect,
    camera: &Camera,
    cam: &GlobalTransform,
    body: &mut Body,
    pose: &mut Transform,
) -> Option<bool> {
    let t = &body.editor.tree;
    let center = t.bounds().center();
    let frame = *pose;
    let project = |v| {
        camera
            .world_to_viewport(cam, frame.transform_point(v))
            .ok()
            .map(|p| egui::pos2(p.x, p.y))
    };
    if !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
        g.drag = None;
    }
    let c = project(center).or_else(|| g.drag.as_ref().map(|d| d.start))?;
    let painter = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(rect);
    let (cursor, origin, release) = ctx.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.press_origin())
                .flatten(),
            i.pointer.primary_released(),
        )
    });
    let free = t.nodes[t.focus].part.is_some() || t.focus == 0 && t.picked.is_empty();
    let mut result = None;
    for (i, col) in [
        egui::Color32::LIGHT_RED,
        egui::Color32::LIGHT_GREEN,
        egui::Color32::LIGHT_BLUE,
    ]
    .into_iter()
    .enumerate()
    {
        let Some(end) = project(center + Vec3::AXES[i] * 0.1) else {
            continue;
        };
        let dir = if c.distance(end) < 0.05 {
            egui::vec2(-0.7, 0.7)
        } else {
            (end - c).normalized()
        };
        let tip = c + dir * (75. + i as f32 * 9.);
        painter.line_segment([c, tip], egui::Stroke::new(3_f32, col));
        painter.circle_filled(tip, 11., col);
        painter.text(
            tip,
            egui::Align2::CENTER_CENTER,
            ["X", "Y", "Z"][i],
            egui::FontId::proportional(14.),
            egui::Color32::BLACK,
        );
        if let Some(p) = cursor {
            if let Some(p) = origin
                && p.distance(tip) < 17.
                && rect.contains(p)
            {
                g.drag = Some(Drag {
                    axis: i,
                    start: p,
                    dir,
                    pixels_per_unit: (10. * c.distance(end)).max(1.),
                    applied: 0.,
                    history: body.editor.undo.len(),
                    pivot: center,
                });
            }
            if let Some(drag) = &mut g.drag
                && drag.axis == i
            {
                let delta = p - drag.start;
                let pixels = if g.rotate {
                    delta.x - delta.y
                } else {
                    delta.dot(drag.dir)
                };
                let raw = if g.rotate {
                    pixels * 1.25
                } else {
                    pixels / drag.pixels_per_unit
                };
                let scale = if g.rotate { 90. } else { 1. };
                let value = if free {
                    raw
                } else {
                    (raw / scale).round() * scale
                };
                painter.text(
                    p + egui::vec2(12., -18.),
                    egui::Align2::LEFT_CENTER,
                    format!("{value:.2}"),
                    egui::FontId::monospace(15.),
                    col,
                );
                let desired = value;
                let value = desired - drag.applied;
                if value.abs() > 0.00001 {
                    let center = drag.pivot;
                    if free {
                        let t = &mut body.editor.tree;
                        let parent = t.nodes[t.focus]
                            .parent
                            .map(|i| t.local_pose(i))
                            .unwrap_or_default();
                        let target = if let Some(part) = t.nodes[t.focus].part.as_mut() {
                            &mut part.pose
                        } else {
                            &mut *pose
                        };
                        let (axis, pivot) = if t.focus == 0 {
                            (
                                target.rotation * Vec3::AXES[i],
                                target.transform_point(center),
                            )
                        } else {
                            (
                                parent.rotation.inverse() * Vec3::AXES[i],
                                parent.rotation.inverse() * (center - parent.translation),
                            )
                        };
                        if g.rotate {
                            target.rotate_around(
                                pivot,
                                Quat::from_axis_angle(axis, value.to_radians()),
                            );
                        } else {
                            target.translation += axis * value;
                        }
                        result = Some(true);
                    } else {
                        result = Some(drag.apply_grid(body, (value / scale) as i32, g.rotate));
                    }
                    if result == Some(true) {
                        drag.applied = desired;
                    }
                }
                if release {
                    g.drag = None;
                }
            }
        }
    }
    painter.circle_filled(c, 5., egui::Color32::WHITE);
    painter.text(
        rect.center_top() + egui::vec2(0., 14.),
        egui::Align2::CENTER_TOP,
        if g.rotate {
            "Rotate · drag X / Y / Z · Esc to exit"
        } else {
            "Move · drag X / Y / Z · Esc to exit"
        },
        egui::FontId::proportional(15.),
        egui::Color32::WHITE,
    );
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_gizmo_preserves_axis_owner_and_rejects_collision() {
        let mut body = Body {
            world: VoxelWorld::single(
                IVec3::ZERO,
                Block {
                    kind: BlockKind::WoodenPlank,
                    axis: GrainAxis::X,
                },
            ),
            editor: EditorState {
                tree: hierarchy::Tree::new("Ship", "Deck"),
                ..default()
            },
            palette: &BlockKind::ALL,
        };
        body.world.blocks.insert(IVec3::X, BlockKind::Stone.into());
        let t = &mut body.editor.tree;
        let id = t.add(0, "Beam", false);
        t.owners.insert(IVec3::ZERO, id);
        t.select(id);
        t.refresh(&body.world);
        assert!(!move_voxels(&mut body, 0, 1, false));
        assert!(move_voxels(&mut body, 2, 1, true));
        assert_eq!(body.world.blocks[&IVec3::ZERO].axis, GrainAxis::Y);
        assert!(move_voxels(&mut body, 1, 2, false));
        assert_eq!(body.editor.tree.owner(IVec3::Y * 2), id);
        undo(&mut body.world, &mut body.editor);
        assert_eq!(body.editor.tree.owner(IVec3::ZERO), id);
    }
}
