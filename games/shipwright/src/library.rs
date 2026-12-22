use super::*;
use bevy_egui::egui;
use hierarchy::{Bounds, Change, Tree};
type Record = (String, Vec<([i32; 3], u8, u8)>, Option<rig::Pattern>);
type Stored = Vec<Record>;
pub struct Asset {
    pub key: String,
    pub pattern: Option<rig::Pattern>,
    pub name: String,
    pub cells: Vec<(IVec3, Block)>,
    pub custom: bool,
    pub preview: Option<egui::TextureHandle>,
}
impl Asset {
    pub fn capture(name: String, world: &VoxelWorld, t: &Tree, id: usize, custom: bool) -> Self {
        let mut bounds = Bounds::default();
        let mut cells = Vec::new();
        for (&p, &b) in &world.blocks {
            let selected = if custom && !t.picked.is_empty() {
                t.picked.contains(&p)
            } else {
                id == 0 || t.path(t.owner(p)).any(|i| i == id)
            };
            if selected {
                bounds.add(p);
                cells.push((p, b));
            }
        }
        let mut origin = bounds.center().round().as_ivec3();
        origin.y = bounds.min.y;
        for (p, _) in &mut cells {
            *p -= origin;
        }
        Self {
            name,
            cells,
            custom,
            key: String::new(),
            pattern: None,
            preview: None,
        }
    }
    pub fn place(&self, w: &mut VoxelWorld, e: &mut EditorState, h: Hit, island: bool) -> String {
        let start = h.cell + h.normal;
        let t = &mut e.tree;
        let mut changes = Vec::new();
        let id = t.nodes.len();
        for &(offset, b) in &self.cells {
            let pos = start + offset;
            if island && !harbor::inside(pos) {
                return "Outside island bounds".into();
            }
            let before = w.blocks.get(&pos).map(|&old| (old, t.owner(pos)));
            changes.push(Change {
                pos,
                before,
                after: Some((b, id)),
            });
        }
        t.add(t.parent(), &self.name, false);
        t.select(id);
        hierarchy::commit(w, e, changes);
        format!("Placed {}", self.name)
    }
    pub fn image(&mut self, ctx: &egui::Context) -> egui::TextureId {
        self.preview
            .get_or_insert_with(|| {
                let mut img = egui::ColorImage::filled([160, 112], egui::Color32::TRANSPARENT);
                if let Some(pattern) = &self.pattern {
                    for y in 0..96 {
                        for x in 0..144 {
                            if pattern.height == 1 && !(44..52).contains(&y) {
                                continue;
                            }
                            let [r, g, b] =
                                pattern.tiles[(pattern.height - 1 - y * pattern.height / 96)
                                    * pattern.width
                                    + x * pattern.width / 144]
                                    .color;
                            img[(x + 8, y + 8)] = egui::Color32::from_rgb(r, g, b);
                        }
                    }
                    return ctx.load_texture(&self.name, img, egui::TextureOptions::NEAREST);
                }
                let mut lo = Vec2::splat(f32::MAX);
                let mut hi = -lo;
                let mut faces = Vec::new();
                for &(p, b) in &self.cells {
                    let v = p.as_vec3();
                    let xy = Vec2::new(v.x - v.z, (v.x + v.z) * 0.46 - v.y * 1.23);
                    lo = lo.min(xy);
                    hi = hi.max(xy);
                    faces.push((p.x + p.y + p.z, xy, b.kind));
                }
                faces.sort_unstable_by_key(|v| v.0);
                let span = hi - lo + Vec2::splat(2.4);
                let scale = (156. / span.x).min(108. / span.y);
                for (_, xy, k) in faces {
                    let c = Vec2::new(80., 56.) + (xy - (lo + hi) * 0.5) * scale;
                    let col = k.color().to_srgba();
                    let r = scale.ceil() as i32 + 1;
                    for y in -r..=r {
                        for x in -r..=r {
                            let dx = x as f32 / scale;
                            let dy = y as f32 / scale;
                            let slope = 0.46 * dx.abs();
                            if dx.abs() > 1.05 || dy.abs() > 1.1 - slope {
                                continue;
                            }
                            let light = if dy < -0.15 - slope {
                                1.45
                            } else if dx < 0. {
                                1.04
                            } else {
                                0.72
                            };
                            let channel = |v: f32| (v * 255. * light + 5.) as u8;
                            let (i, j) = ((c.x as i32 + x) as usize, (c.y as i32 + y) as usize);
                            if i < 160 && j < 112 {
                                img[(i, j)] = egui::Color32::from_rgb(
                                    channel(col.red),
                                    channel(col.green),
                                    channel(col.blue),
                                );
                            }
                        }
                    }
                }
                ctx.load_texture(&self.name, img, egui::TextureOptions::LINEAR)
            })
            .id()
    }
}
type Reply = std::result::Result<Vec<(String, String, Record)>, String>;
#[derive(Default)]
pub struct Cloud {
    pending: std::sync::Arc<std::sync::Mutex<Vec<Reply>>>,
    pub started: bool,
}
impl Cloud {
    pub fn request(&self, path: &str, data: Option<Vec<u8>>) {
        #[cfg(target_arch = "wasm32")]
        let url = format!("/api/library{path}");
        #[cfg(not(target_arch = "wasm32"))]
        let url = format!(
            "{}/api/library{path}",
            std::env::var("AETHER_SERVER").unwrap_or_else(|_| "http://127.0.0.1:8080".into())
        );
        let mut request = if let Some(bytes) = data {
            ehttp::Request::post(url, bytes)
        } else {
            ehttp::Request::get(url)
        };
        request.headers.insert("X-Shipwright", "1");
        let pending = self.pending.clone();
        ehttp::fetch(request, move |result| {
            let reply = result.and_then(|r| {
                if r.ok {
                    serde_json::from_slice(&r.bytes).map_err(|_| "Invalid asset response".into())
                } else {
                    Err(format!("Asset server returned {}", r.status))
                }
            });
            pending.lock().unwrap().push(reply);
        });
    }
    pub fn save(&self, a: Asset) {
        let mut stored = encode(&[a]);
        self.request(
            "/user",
            Some(serde_json::to_vec(&stored.pop().unwrap()).unwrap()),
        );
    }
    pub fn poll(&mut self, assets: &mut Vec<Asset>, status: &mut BlueprintStatus) {
        if !self.started {
            self.started = true;
            self.request("", None);
        }
        for result in self.pending.lock().unwrap().drain(..) {
            match result {
                Err(e) => status.0 = format!("Library unavailable • {e}"),
                Ok(rows) => {
                    status.0 = "Library synced".into();
                    for (folder, key, data) in rows {
                        let user = folder == "user";
                        if assets.iter().any(|a| a.key == key && a.custom == user) {
                            continue;
                        }
                        if let Some(mut a) = decode(vec![data]).pop() {
                            a.custom = user;
                            a.key = key;
                            assets.insert(0, a);
                        }
                    }
                }
            }
        }
    }
}
fn decode(data: Stored) -> Vec<Asset> {
    data.into_iter()
        .filter_map(|(name, stored, pattern)| {
            let cells = stored
                .into_iter()
                .map(|(p, k, a)| {
                    let kind = BlockKind::ALL
                        .into_iter()
                        .chain(harbor::PALETTE)
                        .find(|kind| *kind as u8 == k)?;
                    let axis = *[GrainAxis::X, GrainAxis::Y, GrainAxis::Z].get(a as usize)?;
                    let p = IVec3::from_array(p);
                    if p.min_element() < -100000 || p.max_element() > 100000 {
                        return None;
                    }
                    Some((p, Block { kind, axis }))
                })
                .collect::<Option<Vec<_>>>()?;
            ((!cells.is_empty() && pattern.is_none())
                || (cells.is_empty() && pattern.as_ref().is_some_and(|p| p.valid())))
            .then_some(Asset {
                name,
                cells,
                custom: true,
                key: String::new(),
                pattern,
                preview: None,
            })
        })
        .collect()
}
fn encode(assets: &[Asset]) -> Stored {
    let data: Stored = assets
        .iter()
        .filter(|a| a.custom)
        .map(|a| {
            (
                a.name.clone(),
                a.cells
                    .iter()
                    .map(|(p, b)| {
                        (
                            p.to_array(),
                            b.kind as u8,
                            match b.axis {
                                GrainAxis::X => 0,
                                GrainAxis::Y => 1,
                                GrainAxis::Z => 2,
                            },
                        )
                    })
                    .collect(),
                a.pattern.clone(),
            )
        })
        .collect();
    data
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_roundtrip_preserves_both_palettes_and_local_axes() {
        let cells = BlockKind::ALL
            .into_iter()
            .chain(harbor::PALETTE)
            .enumerate()
            .map(|(i, kind)| {
                (
                    IVec3::new(i as i32 - 15, 0, -1),
                    Block {
                        kind,
                        axis: [GrainAxis::X, GrainAxis::Y, GrainAxis::Z][i % 3],
                    },
                )
            })
            .collect();
        let assets = [Asset {
            name: "Test".into(),
            cells,
            custom: true,
            key: String::new(),
            pattern: None,
            preview: None,
        }];
        let saved = serde_json::to_string(&encode(&assets)).unwrap();
        let loaded = decode(serde_json::from_str(&saved).unwrap());
        assert_eq!(loaded[0].cells, assets[0].cells);
    }
}

#[cfg(test)]
#[test]
#[ignore = "Regenerate checked-in starter library"]
fn export_starters() {
    let mut island = harbor::body();
    island.editor.tree.refresh(&island.world);
    let tree = &island.editor.tree;
    for (prefix, name) in [
        ("Oak ", "Oak tree"),
        ("Fir ", "Silver fir"),
        ("House ", "Cottage"),
        ("Bush ", "Shrub"),
        ("Boulder ", "Boulders"),
        ("Bridge", "Bridge"),
        ("Deck", "Pier"),
    ] {
        let i = tree
            .nodes
            .iter()
            .position(|n| n.name.starts_with(prefix) && n.bounds.count > 0)
            .unwrap();
        let mut asset = Asset::capture(name.into(), &island.world, tree, i, true);
        asset.cells.sort_by_key(|(p, _)| p.to_array());
        let data = encode(&[asset]);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../library/code")
            .join(format!("{}.json", prefix.trim().to_lowercase()));
        fs::write(path, serde_json::to_string(&data[0]).unwrap()).unwrap();
    }
}
