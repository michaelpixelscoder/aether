use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

const FULL: u8 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Flow {
    pub level: u8,
    pub falling: bool,
    pub(super) owner: usize,
}

impl Flow {
    fn block(self) -> Block {
        if self.falling {
            BlockKind::Foam.into()
        } else {
            BlockKind::Water.into()
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct Water {
    pub flows: HashMap<IVec3, Flow>,
    revision: Option<u64>,
}

impl Water {
    pub(super) fn refresh(&mut self, world: &mut VoxelWorld, tree: &mut hierarchy::Tree) {
        for (p, flow) in self.flows.drain() {
            if world.blocks.get(&p) == Some(&flow.block()) {
                world.blocks.remove(&p);
                tree.owners.remove(&p);
            } else if !world.blocks.contains_key(&p) {
                tree.owners.remove(&p);
            }
        }

        let mut sources: Vec<_> = world
            .blocks
            .iter()
            .filter_map(|(&p, b)| matches!(b.kind, BlockKind::Water | BlockKind::Foam).then_some(p))
            .collect();
        sources.sort_by_key(|p| (p.x, p.y, p.z));
        let source_set: HashSet<_> = sources.iter().copied().collect();
        let mut queue: VecDeque<_> = sources
            .into_iter()
            .map(|p| {
                (
                    p,
                    Flow {
                        level: FULL,
                        falling: false,
                        owner: tree.owner(p),
                    },
                )
            })
            .collect();

        while let Some((p, flow)) = queue.pop_front() {
            if !source_set.contains(&p) && self.flows.get(&p) != Some(&flow) {
                continue;
            }
            if flow.level <= 1 {
                continue;
            }
            let below = p + IVec3::NEG_Y;
            if !harbor::inside(below) {
                continue;
            }
            let can_fall = !source_set.contains(&below)
                && (!world.blocks.contains_key(&below) || self.flows.contains_key(&below));
            let directions: &[IVec3] = if can_fall {
                &[IVec3::NEG_Y]
            } else {
                &[IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
            };
            for &direction in directions {
                let next = p + direction;
                if !harbor::inside(next) || world.blocks.contains_key(&next) {
                    continue;
                }
                let next_flow = Flow {
                    level: flow.level - 1,
                    falling: direction == IVec3::NEG_Y,
                    owner: flow.owner,
                };
                if self.flows.get(&next).is_some_and(|old| {
                    old.level > next_flow.level
                        || old.level == next_flow.level && (old.falling || !next_flow.falling)
                }) {
                    continue;
                }
                self.flows.insert(next, next_flow);
                queue.push_back((next, next_flow));
            }
        }
        for (&p, &flow) in &self.flows {
            world.blocks.insert(p, flow.block());
            tree.owners.insert(p, flow.owner);
        }
        self.revision = Some(world.revision);
    }
}

pub(super) fn update(
    scenes: Res<harbor::Scenes>,
    selection: Res<Selection>,
    mut bodies: Query<&mut Body>,
    mut water: ResMut<Water>,
) {
    if !scenes.island {
        return;
    }
    let Ok(body) = bodies.get(selection.island) else {
        return;
    };
    if water.revision == Some(body.world.revision) {
        return;
    }
    let mut body = bodies.get_mut(selection.island).unwrap();
    let Body { world, editor, .. } = &mut *body;
    water.refresh(world, &mut editor.tree);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (VoxelWorld, hierarchy::Tree, Water) {
        (
            VoxelWorld::single(IVec3::ZERO, BlockKind::Water.into()),
            hierarchy::Tree::new("Island", "Ground"),
            Water::default(),
        )
    }

    #[test]
    fn falling_water_loses_a_tenth_per_block_and_stops() {
        let (mut world, mut tree, mut water) = setup();
        water.refresh(&mut world, &mut tree);
        for depth in 1..10 {
            let p = IVec3::NEG_Y * depth;
            assert_eq!(water.flows[&p].level, 10 - depth as u8);
            assert!(water.flows[&p].falling);
            assert_eq!(world.blocks[&p].kind, BlockKind::Foam);
        }
        assert!(!world.blocks.contains_key(&(IVec3::NEG_Y * 10)));
        assert_eq!(water.flows.len(), 9);
    }

    #[test]
    fn water_spreads_on_support_and_reacts_to_edits() {
        let (mut world, mut tree, mut water) = setup();
        for x in -12..=12 {
            for z in -12..=12 {
                world
                    .blocks
                    .insert(IVec3::new(x, -3, z), BlockKind::Stone.into());
            }
        }
        water.refresh(&mut world, &mut tree);
        assert_eq!(water.flows[&(IVec3::NEG_Y * 2)].level, 8);
        let side = IVec3::NEG_Y * 2 + IVec3::X;
        assert_eq!(water.flows[&side].level, 7);
        assert!(!water.flows[&side].falling);
        assert_eq!(world.blocks[&side].kind, BlockKind::Water);
        assert!(!water.flows.contains_key(&(IVec3::NEG_Y * 2 + IVec3::X * 8)));

        world.blocks.insert(IVec3::NEG_Y, BlockKind::Stone.into());
        world.revision += 1;
        water.refresh(&mut world, &mut tree);
        assert_eq!(world.blocks[&IVec3::NEG_Y].kind, BlockKind::Stone);
        assert!(
            water
                .flows
                .get(&(IVec3::NEG_Y * 2))
                .is_none_or(|f| f.level < 8)
        );
        world.blocks.remove(&IVec3::ZERO);
        world.revision += 1;
        water.refresh(&mut world, &mut tree);
        assert!(water.flows.is_empty());
        assert!(
            !world
                .blocks
                .values()
                .any(|b| matches!(b.kind, BlockKind::Water | BlockKind::Foam))
        );
    }

    #[test]
    fn flow_respects_sources_boundaries_and_obstacles() {
        let (mut world, mut tree, mut water) = setup();
        world.blocks.insert(IVec3::NEG_Y, BlockKind::Water.into());
        world.blocks.insert(IVec3::X, BlockKind::Stone.into());
        water.refresh(&mut world, &mut tree);
        assert_eq!(world.blocks[&IVec3::NEG_Y].kind, BlockKind::Water);
        assert_eq!(world.blocks[&IVec3::X].kind, BlockKind::Stone);
        assert_eq!(water.flows[&(IVec3::NEG_Y * 2)].level, 9);
        assert!(!water.flows.contains_key(&IVec3::X));

        let bottom = IVec3::new(0, -62, 0);
        let mut world = VoxelWorld::single(bottom, BlockKind::Water.into());
        let mut water = Water::default();
        water.refresh(&mut world, &mut tree);
        assert!(water.flows.is_empty());
    }
}
