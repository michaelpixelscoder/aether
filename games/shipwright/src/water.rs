pub(super) mod render;
pub(super) mod underwater;
use super::*;

pub(super) use aether_voxels::water::liquid;

#[derive(Resource, Default, Clone)]
pub(super) struct Water {
    state: aether_voxels::water::Water,
    revision: Option<u64>,
    // Absolute arrival times survive unrelated edits. Only arrived cells
    // are inserted into the editable grid and participate in picking.
    pending: Vec<(f32, IVec3)>,
}

impl Water {
    pub(super) fn resume(&mut self, revision: u64, delta: f32) {
        self.revision = Some(revision);
        for (at, _) in &mut self.pending {
            *at += delta;
        }
        for at in self.state.arrival.values_mut() {
            *at += delta;
        }
    }
    #[cfg(test)]
    pub(super) fn refresh(&mut self, world: &mut VoxelWorld, tree: &mut hierarchy::Tree) {
        self.plan(world, tree, 0.);
        self.advance(world, tree, f32::INFINITY);
    }
    fn plan(&mut self, world: &mut VoxelWorld, tree: &mut hierarchy::Tree, now: f32) {
        self.pending.clear();
        for (p, flow) in self.state.flows.drain() {
            if world.blocks.get(&p) == Some(&flow.block()) {
                world.blocks.remove(&p);
                tree.owners.remove(&p);
            } else if !world.blocks.contains_key(&p) {
                tree.owners.remove(&p);
            }
        }

        self.state
            .solve(&world.blocks, |p| tree.owner(p), harbor::inside, now);
        self.pending
            .extend(self.state.arrival.iter().map(|(&p, &at)| (at, p)));
        self.pending.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.revision = Some(world.revision);
    }

    fn advance(&mut self, world: &mut VoxelWorld, tree: &mut hierarchy::Tree, now: f32) {
        while self.pending.last().is_some_and(|(at, _)| *at <= now) {
            let (_, p) = self.pending.pop().unwrap();
            let flow = self.flows[&p];
            world.blocks.insert(p, flow.block());
            tree.owners.insert(p, flow.owner);
            tree.include_flow(p, flow.owner, world.revision);
        }
    }

    // Mesh the complete path once. The leading edge advances in the water
    // vertex buffers, without regenerating the static island every tick.
    pub(super) fn pending_cells(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.pending.iter().map(|&(_, p)| p)
    }
}

impl std::ops::Deref for Water {
    type Target = aether_voxels::water::Water;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}
pub(super) fn update(
    time: Res<Time>,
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
    let changed = water.revision != Some(body.world.revision);
    let now = time.elapsed_secs();
    if !changed && !water.pending.last().is_some_and(|(at, _)| *at <= now) {
        return;
    }
    let mut body = bodies.get_mut(selection.island).unwrap();
    let Body { world, editor, .. } = &mut *body;
    if changed {
        water.plan(world, &mut editor.tree, now);
    }
    water.advance(world, &mut editor.tree, now);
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
    fn falling_front_advances_before_spreading_and_survives_an_edit() {
        let (mut world, mut tree, mut water) = setup();
        world
            .blocks
            .insert(IVec3::NEG_Y * 4, BlockKind::Stone.into());
        water.plan(&mut world, &mut tree, 5.);
        let first = IVec3::NEG_Y;
        let last = first * 3;
        let side = last + IVec3::X;
        water.advance(&mut world, &mut tree, 5.33);
        assert!(world.blocks.contains_key(&first));
        assert!(!world.blocks.contains_key(&last));
        let at = water.arrival[&last];
        world.revision += 1;
        water.plan(&mut world, &mut tree, 5.4);
        assert_eq!(at, water.arrival[&last]);
        water.advance(&mut world, &mut tree, at);
        assert!(world.blocks.contains_key(&last));
        assert!(!world.blocks.contains_key(&side));
        water.advance(&mut world, &mut tree, at + 0.13);
        assert!(world.blocks.contains_key(&side));
        world.blocks.remove(&IVec3::ZERO);
        water.plan(&mut world, &mut tree, 6.);
        water.advance(&mut world, &mut tree, 20.);
        assert!(!world.blocks.values().any(liquid));
    }

    #[test]
    fn waterfall_stops_after_thirty_blocks() {
        let (mut world, mut tree, mut water) = setup();
        water.refresh(&mut world, &mut tree);
        for depth in 1..=30 {
            let p = IVec3::NEG_Y * depth;
            assert_eq!(water.flows[&p].level, 31 - depth as u8);
            assert!(water.flows[&p].falling);
            assert_eq!(world.blocks[&p].kind, BlockKind::Foam);
        }
        assert!(!world.blocks.contains_key(&(IVec3::NEG_Y * 31)));
        assert_eq!(water.flows.len(), 30);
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
        assert_eq!(water.flows[&(IVec3::NEG_Y * 2)].level, 29);
        let side = IVec3::NEG_Y * 2 + IVec3::X;
        assert_eq!(water.flows[&side].level, 9);
        assert!(!water.flows[&side].falling);
        assert_eq!(world.blocks[&side].kind, BlockKind::Water);
        assert!(
            !water
                .flows
                .contains_key(&(IVec3::NEG_Y * 2 + IVec3::X * 10))
        );

        world.blocks.insert(IVec3::NEG_Y, BlockKind::Stone.into());
        world.revision += 1;
        water.refresh(&mut world, &mut tree);
        assert_eq!(world.blocks[&IVec3::NEG_Y].kind, BlockKind::Stone);
        assert!(
            water
                .flows
                .get(&(IVec3::NEG_Y * 2))
                .is_none_or(|f| !f.falling || f.level < 29)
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
        assert_eq!(water.flows[&(IVec3::NEG_Y * 2)].level, 30);
        assert!(!water.flows.contains_key(&IVec3::X));

        let bottom = IVec3::new(0, harbor::MIN.y, 0);
        let mut world = VoxelWorld::single(bottom, BlockKind::Water.into());
        let mut water = Water::default();
        water.refresh(&mut world, &mut tree);
        assert!(water.flows.is_empty());
    }
}
