//! Shared camera fog and viewport overlay for all voxel water.
use bevy::prelude::*;
use egui::{Color32 as C, pos2, vec2};
#[derive(Resource, Default)]
pub struct Immersion {
    depth: f32,
}

impl Immersion {
    pub fn update(&mut self, commands: &mut Commands, id: Entity, depth: f32) {
        if depth > 0. && self.depth == 0. {
            commands.entity(id).insert(DistanceFog {
                color: Color::srgb(0.026, 0.28, 0.42),
                falloff: FogFalloff::Exponential { density: 0.21 },
                ..default()
            });
        } else if depth == 0. && self.depth > 0. {
            commands.entity(id).remove::<DistanceFog>();
        }
        self.depth = depth;
    }

    pub fn paint(&self, ctx: &egui::Context, r: egui::Rect) {
        if self.depth <= 0. {
            return;
        }
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(r);
        let fade = (self.depth / 0.17).min(1.);
        let deep = (self.depth / 3.).min(1.);
        let mut mesh = egui::Mesh::default();
        for (y, rgb, a) in [
            (0., [15, 181, 212], 72.),
            (0.46, [3, 88, 149], 107.),
            (1., [0, 26, 71], 168.),
        ] {
            let col =
                C::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], ((a + 47. * deep) * fade) as u8);
            for x in [r.left(), r.right()] {
                mesh.colored_vertex(pos2(x, r.top() + y * r.height()), col);
            }
        }
        mesh.indices.extend([0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
        painter.add(egui::Shape::mesh(mesh));

        // Screen-space motes stay inside the scene viewport, behind editing overlays.
        let t = ctx.input(|i| i.time) as f32;
        for i in 0..44 {
            let seed = i as f32 * 0.618034;
            let size = (seed * 7.31).fract();
            let age = (seed * 2.7 + t * (0.092 + size * 0.1)).fract();
            let radius = 1.1 + size.powi(3) * 5.2;
            let x = seed.fract() * r.width() + 9. * (seed * 15. + age * 13.).sin();
            let p = r.left_bottom() + vec2(x, -age * r.height());
            let alpha = fade * (age * std::f32::consts::PI).sin();
            painter.circle_stroke(
                p,
                radius,
                egui::Stroke::new(
                    0.9_f32,
                    C::from_rgba_unmultiplied(115, 220, 255, (130. * alpha) as u8),
                ),
            );
            painter.circle_filled(
                p - vec2(radius * 0.32, radius * 0.42),
                0.7 + radius * 0.12,
                C::from_white_alpha((193. * alpha) as u8),
            );
        }
    }
}
