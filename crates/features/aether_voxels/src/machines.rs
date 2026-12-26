//! Multi-cell recipes use the same material cells as the editor and Library.
//! A machine only operates while its complete connected footprint exists.
use super::*;
use BlockKind::*;
pub type Cells = HashMap<IVec3, Block>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Helm,
    Seat,
    Gravity,
    Propeller,
    Wheel,
}
pub const FACES: [IVec3; 4] = [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z];
impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Helm,
        Self::Seat,
        Self::Gravity,
        Self::Propeller,
        Self::Wheel,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Helm => "Helm",
            Self::Seat => "Driving seat",
            Self::Gravity => "Gravity engine",
            Self::Propeller => "Propeller",
            Self::Wheel => "Motor wheel",
        }
    }
    pub fn mount(self, normal: IVec3, face: IVec3) -> Option<IVec3> {
        if self == Self::Wheel {
            (normal.y == 0).then(|| IVec3::Y.cross(normal))
        } else {
            (normal == IVec3::Y).then_some(face)
        }
    }
    // Authored along +X, with a bottom mounting cell and a keyed nose.
    fn model(self) -> Vec<(IVec3, BlockKind)> {
        let mut v = vec![];
        let mut put = |x, y, z, b| v.push((IVec3::new(x, y, z), b));
        match self {
            Self::Wheel => {
                put(0, 0, 0, Iron);
                put(0, 1, 0, Brass);
                put(1, 1, 0, Crystal);
                for x in -1..=1 {
                    for y in -1..=1 {
                        put(x, y, 1, if x == 0 && y == 0 { Brass } else { Iron });
                    }
                }
            }
            Self::Gravity => {
                for x in -1..=1i32 {
                    for z in -1..=1i32 {
                        let rim = x.abs() + z.abs();
                        put(x, 0, z, if rim == 0 { Crystal } else { Iron });
                        put(x, 1, z, if rim == 2 { Brass } else { Crystal });
                        put(x, 2, z, if rim == 0 { Lantern } else { ReinforcedWood });
                    }
                }
            }
            Self::Propeller => {
                put(0, 0, 0, Brass);
                put(0, 1, 0, Iron);
                put(0, 2, 0, Crystal);
                put(1, 2, 0, Brass);
                put(-1, 2, 0, Iron);
                for s in [-1, 1] {
                    put(-1, 2, s, Brass);
                    put(-1, 2, 2 * s, WoodenPlank);
                    put(-1, 2 + s, 2 * s, WoodenPlank);
                    put(-1, 2 + s, 0, Brass);
                    put(-1, 2 + 2 * s, 0, WoodenPlank);
                }
            }
            Self::Helm | Self::Seat => {
                put(0, 0, 0, Lantern);
                put(0, 1, 0, ReinforcedWood);
                put(0, 3, 0, Brass);
                put(1, 3, 0, Crystal);
                for s in [-1, 1] {
                    put(0, 3, s, WoodenPlank);
                    put(0, 3 + s, 0, WoodenPlank);
                    for z in [-1, 1] {
                        put(0, 3 + s, z, Brass);
                    }
                }
                if self == Self::Seat {
                    for x in -3..=-1 {
                        put(x, 0, 0, Iron);
                        put(x, 1, 0, Canvas);
                    }
                    for y in 2..=4 {
                        put(-3, y, 0, Canvas);
                    }
                } else {
                    put(1, 0, 0, Brass);
                }
            }
        }
        v
    }
    pub fn footprint(self, base: IVec3, face: IVec3) -> Vec<(IVec3, Block)> {
        let side = face.cross(IVec3::Y);
        self.model()
            .into_iter()
            .map(|(p, b)| (base + face * p.x + IVec3::Y * p.y + side * p.z, b.into()))
            .collect()
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Machine {
    pub kind: Kind,
    pub base: IVec3,
    pub face: IVec3,
}
impl Machine {
    pub fn contains(self, p: IVec3) -> bool {
        self.kind
            .footprint(self.base, self.face)
            .iter()
            .any(|(q, _)| *q == p)
    }
}
pub fn detect(cells: &Cells) -> Vec<Machine> {
    let mut found = Vec::new();
    let mut used = std::collections::HashSet::new();
    let mut bases: Vec<_> = cells
        .iter()
        .filter(|(_, b)| matches!(b.kind, Lantern | Crystal | Brass | Iron))
        .map(|(&p, _)| p)
        .collect();
    bases.sort_unstable_by_key(|p| p.to_array());
    for kind in Kind::ALL {
        let model = kind.model();
        for &base in &bases {
            if cells[&base].kind != model.iter().find(|(p, _)| *p == IVec3::ZERO).unwrap().1
                || used.contains(&base)
            {
                continue;
            }
            for face in FACES {
                let side = face.cross(IVec3::Y);
                let world = |p: IVec3| base + face * p.x + IVec3::Y * p.y + side * p.z;
                if model.iter().all(|&(p, b)| {
                    cells.get(&world(p)).is_some_and(|c| c.kind == b) && !used.contains(&world(p))
                }) {
                    used.extend(model.iter().map(|(p, _)| world(*p)));
                    found.push(Machine { kind, base, face });
                    break;
                }
            }
        }
    }
    found
}
pub fn skiff() -> Cells {
    let mut cells = Cells::new();
    for x in -9..=9i32 {
        for z in -6..=6i32 {
            if x.abs() + z.abs() > 14 {
                continue;
            }
            let kind = if z.abs() == 6 || x.abs() == 9 {
                ReinforcedWood
            } else if z.abs() == 2 {
                Brass
            } else {
                WoodenPlank
            };
            cells.insert(
                IVec3::new(x, 0, z),
                Block {
                    kind,
                    axis: GrainAxis::X,
                },
            );
        }
    }
    for s in [-1, 1] {
        for z in [-5, 5] {
            cells.extend(Kind::Gravity.footprint(IVec3::new(6 * s, 1, z), IVec3::X));
        }
        // Opposed pairs provide independent forward and reverse thrust.
        for z in [-4, 4] {
            cells.extend(Kind::Propeller.footprint(IVec3::new(3 * s, 1, z), IVec3::X * -s));
        }
    }
    cells.extend(Kind::Helm.footprint(IVec3::new(4, 1, 0), IVec3::X));
    cells
}
pub const BERTH: Vec3 = Vec3::new(148., 22., 21.);

pub fn weight(kind: BlockKind) -> f32 {
    use BlockKind::*;
    match kind {
        Iron => 7.85,
        Brass => 8.5,
        Stone | Glass | Crystal => 2.5,
        StoneWall => 2.2,
        ReinforcedStone => 3.,
        ReinforcedWood => 1.2,
        Dirt | Grass | Path | BrickWall | Plaster => 1.7,
        Leaf | Bush | Flower | Foam | Canvas => 0.1,
        Rope | WoodenPlank | Trunk | Branch | Fir | Oak => 0.65,
        Lantern | Water | Roof => 1.,
    }
}

/// Resolve a hit using only nearby possible mounting points, even on a large island.
pub fn at(cells: &Cells, p: IVec3) -> Option<Machine> {
    let hit = cells.get(&p)?.kind;
    for kind in Kind::ALL {
        let model = kind.model();
        for face in FACES {
            let map = |v: IVec3| face * v.x + IVec3::Y * v.y + face.cross(IVec3::Y) * v.z;
            for &(offset, k) in &model {
                if k != hit {
                    continue;
                }
                let base = p - map(offset);
                if model
                    .iter()
                    .all(|&(q, b)| cells.get(&(base + map(q))).is_some_and(|c| c.kind == b))
                {
                    return Some(Machine { base, face, kind });
                }
            }
        }
    }
    None
}
impl Machine {
    pub fn cells(self) -> impl Iterator<Item = IVec3> {
        self.kind
            .footprint(self.base, self.face)
            .into_iter()
            .map(|(p, _)| p)
    }
}
pub fn highlight(cells: &Cells, p: IVec3, frame: Transform) -> Transform {
    let (a, b) = at(cells, p)
        .map(|m| m.cells().fold((p, p), |(a, b), q| (a.min(q), b.max(q))))
        .unwrap_or((p, p));
    Transform::from_translation(frame.transform_point((a + b).as_vec3() * 0.5))
        .with_rotation(frame.rotation)
        .with_scale((b - a + IVec3::ONE).as_vec3())
}
pub const LAKE: Vec3 = Vec3::new(-72., 19., -32.);
pub const ROAD: Vec3 = Vec3::new(149., 24., 0.);
pub fn rover() -> Cells {
    let mut c = Cells::new();
    for x in -7i32..=7 {
        for z in -3i32..=3 {
            c.insert(
                IVec3::new(x, 0, z),
                if z.abs() == 3 {
                    ReinforcedWood
                } else {
                    WoodenPlank
                }
                .into(),
            );
            if x.abs() == 7 {
                c.insert(
                    IVec3::new(x, 1, z),
                    if z.abs() == 2 { Lantern } else { Iron }.into(),
                );
            }
        }
    }
    for x in 3..=6 {
        for z in -2i32..=2 {
            c.insert(
                IVec3::new(x, 1, z),
                if z.abs() == 2 { Brass } else { ReinforcedWood }.into(),
            );
        }
    }
    for z in -3i32..=3 {
        for y in 2..=4 {
            c.insert(
                IVec3::new(3, y, z),
                if z.abs() == 3 || y == 4 { Iron } else { Glass }.into(),
            );
        }
        c.insert(IVec3::new(-6, 1, z), ReinforcedWood.into());
    }
    for s in [-1, 1] {
        for x in [-5, 5] {
            c.extend(Kind::Wheel.footprint(IVec3::new(x, 0, 4 * s), IVec3::X * s));
        }
    }
    c.extend(Kind::Seat.footprint(IVec3::new(1, 1, 0), IVec3::X));
    c
}
pub fn launch() -> Cells {
    let mut c = Cells::new();
    for x in -11i32..=12 {
        let w = 5 - (x - 6).max(0) * 2 / 3;
        for z in -w..=w {
            c.insert(IVec3::new(x, 0, z), WoodenPlank.into());
            if z.abs() == w || x == -11 || x == 12 {
                for y in 1..=3 {
                    c.insert(
                        IVec3::new(x, y, z),
                        if y == 3 { ReinforcedWood } else { WoodenPlank }.into(),
                    );
                }
            }
            if x == 7 {
                c.insert(IVec3::new(x, 1, z), WoodenPlank.into());
            }
        }
    }
    for s in [-1, 1] {
        for x in -10..=6 {
            c.insert(
                IVec3::new(x, 2, 5 * s),
                if x % 4 == 0 { Brass } else { ReinforcedWood }.into(),
            );
        }
        c.insert(IVec3::new(6, 4, 5 * s), Lantern.into());
    }
    c.extend(Kind::Helm.footprint(IVec3::new(2, 1, 0), IVec3::X));
    for s in [-1, 1] {
        c.extend(Kind::Propeller.footprint(IVec3::new(-8, 1, s * 2), IVec3::X * s));
    }
    c
}
