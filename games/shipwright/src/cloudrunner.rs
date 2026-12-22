//! Cloudrunner in body coordinates. The bow points down X, deck height is 9.
use super::{Block, BlockKind::*, GrainAxis::*, VoxelWorld};
use bevy::prelude::*;

pub(super) fn build() -> VoxelWorld {
    let mut world = VoxelWorld {
        blocks: Default::default(),
        revision: 1,
    };
    let mut put = |x, y, z, kind, axis| {
        world
            .blocks
            .insert(IVec3::new(x, y, z), Block { kind, axis });
    };
    // Stepped ribs, hollow hold, sheer line and raised forecastle.
    for x in -24i32..=24 {
        let beam = (9 - ((-x - 10).max(0) * 3 + 2) / 5 - (x - 18).max(0) / 2).max(1);
        let keel = ((-x - 14).max(0) * 2 / 3).max((x - 17).max(0) / 2);
        let deck = 9 + (-x - 15).max(0) / 4;
        for y in keel..=deck {
            let w = (beam - [6, 4, 3, 2, 1, 1, 0][(y - keel).min(6) as usize]).max(0);
            for z in -w..=w {
                if y > keel && y < deck && z.abs() < w - 1 {
                    continue;
                }
                let kind = if y == deck && z.abs() == w {
                    Brass
                } else if y == keel && keel == 0 {
                    Iron
                } else {
                    WoodenPlank
                };
                put(x, y, z, kind, X);
            }
        }
        for s in [-1, 1] {
            let z = s * beam;
            if x % 4 == 0 || x.abs() == 23 {
                for y in deck - 2..=deck + 3 {
                    put(x, y, z, if y == deck + 3 { Brass } else { WoodenPlank }, Y);
                }
            }
            put(x, deck + 2, z, WoodenPlank, X);
            if matches!(x, -10 | 1 | 19) {
                for y in 4..=8 {
                    put(x, y, z, if y == 6 { Brass } else { Iron }, Y);
                }
            }
        }
    }
    // Paired pennants hanging over the gunwales.
    for s in [-1, 1] {
        for x in -7..=-4 {
            for y in 4..=9 {
                put(x, y, 10 * s, if y == 4 { Brass } else { Canvas }, Y);
            }
        }
    }
    // Bow spar, suspension lantern and foredeck capstan.
    for x in -36..=-16 {
        put(
            x,
            12 + (-x - 16) / 7,
            0,
            if x % 5 == 0 { Brass } else { WoodenPlank },
            X,
        );
    }
    for (x, y) in [(-30, 13), (-23, 12)] {
        put(x, y, 0, Brass, Y);
    }
    for y in 7..=14 {
        put(
            -34,
            y,
            0,
            if (8..=9).contains(&y) {
                Lantern
            } else if (11..14).contains(&y) {
                Rope
            } else {
                Brass
            },
            Y,
        );
    }
    for y in [7, 10] {
        for z in -1..=1 {
            for x in -35..=-33 {
                put(x, y, z, Iron, X);
            }
        }
    }
    for y in 10..=13 {
        for z in -2..=2 {
            for x in -18..=-16 {
                put(x, y, z, if y == 12 { Brass } else { WoodenPlank }, Z);
            }
        }
    }
    // Stern cabin with two tiers of windows, overhanging eaves and a roof rail.
    for y in 10..=21 {
        let (w, start, end): (i32, i32, i32) = match y {
            15 | 21 => (8, 9, 25),
            16..=20 => (6, 12, 23),
            _ => (7, 10, 23),
        };
        for x in start..=end {
            for z in -w..=w {
                let side = z.abs() == w;
                if !side && x != start && x != end && y != 15 && y != 21 {
                    continue;
                }
                if x == start && z.abs() < 2 && y <= 13 {
                    continue;
                }
                let (kind, axis) = if y == 21 {
                    (Canvas, X)
                } else if y == 15 {
                    (WoodenPlank, X)
                } else if (side && (x - start) % 4 == 0) || (!side && z % 4 == 0) {
                    (ReinforcedWood, Y)
                } else if matches!(y, 12 | 13 | 18 | 19) {
                    (Lantern, Y)
                } else {
                    (WoodenPlank, if side { X } else { Z })
                };
                put(x, y, z, kind, axis);
            }
        }
    }
    for s in [-1, 1] {
        for x in 10..=24 {
            if (x - 10) % 3 == 0 {
                put(x, 22, s * 7, Brass, Y);
            }
            put(x, 23, s * 7, WoodenPlank, X);
        }
        for z in -7..=7 {
            put(17 + s * 7, 23, z, WoodenPlank, Z);
        }
        // Outboard engine. Annular brass collars around a stepped crystal lens.
        for x in 4i32..=22 {
            for dy in -5..=5 {
                for dz in -5..=5 {
                    let r = dy * dy + dz * dz;
                    let collar = matches!(x, 6 | 7 | 16 | 17 | 21);
                    let kind = if x <= 5 {
                        if r > if x == 4 { 1 } else { 6 } {
                            continue;
                        }
                        Crystal
                    } else if r <= 9 && x <= 7 {
                        Crystal
                    } else if r <= if collar { 26 } else { 19 } {
                        if (collar && r > 14) || (x >= 17 && r > 9) {
                            Brass
                        } else {
                            Iron
                        }
                    } else {
                        continue;
                    };
                    put(x, 6 + dy, s * (12 + dz), kind, X);
                }
            }
        }
        for x in 22..=35 {
            put(x, 6, s * 12, if x % 3 == 0 { Brass } else { Iron }, X);
        }
        for i in -5i32..=5 {
            for (dy, dz) in [(i, i / 2), (-i / 2, i)] {
                for x in 30..=31 {
                    put(
                        x,
                        6 + dy,
                        s * (12 + dz),
                        if i.abs() < 2 { Brass } else { WoodenPlank },
                        X,
                    );
                }
            }
        }
    }
    // Mainmast, fighting top, yards and forked pennant.
    for y in 10..=46 {
        let w = if y < 14 {
            2
        } else if y < 39 {
            1
        } else {
            0
        };
        for x in -w..=w {
            for z in -w..=w {
                put(
                    x - 3,
                    y,
                    z,
                    if matches!(y, 13 | 16 | 38 | 42 | 46) {
                        Brass
                    } else {
                        WoodenPlank
                    },
                    Y,
                );
            }
        }
    }
    for x in -6..=0 {
        for z in -3..=3 {
            if (x + 3) * (x + 3) + z * z <= 11 {
                put(x, 41, z, WoodenPlank, Z);
            }
        }
    }
    for i in 1..=14 {
        for j in 0..4 {
            if i > 11 && (j == 1 || j == 2) {
                continue;
            }
            put(i - 3, 46 - j - i / 6, (i / 3) % 2, Canvas, X);
        }
    }
    for y in [15, 39] {
        for z in -19i32..=19 {
            put(
                -5,
                y,
                z,
                if z.abs() % 6 == 1 { Brass } else { WoodenPlank },
                Z,
            );
        }
    }
    // A filled sail with an eight-point compass rose woven into both faces.
    for h in -11i32..=11 {
        let x = -6 - (121 - h * h) / 31;
        for z in -17i32..=17 {
            let (a, b) = (z.abs().max(h.abs()), z.abs().min(h.abs()));
            let r = h * h + z * z;
            let gold = (45..=58).contains(&r)
                || (a <= 10 && b == 0)
                || a + 4 * b <= 8
                || (a == b && a <= 6);
            put(x, 27 + h, z, if gold && r > 2 { Brass } else { Canvas }, Z);
        }
    }
    // Seat both ends of the cloth against their yards.
    for y in [15, 39] {
        for z in -17..=17 {
            put(-6, y, z, WoodenPlank, Z);
        }
    }
    // Stays and shrouds land on deck posts.
    for i in 1..32 {
        put(-3 - i * 31 / 32, 46 - i, 0, Rope, Y);
    }
    for s in [-1, 1] {
        for i in 1..16 {
            put(-5 + i, 39 - i, s * (19 - i), Rope, X);
        }
        put(-5, 38, s * 18, Brass, Y);
        put(11, 24, s * 4, Brass, Y);
        put(11, 23, s * 4, Brass, X);
        for i in 1..12 {
            put(-5 + i, 15 - i / 2, s * (18 - i * 9 / 12), Rope, X);
        }
    }
    world
}
