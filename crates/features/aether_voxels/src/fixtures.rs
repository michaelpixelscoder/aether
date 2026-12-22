//! Shared reference constructions used by the editor and rendering gallery.
use crate::surface::GrainAxis;
use bevy::prelude::*;
use std::collections::HashMap;

/// Closed hull with transverse flooring, long rails and upright stern posts.
pub fn wooden_hull() -> HashMap<IVec3, GrainAxis> {
    let mut hull = HashMap::new();
    for x in -6..=5 {
        for z in -2..=2 {
            hull.insert(IVec3::new(x, 0, z), GrainAxis::Z);
        }
        for z in [-3, 3] {
            let axis = if x == -6 { GrainAxis::Y } else { GrainAxis::X };
            for y in 0..=if x <= -5 { 2 } else { 1 } {
                hull.insert(IVec3::new(x, y, z), axis);
            }
        }
    }
    for z in -2..=2 {
        for (x, y) in [(-6, 1), (-6, 2), (5, 1)] {
            hull.insert(IVec3::new(x, y, z), GrainAxis::Z);
        }
    }
    hull
}
