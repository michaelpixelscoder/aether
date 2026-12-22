use super::*;
use std::collections::HashSet;

#[derive(Default, Clone, Copy)]
pub struct Bounds {
    pub min: IVec3,
    pub max: IVec3,
    pub count: usize,
}
impl Bounds {
    pub fn add(&mut self, p: IVec3) {
        if self.count == 0 {
            self.min = p;
            self.max = p;
        } else {
            self.min = self.min.min(p);
            self.max = self.max.max(p);
        }
        self.count += 1;
    }
    pub fn size(self) -> IVec3 {
        if self.count == 0 {
            IVec3::ZERO
        } else {
            self.max - self.min + IVec3::ONE
        }
    }
    pub fn center(self) -> Vec3 {
        (self.max + self.min).as_vec3() * 0.5
    }
}
pub struct Node {
    pub collide: bool,
    pub part: Option<Box<rig::Part>>,
    pub name: String,
    pub parent: Option<usize>,
    pub group: bool,
    pub open: bool,
    pub bounds: Bounds,
}
#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    // The terrain or hull is the implicit owner of all untagged cells.
    pub owners: HashMap<IVec3, usize>,
    pub focus: usize,
    pub picked: HashSet<IVec3>,
    pub anchor: Option<IVec3>,
    revision: Option<u64>,
}
impl Tree {
    pub fn new(name: &str, base: &str) -> Self {
        let mut t = Self::default();
        t.add(0, name, true);
        t.add(0, base, false);
        t
    }
    pub fn add(&mut self, parent: usize, name: &str, group: bool) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            collide: true,
            part: None,
            name: name.into(),
            parent: (id != 0).then_some(parent),
            group,
            open: id == 0,
            bounds: default(),
        });
        self.revision = None;
        id
    }
    pub fn owner(&self, p: IVec3) -> usize {
        self.owners.get(&p).copied().unwrap_or(1)
    }
    pub fn path(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(id), |&i| self.nodes[i].parent)
    }
    pub fn contains(&self, p: IVec3) -> bool {
        self.focus == 0 || self.path(self.owner(p)).any(|i| i == self.focus)
    }
    pub fn parent(&self) -> usize {
        let n = &self.nodes[self.focus];
        if n.group {
            self.focus
        } else {
            n.parent.unwrap()
        }
    }
    pub fn select(&mut self, i: usize) {
        self.focus = i;
        self.clear();
        let mut cur = i;
        while let Some(parent) = self.nodes[cur].parent {
            self.nodes[parent].open = true;
            cur = parent;
        }
    }
    pub fn clear(&mut self) {
        self.picked.clear();
        self.anchor = None;
    }
    pub fn refresh(&mut self, w: &VoxelWorld) {
        if self.revision == Some(w.revision) {
            return;
        }
        self.revision = Some(w.revision);
        self.picked.retain(|p| w.blocks.contains_key(p));
        if self.anchor.is_some_and(|p| !w.blocks.contains_key(&p)) {
            self.anchor = None;
        }
        for n in &mut self.nodes {
            n.bounds = default();
        }
        for &p in w.blocks.keys() {
            let mut cur = Some(self.owner(p));
            while let Some(i) = cur {
                self.nodes[i].bounds.add(p);
                cur = self.nodes[i].parent;
            }
        }
        let n = &self.nodes[self.focus];
        if n.part.is_none() && !n.group && n.bounds.count == 0 {
            self.select(n.parent.unwrap());
        }
    }
    pub fn bounds(&self) -> Bounds {
        if self.nodes[self.focus].part.is_some() {
            return self.free_bounds();
        }
        if self.picked.is_empty() {
            return self.nodes[self.focus].bounds;
        }
        let mut b = Bounds::default();
        for &p in &self.picked {
            b.add(p)
        }
        b
    }
    pub fn pick(&mut self, w: &VoxelWorld, p: IVec3, shift: bool, volume: bool, toggle: bool) {
        if !self.contains(p) {
            return;
        }
        if !toggle {
            self.picked.clear();
        }
        if shift && let Some(a) = self.anchor {
            if volume {
                let (lo, hi) = (a.min(p), a.max(p));
                for &q in w.blocks.keys() {
                    if q.cmpge(lo).all() && q.cmple(hi).all() && self.contains(q) {
                        self.picked.insert(q);
                    }
                }
            } else {
                let steps = (p - a).abs().max_element().max(1);
                for i in 0..=steps {
                    let q = a
                        .as_vec3()
                        .lerp(p.as_vec3(), i as f32 / steps as f32)
                        .round()
                        .as_ivec3();
                    if w.blocks.contains_key(&q) && self.contains(q) {
                        self.picked.insert(q);
                    }
                }
            }
        } else {
            self.anchor = Some(p);
            if !self.picked.insert(p) {
                self.picked.remove(&p);
            }
        }
    }
}
#[derive(Clone)]
pub struct Change {
    pub pos: IVec3,
    pub before: Option<(Block, usize)>,
    pub after: Option<(Block, usize)>,
}
pub fn apply(w: &mut VoxelWorld, t: &mut Tree, changes: &[Change], forward: bool) {
    for c in changes {
        if let Some((b, i)) = if forward { c.after } else { c.before } {
            w.blocks.insert(c.pos, b);
            t.owners.insert(c.pos, i);
        } else {
            w.blocks.remove(&c.pos);
            t.owners.remove(&c.pos);
        }
    }
}
pub fn commit(w: &mut VoxelWorld, e: &mut EditorState, changes: Vec<Change>) {
    if changes.is_empty() {
        return;
    }
    apply(w, &mut e.tree, &changes, true);
    e.undo.push(changes);
    e.redo.clear();
    w.revision += 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> (VoxelWorld, Tree) {
        let mut w = VoxelWorld::single(IVec3::ZERO, BlockKind::Stone.into());
        let mut t = Tree::new("Island", "Ground");
        let house = t.add(0, "House", true);
        let roof = t.add(house, "Roof", false);
        for x in 0..3 {
            for z in 0..3 {
                let p = IVec3::new(x, 1, z);
                w.blocks.insert(
                    p,
                    Block {
                        kind: BlockKind::WoodenPlank,
                        axis: GrainAxis::Z,
                    },
                );
                t.owners.insert(p, roof);
            }
        }
        t.refresh(&w);
        t.select(house);
        (w, t)
    }
    #[test]
    fn nested_selection_and_inclusive_ranges() {
        let (w, mut t) = scene();
        assert_eq!(t.bounds().count, 9);
        assert_eq!(t.nodes[0].bounds.count, 10);
        t.pick(&w, IVec3::Y, false, false, false);
        t.pick(&w, IVec3::new(2, 1, 2), true, false, false);
        assert_eq!(t.picked.len(), 3);
        t.pick(&w, IVec3::new(2, 1, 2), true, true, false);
        assert_eq!(t.picked.len(), 9);
        t.pick(&w, IVec3::ZERO, false, false, false);
        assert_eq!(t.picked.len(), 9);
        t.pick(&w, IVec3::Y, false, false, true);
        assert_eq!(t.picked.len(), 8);
    }
    #[test]
    fn stamping_and_undo_restore_material_axis_and_owner() {
        let (mut w, t) = scene();
        let asset = library::Asset::capture("House".into(), &w, &t, t.focus, true);
        let mut e = EditorState {
            tree: t,
            ..default()
        };
        let old = w.blocks.clone();
        asset.place(
            &mut w,
            &mut e,
            Hit {
                cell: IVec3::Y,
                normal: IVec3::NEG_Y,
            },
            true,
        );
        assert_eq!(w.blocks[&IVec3::ZERO].axis, GrainAxis::Z);
        assert_eq!(e.tree.owner(IVec3::ZERO), e.tree.focus);
        undo(&mut w, &mut e);
        assert_eq!(old, w.blocks);
        assert_eq!(e.tree.owner(IVec3::ZERO), 1);
        redo(&mut w, &mut e);
        assert_eq!(w.blocks.len(), old.len() + asset.cells.len() - 1);
    }
}
