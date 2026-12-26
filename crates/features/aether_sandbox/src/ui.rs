use super::*;
use bevy_egui::{
    EguiContexts,
    egui::{self, Align2, Color32 as C, FontId, Shape, Stroke, vec2},
};
const GOLD: C = C::from_rgb(255, 204, 107);
const BG: C = C::from_rgb(21, 32, 45);
fn tile(ui: &mut egui::Ui, k: BlockKind, size: f32, selected: bool, label: &str) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        5.,
        if selected {
            GOLD
        } else if response.hovered() {
            C::from_rgb(70, 102, 112)
        } else {
            C::from_rgb(47, 64, 78)
        },
    );
    p.rect_filled(
        r.shrink(2.),
        4.,
        if selected {
            C::from_rgb(84, 69, 55)
        } else {
            BG
        },
    );
    let mid = r.center() + vec2(0., 2.);
    let u = size * 0.27;
    let a = mid + vec2(-u, -u * 0.5);
    let b = mid + vec2(u, -u * 0.5);
    let v = vec2(0., u);
    let [red, green, blue, _] = k.color().to_srgba().to_u8_array();
    let color = C::from_rgb(red, green, blue);
    let side = if k == Grass {
        C::from_rgb(147, 91, 54)
    } else {
        color
    };
    let face = |points: Vec<egui::Pos2>, c| p.add(Shape::convex_polygon(points, c, Stroke::NONE));
    face(vec![a, mid, b, mid - v], color.gamma_multiply(1.38));
    face(vec![a, mid, mid + v, a + v], side);
    face(vec![mid, b, b + v, mid + v], side.gamma_multiply(0.7));
    if k == Grass {
        face(vec![a, mid, mid + v * 0.32, a + v * 0.32], color);
        face(
            vec![mid, b, b + v * 0.32, mid + v * 0.32],
            color.gamma_multiply(0.7),
        );
    }
    p.text(
        r.min + vec2(5., 3.),
        Align2::LEFT_TOP,
        label,
        FontId::monospace(11.),
        if selected { GOLD } else { C::LIGHT_GRAY },
    );
    response.on_hover_text(k.name()).clicked()
}
pub fn draw(
    mut contexts: EguiContexts,
    mut state: ResMut<Build>,
    immersion: Res<aether_voxels::immersion::Immersion>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let b = &mut *state;
    let screen = ctx.content_rect();
    immersion.paint(ctx, screen);
    let panel = egui::Frame::new()
        .fill(BG.gamma_multiply(0.96))
        .corner_radius(9.)
        .inner_margin(9);
    if b.pilot.station.is_some() {
        egui::Area::new("pilot".into())
            .anchor(Align2::LEFT_TOP, vec2(16., 16.))
            .show(ctx, |ui| {
                panel.show(ui, |ui| {
                    ui.colored_label(GOLD, "AETHER   /   FLIGHT");
                    ui.monospace(&b.pilot.telemetry);
                    if b.pilot.airborne_controls {
                        ui.label("W/S thrust   A/D turn   Q/R strafe   Shift boost");
                        ui.label("Space up   C down   X brake   V view   E leave");
                    } else {
                        ui.label("W/S drive   A/D steer   Shift boost");
                        ui.label("X brake   V view   E leave");
                    }
                    if b.embedded {
                        ui.label("Esc to editor");
                    }
                });
            });
        return Ok(());
    }
    if let Some((_, station)) = b.pilot.nearby
        && !b.inventory
    {
        egui::Area::new("board".into())
            .anchor(Align2::CENTER_CENTER, vec2(0., 42.))
            .show(ctx, |ui| {
                panel.show(ui, |ui| {
                    ui.colored_label(GOLD, format!("E   Drive  ·  {}", station.kind.name()));
                });
            });
    }
    let size = ((screen.width() - 62.) / 9.).clamp(23., 57.);
    egui::Area::new("slots".into())
        .anchor(Align2::CENTER_BOTTOM, vec2(0., -15.))
        .show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(4., 6.);
                ui.horizontal(|ui| {
                    ui.colored_label(GOLD, b.slots[b.slot].name());
                    ui.label(if b.touch {
                        format!("   /   {}", b.mode)
                    } else {
                        format!("   /   {}    ·    E   Inventory", b.mode)
                    });
                });
                ui.horizontal(|ui| {
                    for i in 0..9 {
                        if tile(ui, b.slots[i], size, b.slot == i, &(i + 1).to_string()) {
                            b.slot = i;
                        }
                    }
                });
            });
        });
    egui::Area::new("context".into())
        .anchor(Align2::LEFT_TOP, vec2(16., 16.))
        .show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.set_min_width(235.);
                ui.colored_label(
                    GOLD,
                    format!(
                        "SKYFORGE    /    {} {}",
                        b.objects,
                        if b.objects == 1 { "object" } else { "objects" }
                    ),
                );
                if b.embedded {
                    ui.colored_label(GOLD, "PLAY    ·    Esc to editor");
                }
                if let Some((k, p)) = b.focus {
                    ui.monospace(format!(
                        "X {}   Y {}   Z {}  ·  {} cm/block",
                        p.x,
                        p.y,
                        p.z,
                        aether_voxels::BLOCK_CM
                    ));
                    ui.label(format!("{}    ·    {} blocks", k.name(), b.count));
                }
                if !b.active && !b.inventory {
                    ui.label(if b.embedded {
                        "Click to play    ·    Esc to editor"
                    } else {
                        "Click to look around    ·    Esc to release"
                    });
                } else if b.active && b.touch {
                    ui.label("Drag to look   ·   Use buttons to build");
                } else if b.active {
                    ui.label("LMB remove   /   RMB place   /   MMB pick");
                }
            });
        });
    if b.inventory {
        egui::Area::new("inventory".into())
            .anchor(Align2::CENTER_CENTER, vec2(0., -35.))
            .show(ctx, |ui| {
                panel.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Block inventory");
                        ui.colored_label(GOLD, format!("   Slot {}", b.slot + 1));
                        if !b.touch && ui.button("Close  E").clicked() {
                            b.inventory = false;
                        }
                    });
                    ui.label(if b.touch {
                        "Tap a slot, then a block. Use Inventory to close."
                    } else {
                        "Choose a slot with 1–9, then click a block to assign it."
                    });
                    ui.add_space(6.);
                    let columns = ((screen.width() - 32.) / 90.).floor().clamp(3., 7.) as usize;
                    let w = ((screen.width() - 32.) / columns as f32 - 8.).clamp(32., 82.);
                    let available = (screen.height() - 215.).max(100.);
                    let rows = ITEMS.len().div_ceil(columns);
                    let icon = (available / rows as f32 - 24.).clamp(32., 58.).min(w);
                    egui::ScrollArea::vertical()
                        .max_height(available)
                        .show(ui, |ui| {
                            for row in ITEMS.chunks(columns) {
                                ui.horizontal(|ui| {
                                    for &kind in row {
                                        ui.vertical(|ui| {
                                            ui.set_width(w);
                                            if tile(ui, kind, icon, b.slots[b.slot] == kind, "") {
                                                b.slots[b.slot] = kind;
                                            }
                                            ui.small(kind.name());
                                        });
                                    }
                                });
                            }
                        });
                });
            });
    } else {
        let cross = ctx.layer_painter(egui::LayerId::background());
        let c = screen.center();
        for s in [Stroke::new(4_f32, C::BLACK), Stroke::new(2_f32, C::WHITE)] {
            for v in [vec2(7., 0.), vec2(0., 7.)] {
                cross.line_segment([c - v, c + v], s);
            }
        }
    }
    Ok(())
}
