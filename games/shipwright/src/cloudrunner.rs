//! Cloudrunner in body coordinates. The bow points down X, deck top layer is 19.
#[cfg(test)]
use super::BlockKind::*;
use super::VoxelWorld;
use bevy::prelude::*;

pub(super) fn build() -> (VoxelWorld, super::hierarchy::Tree) {
    let (world, layout) = aether_voxels::harbor::cloudrunner();
    let mut t = super::hierarchy::Tree::from(layout);
    use super::rig::{Part, Pattern};
    t.attach("Running rigging", Part::default(), true);
    let group = t.focus;
    let mut sail = Part::span(
        Vec3::new(-12., 76., -34.),
        Vec3::new(-12., 76., 34.),
        Pattern::new(35, 23),
    );
    // Tie both hems to the yards and cut extra cloth for a curved belly.
    let cloth = sail.sheet.as_mut().unwrap();
    for h in -11i32..=11 {
        for z in -17i32..=17 {
            let i = ((h + 11) * 35 + z + 17) as usize;
            let node = &mut sail.graph.nodes[i];
            (node.position.z, cloth.tiles[i].color) = aether_voxels::harbor::sail_tile(h, z);
            node.position.z *= 2.;
            if h.abs() == 11 {
                node.inverse_mass = 0.;
            }
        }
    }
    sail.set_rest_shape();
    sail.dynamic = true;
    t.attach("Compass mainsail", sail, false);
    let line = |name: &str, a: Vec3, b: Vec3, sag: f32| {
        t.select(group);
        t.attach(
            name,
            Part::line(a, b, a.distance(b).ceil() as usize, sag),
            false,
        );
    };
    aether_voxels::harbor::rigging(line);
    t.select(0);
    let mut anvil = Part {
        dynamic: true,
        pose: Transform::from_xyz(-24., 20., 4.),
        ..default()
    };
    anvil.voxels = aether_voxels::harbor::anvil();
    t.attach("Anvil", anvil, false);
    t.select(0);
    (world, t)
}

#[cfg(test)]
#[test]
fn generated_ship_groups_own_real_geometry() {
    let (w, mut tree) = build();
    tree.refresh(&w);
    for node in &tree.nodes {
        assert!(
            node.bounds.count > 0 || node.part.is_some(),
            "{}",
            node.name
        );
    }
    let anvil = tree.nodes.iter().find(|n| n.name == "Anvil").unwrap();
    let part = anvil.part.as_ref().unwrap();
    assert!(anvil.collide && part.dynamic && !part.voxels.is_empty());
    assert!(part.voxels.iter().all(|(p, _)| {
        !w.blocks
            .contains_key(&(*p + part.pose.translation.as_ivec3()))
    }));
    let sheets: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|n| n.part.as_ref()?.sheet.as_ref())
        .collect();
    assert_eq!(sheets.iter().filter(|s| s.height == 1).count(), 6);
    let sail = sheets.iter().find(|s| s.width == 35).unwrap();
    assert_eq!(sail.tiles[11 * 35 + 24].color, [235, 164, 66]);
    for (&cell, b) in &w.blocks {
        if b.kind == Crystal {
            let name = &tree.nodes[tree.owner(cell)].name;
            assert!(name.ends_with("engine") || name == "Helm");
        }
    }
}
