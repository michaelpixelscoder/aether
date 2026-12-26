pub(super) mod render;
pub(super) mod underwater;
use super::*;

pub(super) use aether_voxels::water::liquid;

#[derive(Resource, Default, Clone)]
pub(super) struct Water {
    pub field: aether_voxels::water::Field,
    revision: Option<u64>,
}
impl Water {
    pub(super) fn resume(&mut self, revision: u64, delta: f32) {
        self.revision = Some(revision);
        for at in std::sync::Arc::make_mut(&mut self.field.0)
            .arrival
            .values_mut()
        {
            *at += delta
        }
    }
    #[cfg(test)]
    pub(super) fn refresh(&mut self, world: &VoxelWorld, tree: &hierarchy::Tree) {
        self.plan(world, tree, 0.);
    }
    fn plan(&mut self, world: &VoxelWorld, tree: &hierarchy::Tree, now: f32) {
        let edits = tree.edits.as_ref().filter(|(rev, _)| {
            *rev == world.revision && self.revision.is_some_and(|last| last + 1 == *rev)
        });
        self.revision = Some(world.revision);
        if let Some((_, changes)) = edits {
            let wet = |p| self.flows.contains_key(&p) || world.blocks.get(&p).is_some_and(liquid);
            if !changes.iter().any(|c| {
                [c.before, c.after]
                    .into_iter()
                    .flatten()
                    .any(|(b, _)| liquid(&b))
                    || wet(c.pos)
                    || IVec3::AXES
                        .into_iter()
                        .any(|d| wet(c.pos + d) || wet(c.pos - d))
            }) {
                return;
            }
        }
        let _time = aether_sandbox::profile::scope("water.solve");
        let field = std::sync::Arc::make_mut(&mut self.field.0);
        if let Some((_, changes)) = edits {
            let mut sources = std::mem::take(&mut field.sources);
            sources.retain(|p| world.blocks.get(p).is_some_and(liquid));
            sources.extend(
                changes
                    .iter()
                    .map(|c| c.pos)
                    .filter(|p| world.blocks.get(p).is_some_and(liquid)),
            );
            field.solve_sources(
                &world.blocks,
                |p| tree.owner(p),
                harbor::inside,
                now,
                sources,
            );
        } else {
            field.solve(&world.blocks, |p| tree.owner(p), harbor::inside, now);
        }
    }
}

impl std::ops::Deref for Water {
    type Target = aether_voxels::water::Water;
    fn deref(&self) -> &Self::Target {
        &self.field.0
    }
}
pub(super) fn update(
    time: Res<Time>,
    scenes: Res<harbor::Scenes>,
    selection: Res<Selection>,
    bodies: Query<&Body>,
    mut water: ResMut<Water>,
) {
    if !scenes.island {
        return;
    }
    let Ok(body) = bodies.get(selection.island) else {
        return;
    };
    if water.revision != Some(body.world.revision) {
        water.plan(&body.world, &body.editor.tree, time.elapsed_secs());
    }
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
        assert!(water.arrived(first, 5.33));
        assert!(!water.arrived(last, 5.33));
        let at = water.arrival[&last];
        world.revision += 1;
        water.plan(&mut world, &mut tree, 5.4);
        assert_eq!(at, water.arrival[&last]);
        assert!(water.arrived(last, at));
        assert!(!water.arrived(side, at));
        assert!(water.arrived(side, at + 0.13));
        world.blocks.remove(&IVec3::ZERO);
        water.plan(&mut world, &mut tree, 6.);
        assert!(!world.blocks.values().any(liquid));
    }

    #[test]
    fn moving_source_rebuilds_flow_without_extending_bounds() {
        let (mut world, mut tree, mut water) = setup();
        water.refresh(&world, &tree);
        tree.refresh(&world);
        assert_eq!(tree.bounds().count, 1);
        let old = IVec3::ZERO;
        let new = IVec3::X * 4;
        let block = world.blocks[&old];
        hierarchy::apply(
            &mut world,
            &mut tree,
            &[
                hierarchy::Change {
                    pos: old,
                    before: Some((block, 1)),
                    after: None,
                },
                hierarchy::Change {
                    pos: new,
                    before: None,
                    after: Some((block, 1)),
                },
            ],
            true,
        );
        world.revision += 1;
        tree.refresh(&world);
        water.plan(&world, &tree, 10.);
        assert_eq!(tree.bounds().min, new);
        assert_eq!(tree.bounds().max, new);
        assert_eq!(tree.edits.as_ref().unwrap().0, world.revision);
        assert!(!water.flows.contains_key(&IVec3::NEG_Y));
        assert_eq!(water.current(new - IVec3::Y, 10.), Vec3::ZERO);
        assert!(water.current(new - IVec3::Y, 11.).y < 0.);
    }
    #[test]
    fn waterfall_stops_after_thirty_blocks() {
        let (mut world, mut tree, mut water) = setup();
        water.refresh(&mut world, &mut tree);
        for depth in 1..=30 {
            let p = IVec3::NEG_Y * depth;
            assert_eq!(water.flows[&p].level, 31 - depth as u8);
            assert!(water.flows[&p].falling);
            assert!(!world.blocks.contains_key(&p));
            assert!(water.current(p, 100.).y < 0.);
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
        assert!(!world.blocks.contains_key(&side));
        assert!(water.current(side, 100.).x > 0.);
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
