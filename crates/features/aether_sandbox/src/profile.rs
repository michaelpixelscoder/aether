pub use aether_voxels::timing::*;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use std::collections::{BTreeMap, VecDeque};
#[derive(Resource, Default)]
pub struct History {
    pub visible: bool,
    pub scene: Option<(usize, usize, usize)>,
    frames: VecDeque<(f64, Samples)>,
    pending: Option<(&'static str, Samples)>,
    worst: Option<(f64, &'static str, Samples)>,
}
pub struct Diagnostics;
impl Plugin for Diagnostics {
    fn build(&self, app: &mut App) {
        app.init_resource::<History>()
            .add_systems(PreUpdate, toggle.after(bevy::input::InputSystems))
            .add_systems(Last, collect)
            .add_systems(EguiPrimaryContextPass, draw);
    }
}
fn toggle(keys: Res<ButtonInput<KeyCode>>, mut h: ResMut<History>) {
    if keys.just_pressed(KeyCode::F3) {
        h.toggle();
    }
}
impl History {
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
        self.frames.clear();
        self.pending = None;
        self.worst = None;
        capture(self.visible);
    }
}
fn collect(
    mut h: ResMut<History>,
    time: Res<Time<Real>>,
    build: Res<super::Build>,
    grids: Query<&super::Grid>,
) {
    if !h.visible {
        return;
    }
    if h.frames.len() >= 120 {
        h.frames.pop_front();
    }
    // Real time advances at frame start. Pair the interval with the work
    // performed after the previous sample, including the previous render wait.
    let mode = if build.pilot.station.is_some() {
        "Piloting"
    } else if grids.is_empty() {
        "Editor"
    } else {
        build.mode
    };
    if let Some((previous, samples)) = h.pending.replace((mode, take())) {
        let ms = time.delta_secs_f64() * 1000.;
        if h.worst.as_ref().is_none_or(|(peak, ..)| ms > *peak) {
            h.worst = Some((ms, previous, samples.clone()));
        }
        h.frames.push_back((ms, samples));
    }
}
fn draw(
    mut ctx: EguiContexts,
    h: Res<History>,
    build: Res<super::Build>,
    grids: Query<&super::Grid>,
    vehicles: Query<&super::flight::State>,
    fields: Query<&aether_voxels::water::Field>,
) -> Result {
    if !h.visible || h.frames.is_empty() {
        return Ok(());
    }
    let n = h.frames.len() as f64;
    let mut rows = BTreeMap::new();
    for (dt, samples) in &h.frames {
        for (&key, &ms) in samples
            .iter()
            .chain(std::iter::once((&"frame interval", dt)))
        {
            let row = rows.entry(key).or_insert((0., 0f64, 0usize));
            row.0 += ms;
            row.1 = row.1.max(ms);
            row.2 += 1;
        }
    }
    let mode = if build.pilot.station.is_some() {
        "Piloting"
    } else if grids.is_empty() {
        "Editor"
    } else {
        build.mode
    };
    let (objects, cells, flow) = h.scene.unwrap_or_else(|| {
        (
            grids.iter().count(),
            grids.iter().map(|g| g.cells.len()).sum(),
            fields.iter().map(|w| w.flows.len()).sum(),
        )
    });
    egui::Window::new("F3 · CPU profile")
        .default_width(345.)
        .show(ctx.ctx_mut()?, |ui| {
            let fps = 1000. * n / rows["frame interval"].0.max(0.001);
            ui.label(format!("{fps:.0} FPS · {n} frames · {mode}"));
            ui.label(format!("{objects} grids · {cells} cells · {flow} flow cells"));
            if !vehicles.is_empty() {
                let far = vehicles.iter().filter(|s| s.distant).count();
                let asleep = vehicles.iter().filter(|s| s.sleeping && !s.distant).count();
                let awake = vehicles.iter().count() - far - asleep;
                ui.label(format!("Vehicles · {awake} awake · {asleep} resting · {far} distant"));
            }
            if let Some((ms, mode, samples)) = &h.worst {
                ui.collapsing(format!("Slowest frame · {mode} · {ms:.1} ms"), |ui| {
                    let mut top = samples.iter().collect::<Vec<_>>();
                    top.sort_by(|a, b| b.1.total_cmp(a.1));
                    for (name, value) in top.into_iter().take(5) {
                        ui.monospace(format!("{name:21} {value:7.2} ms"));
                    }
                    ui.small("Largest CPU scopes can overlap. Toggle F3 twice to reset.");
                });
            }
            ui.monospace("CPU ms / frame          mean    peak   runs");
            for (name, (total, peak, count)) in rows {
                ui.monospace(format!(
                    "{name:21} {mean:6.2} {peak:7.2} {count:4}",
                    mean = total / n
                ));
            }
            ui.small("Runs counts frames with work. Frame intervals include waiting. CPU scopes exclude GPU execution.");
        });
    Ok(())
}
