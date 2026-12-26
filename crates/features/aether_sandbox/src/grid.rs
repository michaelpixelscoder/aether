use super::*;
use std::collections::{HashMap, HashSet};
pub type Cells = HashMap<IVec3, Block>;

#[derive(Component)]
#[require(Transform, Visibility)]
pub struct Grid {
    pub cells: Cells,
    pub source: IVec3,
}
impl Grid {
    pub fn remove(&mut self, cell: IVec3) -> Vec<Grid> {
        let removed =
            machines::at(&self.cells, cell).map_or_else(|| vec![cell], |m| m.cells().collect());
        if !self.cells.contains_key(&cell) {
            return vec![];
        }
        for p in &removed {
            self.cells.remove(p);
        }
        if self.cells.is_empty() {
            return vec![];
        }
        // Only components touching the cut can have lost their connection.
        let mut seeds: Vec<_> = removed
            .into_iter()
            .flat_map(|p| IVec3::AXES.into_iter().flat_map(move |d| [p + d, p - d]))
            .filter(|p| self.cells.contains_key(p))
            .collect();
        if !self.cells.contains_key(&self.source) {
            self.source = seeds
                .first()
                .copied()
                .unwrap_or_else(|| *self.cells.keys().next().unwrap());
        }
        if seeds.len() < 2 {
            return vec![];
        }
        // Flood from the source first. A normal surface edit can stop as soon
        // as all the neighbours of the cut are known to still be connected.
        let mut visited = HashSet::new();
        let mut pending = vec![self.source];
        while let Some(p) = pending.pop() {
            if !visited.insert(p) {
                continue;
            }
            seeds.retain(|q| *q != p);
            if seeds.is_empty() {
                return vec![];
            }
            for d in IVec3::AXES {
                for q in [p + d, p - d] {
                    if self.cells.contains_key(&q) && !visited.contains(&q) {
                        pending.push(q);
                    }
                }
            }
        }
        self.extract(seeds)
    }

    /// Editor selections may span several disconnected pieces before the first cut.
    pub fn separate(&mut self) -> Vec<Grid> {
        let mut seeds: Vec<_> = self.cells.keys().copied().collect();
        seeds.sort_unstable_by_key(|p| p.to_array());
        if seeds.is_empty() {
            return vec![];
        }
        let mut parts = self.extract(seeds);
        let keep = parts
            .iter()
            .position(|g| g.cells.contains_key(&self.source))
            .unwrap_or(0);
        *self = parts.swap_remove(keep);
        parts
    }

    fn extract(&mut self, seeds: Vec<IVec3>) -> Vec<Grid> {
        let mut parts = Vec::new();
        for start in seeds {
            if !self.cells.contains_key(&start) {
                continue;
            }
            let mut pending = vec![start];
            let mut cells = Cells::new();
            while let Some(p) = pending.pop() {
                if let Some(b) = self.cells.remove(&p) {
                    cells.insert(p, b);
                    for d in IVec3::AXES {
                        pending.extend([p + d, p - d]);
                    }
                }
            }
            parts.push(Grid {
                cells,
                source: start,
            });
        }
        parts
    }
}
pub const SPAWN: Vec3 = Vec3::new(130., 21.5 + super::movement::STAND, 0.);
#[derive(Component)]
pub struct Cloudrunner;
#[derive(Component)]
pub struct Island;

pub fn harbor(commands: &mut Commands) {
    use aether_voxels::harbor;
    let island = harbor::island().0;
    commands.spawn((
        Grid {
            cells: island.blocks,
            source: IVec3::ZERO,
        },
        Island,
    ));
    commands.spawn((
        Grid {
            cells: machines::skiff(),
            source: IVec3::ZERO,
        },
        Transform::from_translation(machines::BERTH),
    ));
    for (cells, pos) in [
        (machines::rover(), machines::ROAD),
        (machines::launch(), machines::LAKE),
    ] {
        commands.spawn((
            Grid {
                cells,
                source: IVec3::ZERO,
            },
            Transform::from_translation(pos),
        ));
    }
    let ship = harbor::cloudrunner().0;
    let pose = harbor::transform().compute_affine().inverse();
    let pose = Transform::from_matrix(Mat4::from(pose));
    let source = *ship
        .blocks
        .keys()
        .min_by_key(|p| p.length_squared())
        .unwrap();
    commands.spawn((
        Grid {
            cells: ship.blocks,
            source,
        },
        pose,
        Cloudrunner,
    ));
    commands.spawn((
        Grid {
            cells: harbor::anvil().into_iter().collect(),
            source: IVec3::ZERO,
        },
        Transform::from_xyz(163., 22., -7.),
    ));
}
#[cfg(test)]
pub fn meadow() -> Grid {
    let mut cells = Cells::new();
    for x in -27i32..=27 {
        for z in -27i32..=27 {
            let r = x * x + z * z;
            if r > 685 + ((x * 13 + z * 37).rem_euclid(43)) {
                continue;
            }
            let hill = (((x + 11).pow(2) + (z + 9).pow(2)) as f32).sqrt();
            let top = (5. - hill * 0.52).max(0.) as i32;
            let depth = 2 + (690 - r).max(0) / 65;
            for y in -depth..=top {
                let k = if y == top {
                    if (x - 4 - ((z as f32 * 0.25).sin() * 3.) as i32).abs() < 2 {
                        Path
                    } else {
                        Grass
                    }
                } else if y >= top - 2 {
                    Dirt
                } else {
                    Stone
                };
                cells.insert(IVec3::new(x, y, z), k.into());
            }
        }
    }
    for (x, z, h) in [
        (-6, 1, 6),
        (9, -5, 7),
        (14, 6, 5),
        (-12, -10, 5),
        (-8, 14, 7),
        (5, 18, 6),
        (-16, 4, 6),
        (8, -17, 8),
    ] {
        let mut y = 0;
        while cells.contains_key(&IVec3::new(x, y + 1, z)) {
            y += 1;
        }
        for j in 1..=h {
            cells.insert(
                IVec3::new(x, y + j, z),
                Block {
                    kind: Trunk,
                    axis: GrainAxis::Y,
                },
            );
        }
        for dx in -3..=3 {
            for dz in -3..=3 {
                for dy in -2..=2 {
                    if dx * dx + dz * dz + dy * dy * 2 <= 10 {
                        cells
                            .entry(IVec3::new(x + dx, y + h + dy, z + dz))
                            .or_insert(if h % 2 == 0 { Oak } else { Fir }.into());
                    }
                }
            }
        }
    }
    // Ruined gateway and an elevated beam for grappling.
    for x in [-3, 3] {
        for y in 1..=8 {
            cells.insert(
                IVec3::new(x, y, -7),
                if y == 1 || y == 7 {
                    BrickWall
                } else {
                    StoneWall
                }
                .into(),
            );
        }
    }
    for x in -4..=4 {
        cells.insert(IVec3::new(x, 9, -7), WoodenPlank.into());
    }
    for x in -2..=2 {
        for z in -2..=1 {
            cells.insert(IVec3::new(x, 0, z), StoneWall.into());
        }
    }
    for y in 1..=3 {
        cells.insert(
            IVec3::new(0, y, 0),
            if y == 2 { WoodenPlank } else { BrickWall }.into(),
        );
    }
    Grid {
        cells,
        source: IVec3::ZERO,
    }
}
#[test]
fn severing_a_bridge_retains_source_and_detaches_every_branch() {
    let mut g = Grid {
        source: IVec3::NEG_X,
        cells: [IVec3::NEG_X, IVec3::ZERO, IVec3::Y, IVec3::X, IVec3::X * 2]
            .map(|p| (p, Stone.into()))
            .into(),
    };
    let mut parts = g.remove(IVec3::ZERO);
    assert_eq!(parts.len(), 2);
    assert_eq!(g.cells.len(), 1);
    assert!(g.cells.contains_key(&g.source));
    parts.sort_by_key(|p| p.cells.len());
    assert_eq!(parts[1].cells.len(), 2);
    assert!(parts[1].cells.contains_key(&(IVec3::X * 2)));
}
#[test]
fn alternate_path_keeps_piece_attached() {
    let mut g = Grid {
        source: IVec3::X,
        cells: [IVec3::ZERO, IVec3::Y, IVec3::X, IVec3::X + IVec3::Y]
            .map(|p| (p, Stone.into()))
            .into(),
    };
    assert!(g.remove(IVec3::ZERO).is_empty());
    assert_eq!(g.cells.len(), 3);
}
#[test]
fn cutting_starting_pillar_leaves_brick_as_its_own_grid() {
    let mut g = meadow();
    let n = g.cells.len();
    let parts = g.remove(IVec3::Y * 2);
    assert_eq!(parts.len(), 1);
    assert_eq!(g.cells.len(), n - 2);
    assert_eq!(parts[0].cells[&(IVec3::Y * 3)].kind, BrickWall);
    assert!(parts[0].cells.contains_key(&parts[0].source));
}
