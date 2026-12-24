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
    ring: Option<Ring>,
    angle: f32,
    previous_angle: f32,
}
// Project a unit circle in each axis plane into the viewport. Keep the
// original basis throughout a drag, even when the selected root rotates.
#[derive(Clone, Copy)]
struct Ring {
    center: egui::Pos2,
    u: egui::Vec2,
    v: egui::Vec2,
}
const RADIUS: f32 = 78.;
impl Ring {
    fn point(self, a: f32) -> egui::Pos2 {
        self.center + self.u * a.cos() + self.v * a.sin()
    }
    fn angle(self, p: egui::Pos2) -> Option<f32> {
        let d = p - self.center;
        let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
        let det = cross(self.u, self.v);
        if det.abs() < RADIUS * RADIUS * 0.12 {
            return None;
        }
        Some((cross(self.u, d) / det).atan2(cross(d, self.v) / det))
    }
    fn nearest(self, p: egui::Pos2) -> (f32, f32) {
        (0..128)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 128.;
                (p.distance(self.point(a)), a)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
    }
}
impl Drag {
    fn degrees(&mut self, p: egui::Pos2) -> f32 {
        let ring = self.ring.unwrap();
        if let Some(angle) = ring.angle(p) {
            if p.distance(ring.center) > 5. {
                let delta = angle - self.previous_angle;
                self.angle += delta.sin().atan2(delta.cos()).to_degrees();
                self.previous_angle = angle;
            }
            self.angle
        } else {
            ((p - self.start).dot(self.dir) / RADIUS).to_degrees()
        }
    }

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
                released: vec![],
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
    let free = t.nodes[t.focus].part.is_some() || t.focus == 0 && t.picked.is_empty();
    let center = if free {
        t.local_pose(t.focus).transform_point(t.pivot())
    } else {
        t.bounds().center()
    };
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
    let mut result = None;
    let basis = Vec3::AXES.map(|axis| {
        let v = cam.rotation().inverse() * (frame.rotation * axis);
        egui::vec2(v.x, -v.y) * RADIUS
    });
    let rings: [Ring; 3] = std::array::from_fn(|i| Ring {
        center: c,
        u: basis[(i + 1) % 3],
        v: basis[(i + 2) % 3],
    });
    let hot = if g.rotate {
        painter.circle_stroke(
            c,
            RADIUS + 7.,
            egui::Stroke::new(1.2_f32, egui::Color32::from_white_alpha(150)),
        );
        origin.or(cursor).and_then(|p| {
            rings
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let (dist, a) = r.nearest(p);
                    (i, dist, a)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|h| h.1 < 9.)
        })
    } else {
        None
    };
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
        if g.rotate {
            let active = g.drag.as_ref().map(|d| d.axis).or(hot.map(|h| h.0)) == Some(i);
            let ring = rings[i];
            let points: Vec<_> = (0..=96)
                .map(|j| ring.point(j as f32 * std::f32::consts::TAU / 96.))
                .collect();
            painter.add(egui::Shape::line(
                points.clone(),
                egui::Stroke::new(5_f32, egui::Color32::from_black_alpha(130)),
            ));
            painter.add(egui::Shape::line(
                points,
                egui::Stroke::new(
                    if active { 3.5_f32 } else { 2.3_f32 },
                    if active { egui::Color32::GOLD } else { col },
                ),
            ));
        } else {
            painter.line_segment([c, tip], egui::Stroke::new(3_f32, col));
            painter.circle_filled(tip, 11., col);
            painter.text(
                tip,
                egui::Align2::CENTER_CENTER,
                ["X", "Y", "Z"][i],
                egui::FontId::proportional(14.),
                egui::Color32::BLACK,
            );
        }
        if let Some(p) = cursor {
            if let Some(p) = origin
                && (if g.rotate {
                    hot.is_some_and(|h| h.0 == i)
                } else {
                    p.distance(tip) < 17.
                })
                && rect.contains(p)
            {
                let ring = rings[i];
                let dir = if let Some((_, _, a)) = hot {
                    if ring.angle(p).is_some() {
                        dir
                    } else {
                        (ring.v * a.cos() - ring.u * a.sin()).normalized()
                    }
                } else {
                    dir
                };
                g.drag = Some(Drag {
                    angle: 0.,
                    previous_angle: ring.angle(p).unwrap_or_default(),
                    ring: g.rotate.then_some(ring),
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
                let raw = if g.rotate {
                    painter.line_segment([c, p], egui::Stroke::new(1.5_f32, egui::Color32::GOLD));
                    drag.degrees(p)
                } else {
                    (p - drag.start).dot(drag.dir) / drag.pixels_per_unit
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
                    if g.rotate {
                        format!("{value:.1}°")
                    } else {
                        format!("{value:.2}")
                    },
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
                            part.freeze();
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
            "Rotate · drag an axis ring · Esc to exit"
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
    fn projected_rings_resolve_both_directions_and_edge_on_views() {
        let mut r = Ring {
            center: egui::pos2(200., 120.),
            u: egui::vec2(55., 30.),
            v: egui::vec2(20., -40.),
        };
        for a in [-3., -1., 0., 1.4, 3.] {
            assert!((r.angle(r.point(a)).unwrap() - a).abs() < 1e-5);
            assert!(r.nearest(r.point(a)).0 < 2.);
        }
        r.v = r.u * 0.1;
        assert!(r.angle(r.point(0.)).is_none());
    }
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
