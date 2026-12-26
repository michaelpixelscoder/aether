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
#[derive(Clone)]
pub struct Node {
    pub collide: bool,
    pub part: Option<Box<rig::Part>>,
    pub name: String,
    pub parent: Option<usize>,
    pub group: bool,
    pub open: bool,
    pub bounds: Bounds,
}
#[derive(Default, Clone)]
pub struct Tree {
    pub nodes: Vec<Node>,
    // The terrain or hull is the implicit owner of all untagged cells.
    pub owners: HashMap<IVec3, usize>,
    pub focus: usize,
    pub deselected: bool,
    pub picked: HashSet<IVec3>,
    pub anchor: Option<IVec3>,
    pub hull_mass: Option<rig::rigid::Mass>,
    pub mass_revision: Option<u64>,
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
    pub fn free_grid(&self) -> Option<VoxelWorld> {
        let part = self.nodes.get(self.focus)?.part.as_ref()?;
        (!part.voxels.is_empty()).then(|| VoxelWorld {
            blocks: part.voxels.iter().copied().collect(),
            revision: 0,
        })
    }
    pub fn contains(&self, p: IVec3) -> bool {
        if let Some(part) = &self.nodes[self.focus].part {
            return !part.voxels.is_empty();
        }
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
        self.deselected = false;
        self.focus = i;
        self.clear();
        let mut cur = i;
        while let Some(parent) = self.nodes[cur].parent {
            self.nodes[parent].open = true;
            cur = parent;
        }
    }
    pub fn deselect(&mut self) {
        self.select(0);
        self.deselected = true;
    }
    pub fn clear(&mut self) {
        self.picked.clear();
        self.anchor = None;
    }
    pub fn include_flow(&mut self, p: IVec3, owner: usize, revision: u64) {
        if self.revision != Some(revision) {
            return;
        }
        let mut current = Some(owner);
        while let Some(i) = current {
            self.nodes[i].bounds.add(p);
            current = self.nodes[i].parent;
        }
    }
    pub fn refresh(&mut self, w: &VoxelWorld) {
        if self.revision == Some(w.revision) {
            return;
        }
        self.revision = Some(w.revision);
        // Selection coordinates belong to the focused object's grid.
        if self.nodes[self.focus].part.is_none() {
            self.picked.retain(|p| w.blocks.contains_key(p));
            if self.anchor.is_some_and(|p| !w.blocks.contains_key(&p)) {
                self.anchor = None;
            }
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
        if self.deselected {
            return Bounds::default();
        }
        if self.nodes[self.focus].part.is_some() {
            if !self.picked.is_empty() {
                let mut b = Bounds::default();
                let frame = self.local_pose(self.focus);
                for p in &self.picked {
                    b.add(frame.transform_point(p.as_vec3()).round().as_ivec3());
                }
                return b;
            }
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
    pub fn pick(&mut self, w: &VoxelWorld, p: IVec3, shift: bool, toggle: bool) {
        if !self.contains(p) {
            return;
        }
        if !toggle {
            self.picked.clear();
        }
        if shift && let Some(a) = self.anchor {
            let (lo, hi) = (a.min(p), a.max(p));
            for &q in w.blocks.keys() {
                if q.cmpge(lo).all() && q.cmple(hi).all() && self.contains(q) {
                    self.picked.insert(q);
                }
            }
            for machine in aether_sandbox::machines::detect(&w.blocks) {
                if machine.cells().any(|q| self.picked.contains(&q)) {
                    self.picked.extend(machine.cells());
                }
            }
        } else if let Some(machine) = aether_sandbox::machines::at(&w.blocks, p) {
            if self.picked.contains(&p) {
                for q in machine.cells() {
                    self.picked.remove(&q);
                }
            } else {
                self.picked.extend(machine.cells());
            }
        } else if !self.picked.insert(p) {
            self.picked.remove(&p);
        }
        self.anchor = Some(p);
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
pub fn apply_local(t: &mut Tree, id: usize, changes: &[Change], forward: bool) {
    let part = t.nodes[id].part.as_mut().unwrap();
    let mut cells: HashMap<_, _> = part.voxels.drain(..).collect();
    for c in changes {
        if let Some((b, _)) = if forward { c.after } else { c.before } {
            cells.insert(c.pos, b);
        } else {
            cells.remove(&c.pos);
        }
    }
    if t.focus == id {
        t.picked.retain(|p| cells.contains_key(p));
        t.anchor = t.anchor.filter(|p| cells.contains_key(p));
    }
    part.voxels.extend(cells);
}
pub fn commit(w: &mut VoxelWorld, e: &mut EditorState, changes: Vec<Change>) {
    if changes.is_empty() {
        return;
    }
    let local = e
        .tree
        .nodes
        .get(e.tree.focus)
        .and_then(|n| n.part.as_ref())
        .filter(|part| !part.voxels.is_empty())
        .map(|_| e.tree.focus);
    if let Some(id) = local {
        apply_local(&mut e.tree, id, &changes, true);
    } else {
        apply(w, &mut e.tree, &changes, true);
        w.revision += 1;
    }
    e.undo.push(Edit {
        released: vec![],
        changes,
        local,
        detached: None,
    });
    e.redo.clear();
}

/// Extract in body-local space so the new rigid part starts exactly where
/// the selected grid cells were, including material and grain orientation.
pub fn detach(w: &mut VoxelWorld, e: &mut EditorState, dynamic: bool) -> Result<(), &'static str> {
    let t = &mut e.tree;
    if t.nodes[t.focus].part.is_some() {
        return Err("Already a free entity");
    }
    let selected = !t.picked.is_empty();
    if !selected && t.nodes[t.focus].group {
        return Err("Select grid voxels or a grid item first");
    }
    let cells: Vec<_> = if selected {
        t.picked.iter().copied().collect()
    } else {
        w.blocks
            .keys()
            .filter(|&&p| t.owner(p) == t.focus)
            .copied()
            .collect()
    };
    if cells.is_empty() || cells.len() == w.blocks.len() {
        return Err("Leave at least one voxel on the grid");
    }
    if cells
        .iter()
        .any(|p| w.blocks.get(p).is_none_or(water::liquid))
    {
        return Err("Select solid voxels only. Water belongs to the simulation grid");
    }
    let mut bounds = Bounds::default();
    for &p in &cells {
        bounds.add(p)
    }
    let center = bounds.center().round().as_ivec3();
    let part = rig::Part {
        pose: Transform::from_translation(center.as_vec3()),
        voxels: cells.iter().map(|&p| (p - center, w.blocks[&p])).collect(),
        dynamic,
        ..default()
    };
    let changes = cells
        .into_iter()
        .map(|pos| Change {
            pos,
            before: Some((w.blocks[&pos], t.owner(pos))),
            after: None,
        })
        .collect();
    let name = if selected {
        "Free voxels".to_owned()
    } else {
        t.nodes[t.focus].name.clone()
    };
    let collide = t.nodes[t.focus].collide;
    commit(w, e, changes);
    let t = &mut e.tree;
    t.attach(&name, part, false);
    let id = t.focus;
    t.nodes[id].collide = collide;
    e.undo.last_mut().unwrap().detached = Some((id, None));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detached_voxels_preserve_pose_and_undo_without_duplicates() {
        let (mut w, mut t) = scene();
        let original = w.blocks.clone();
        let pos = IVec3::new(1, 1, 1);
        let owner = t.owner(pos);
        t.select(owner);
        t.picked.extend([pos, pos + IVec3::X]);
        let mut e = EditorState {
            tree: t,
            ..default()
        };
        detach(&mut w, &mut e, true).unwrap();
        let id = e.tree.focus;
        let part = e.tree.nodes[id].part.as_ref().unwrap();
        assert!(part.dynamic);
        assert_eq!(part.voxels.len(), 2);
        for (local, b) in &part.voxels {
            let cell = part.pose.transform_point(local.as_vec3()).as_ivec3();
            assert_eq!(original[&cell], *b);
            assert!(!w.blocks.contains_key(&cell));
        }
        undo(&mut w, &mut e);
        assert_eq!(w.blocks, original);
        assert_eq!(e.tree.owner(pos), owner);
        assert!(e.tree.nodes[id].part.is_none());
        redo(&mut w, &mut e);
        assert_eq!(w.blocks.len(), original.len() - 2);
        assert!(e.tree.nodes[id].part.as_ref().unwrap().dynamic);
    }

    #[test]
    fn free_edits_replay_on_the_object_even_when_focus_changes() {
        let (mut w, mut tree) = scene();
        let before = w.blocks.clone();
        tree.attach(
            "Free",
            rig::Part {
                voxels: vec![(IVec3::ZERO, BlockKind::Iron.into())],
                ..default()
            },
            false,
        );
        let id = tree.focus;
        let mut e = EditorState { tree, ..default() };
        let mut local = e.tree.free_grid().unwrap();
        apply_click(
            &mut local,
            &mut e,
            Hit {
                cell: IVec3::ZERO,
                normal: IVec3::X,
            },
            false,
            false,
            false,
        );
        assert_eq!(e.tree.free_grid().unwrap().blocks.len(), 2);
        e.tree.select(0);
        undo(&mut w, &mut e);
        assert_eq!(e.tree.nodes[id].part.as_ref().unwrap().voxels.len(), 1);
        redo(&mut w, &mut e);
        assert_eq!(e.tree.nodes[id].part.as_ref().unwrap().voxels.len(), 2);
        assert_eq!(before, w.blocks);
    }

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
        t.pick(&w, IVec3::Y, false, false);
        t.pick(&w, IVec3::new(1, 1, 1), true, false);
        assert_eq!(t.picked.len(), 4);
        t.pick(&w, IVec3::new(2, 1, 2), true, true);
        assert_eq!(t.picked.len(), 7);
        t.pick(&w, IVec3::Y, true, false);
        assert_eq!(t.picked.len(), 9);
        t.pick(&w, IVec3::ZERO, false, false);
        assert_eq!(t.picked.len(), 9);
        t.pick(&w, IVec3::Y, false, true);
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

impl From<aether_voxels::harbor::Layout> for Tree {
    fn from(layout: aether_voxels::harbor::Layout) -> Self {
        let mut tree = Tree::default();
        for (parent, name, group) in layout.nodes {
            tree.add(parent, &name, group);
        }
        tree.owners = layout.owners;
        tree
    }
}

#[test]
fn select_toggle_and_box_include_whole_machine() {
    use aether_sandbox::machines::Kind;
    let mut t = Tree::new("Test", "Hull");
    let mut w = VoxelWorld::single(IVec3::NEG_Y, BlockKind::WoodenPlank.into());
    w.blocks
        .extend(Kind::Helm.footprint(IVec3::ZERO, IVec3::NEG_Z));
    t.pick(&w, IVec3::Y, false, false);
    assert_eq!(t.picked.len(), w.blocks.len() - 1);
    t.pick(&w, IVec3::ZERO, false, true);
    assert!(t.picked.is_empty());
    t.pick(&w, IVec3::NEG_Y, false, false);
    t.pick(&w, IVec3::ZERO, true, false);
    assert_eq!(t.picked.len(), w.blocks.len());
}
