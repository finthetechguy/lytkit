//! Several layouts on one screen, some of them attached to panes of others.
//!
//! An attached layout is drawn as the last child of its anchor pane. It takes the pane's matrix, alpha and
//! visibility, and its root passes its alpha down. The layout it is attached to updates and draws it, so
//! updating or drawing it by itself does nothing.

use alloc::rc::Rc;
use alloc::string::ToString;
use alloc::vec::Vec;

use crate::animation::{AnimationId, Binding};
use crate::math::Mtx34;
use crate::{Error, Layout, Resources};

/// Refers to a layout of one [`Stage`], and to nothing once that layout is removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayoutId(u32);

impl LayoutId {
    /// The number behind the handle, for other languages. Numbers count up from zero.
    pub const fn to_raw(self) -> u32 {
        self.0
    }

    /// The handle for a number from [`LayoutId::to_raw`].
    pub const fn from_raw(raw: u32) -> LayoutId {
        LayoutId(raw)
    }
}

#[derive(Debug)]
struct Slot {
    id: LayoutId,
    layout: Layout,
    resources: Rc<Resources>,
    // The parent layout and the index of the anchor pane in it.
    parent: Option<(LayoutId, usize)>,
    attached: Vec<LayoutId>,
}

/// Owns layouts, the resources they come from, and how they are attached to each other.
#[derive(Debug, Default)]
pub struct Stage {
    slots: Vec<Slot>,
    next: u32,
}

impl Stage {
    /// An empty stage.
    pub fn new() -> Stage {
        Stage::default()
    }

    /// Loads a BCLYT or BFLYT layout from `resources` and adds it.
    pub fn create(&mut self, resources: &Rc<Resources>, name: &str) -> Result<LayoutId, Error> {
        let layout = Layout::create(resources, name)?;
        Ok(self.add(layout, resources.clone()))
    }

    /// Adds a layout whose textures, fonts and animations come from `resources`.
    pub fn add(&mut self, layout: Layout, resources: Rc<Resources>) -> LayoutId {
        let id = LayoutId(self.next);
        self.next += 1;
        self.slots.push(Slot {
            id,
            layout,
            resources,
            parent: None,
            attached: Vec::new(),
        });
        id
    }

    /// Takes a layout out. Layouts attached to it are detached and stay.
    pub fn remove(&mut self, id: LayoutId) -> Option<Layout> {
        self.detach(id);
        for child in self.attached(id).to_vec() {
            self.detach(child);
        }
        let at = self.slots.iter().position(|s| s.id == id)?;
        Some(self.slots.remove(at).layout)
    }

    /// Every layout, in the order they were added.
    pub fn ids(&self) -> impl Iterator<Item = LayoutId> + '_ {
        self.slots.iter().map(|s| s.id)
    }

    /// A layout, or `None` once it is removed.
    pub fn layout(&self, id: LayoutId) -> Option<&Layout> {
        self.slot(id).map(|s| &s.layout)
    }

    /// A layout for changing.
    pub fn layout_mut(&mut self, id: LayoutId) -> Option<&mut Layout> {
        self.slot_mut(id).map(|s| &mut s.layout)
    }

    /// The resources a layout was added with.
    pub fn resources(&self, id: LayoutId) -> Option<&Rc<Resources>> {
        self.slot(id).map(|s| &s.resources)
    }

    /// Loads a BCLAN or BFLAN animation from the layout's resources and binds it to the layout.
    pub fn create_animation(
        &mut self,
        id: LayoutId,
        name: &str,
        binding: &Binding,
    ) -> Result<AnimationId, Error> {
        let slot = self.slot_mut(id).ok_or(Error::NoLayout)?;
        slot.layout.create_animation(&slot.resources, name, binding)
    }

    /// Places `child` on the pane called `pane` of `parent`, after detaching it from where it was.
    pub fn attach_to(
        &mut self,
        child: LayoutId,
        parent: LayoutId,
        pane: &str,
    ) -> Result<(), Error> {
        if self.slot(child).is_none() {
            return Err(Error::NoLayout);
        }
        let anchor = self
            .layout(parent)
            .ok_or(Error::NoLayout)?
            .pane_index(pane)
            .ok_or_else(|| Error::NoPane(pane.to_string()))?;
        let mut at = Some(parent);
        while let Some(id) = at {
            if id == child {
                return Err(Error::AttachLoop);
            }
            at = self.parent(id);
        }
        self.detach(child);
        if let Some(slot) = self.slot_mut(child) {
            slot.parent = Some((parent, anchor));
            if let Some(root) = slot.layout.panes_mut().first_mut() {
                root.influences_alpha = true;
            }
        }
        if let Some(slot) = self.slot_mut(parent) {
            slot.attached.push(child);
        }
        Ok(())
    }

    /// Makes an attached layout stand by itself again. Returns false if it was not attached.
    pub fn detach(&mut self, id: LayoutId) -> bool {
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        let Some((parent, _)) = slot.parent.take() else {
            return false;
        };
        let influences = slot
            .layout
            .resource()
            .root_pane()
            .is_some_and(|r| r.pane.influences_alpha());
        if let Some(root) = slot.layout.panes_mut().first_mut() {
            root.influences_alpha = influences;
        }
        if let Some(slot) = self.slot_mut(parent) {
            slot.attached.retain(|&c| c != id);
        }
        true
    }

    /// The layout that `id` is attached to.
    pub fn parent(&self, id: LayoutId) -> Option<LayoutId> {
        self.slot(id)?.parent.map(|(parent, _)| parent)
    }

    /// Index of the pane that `id` is attached to, in its parent's [`Layout::panes`].
    pub fn anchor(&self, id: LayoutId) -> Option<usize> {
        self.slot(id)?.parent.map(|(_, pane)| pane)
    }

    /// The layouts attached to panes of `id`, in the order they were attached.
    pub fn attached(&self, id: LayoutId) -> &[LayoutId] {
        self.slot(id).map_or(&[], |s| &s.attached)
    }

    /// The layout at the top of the attachments above `id`, or `id` if it is not attached.
    pub fn top(&self, id: LayoutId) -> LayoutId {
        let mut at = id;
        while let Some(parent) = self.parent(at) {
            at = parent;
        }
        at
    }

    /// Updates the animations of a layout, then those of the layouts attached to it, as
    /// [`Layout::update`] does. Returns the one-shot animations that ended. Does nothing for an attached
    /// layout.
    pub fn update(&mut self, id: LayoutId, frames: f32) -> Vec<(LayoutId, AnimationId)> {
        let mut finished = Vec::new();
        if self.parent(id).is_none() {
            self.update_tree(id, frames, &mut finished);
        }
        finished
    }

    /// Updates every layout once. Returns the one-shot animations that ended.
    pub fn update_all(&mut self, frames: f32) -> Vec<(LayoutId, AnimationId)> {
        let mut finished = Vec::new();
        for id in self.ids().collect::<Vec<_>>() {
            finished.extend(self.update(id, frames));
        }
        finished
    }

    fn update_tree(&mut self, id: LayoutId, frames: f32, out: &mut Vec<(LayoutId, AnimationId)>) {
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        out.extend(slot.layout.update(frames).into_iter().map(|a| (id, a)));
        for child in self.attached(id).to_vec() {
            self.update_tree(child, frames, out);
        }
    }

    /// Works out the matrices and alpha of a layout and of the layouts attached to it. An attached layout
    /// starts from its anchor pane as last worked out.
    pub fn calculate(&mut self, id: LayoutId) {
        let start = self.slot(id).and_then(|s| s.parent);
        let (matrix, alpha, influences) = start
            .and_then(|(parent, pane)| self.layout(parent)?.panes().get(pane))
            .map_or((Mtx34::IDENTITY, 1.0, false), |p| {
                (*p.global_matrix(), p.global_alpha(), p.influences_alpha)
            });
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        slot.layout.calculate_from(&matrix, alpha, influences);
        for child in self.attached(id).to_vec() {
            self.calculate(child);
        }
    }

    /// Works out the matrices and alpha of every layout.
    pub fn calculate_all(&mut self) {
        for id in self.ids().collect::<Vec<_>>() {
            if self.parent(id).is_none() {
                self.calculate(id);
            }
        }
    }

    /// True if the pane, its parents, and the panes its layout is attached to are all visible.
    pub fn is_visible_in_tree(&self, id: LayoutId, pane: usize) -> bool {
        let mut at = Some((id, pane));
        while let Some((id, pane)) = at {
            let Some(slot) = self.slot(id) else {
                return false;
            };
            if !slot.layout.is_visible_in_tree(pane) {
                return false;
            }
            at = slot.parent;
        }
        true
    }

    /// The visible panes of a layout and of the layouts attached to it, first drawn first. Empty for an
    /// attached layout.
    pub fn draw_order(&self, id: LayoutId) -> Vec<(LayoutId, usize)> {
        let mut out = Vec::new();
        if self.parent(id).is_none() {
            self.add_drawn(id, 0, &mut out);
        }
        out
    }

    fn add_drawn(&self, id: LayoutId, pane: usize, out: &mut Vec<(LayoutId, usize)>) {
        let Some(slot) = self.slot(id) else {
            return;
        };
        let Some(state) = slot.layout.panes().get(pane).filter(|p| p.visible) else {
            return;
        };
        out.push((id, pane));
        for &child in state.children() {
            self.add_drawn(id, child, out);
        }
        for &child in &slot.attached {
            if self.anchor(child) == Some(pane) {
                self.add_drawn(child, 0, out);
            }
        }
    }

    fn slot(&self, id: LayoutId) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }

    fn slot_mut(&mut self, id: LayoutId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DarcAccessor, PlayMode};
    use lytkit_format::{Vec2, Vec3};
    use lytkit_testkit::fixtures;

    fn stage(count: usize) -> (Stage, Vec<LayoutId>) {
        let files = fixtures::all();
        let (_, data) = files.iter().find(|(n, _)| n == "archive_LZ.bin").unwrap();
        let res = Rc::new(Resources::new(DarcAccessor::read(data).unwrap()));
        let mut stage = Stage::new();
        let ids = (0..count)
            .map(|_| {
                let id = stage.create(&res, "layout").unwrap();
                // Turning every pane upright keeps the expected positions simple.
                for pane in stage.layout_mut(id).unwrap().panes_mut() {
                    pane.rotate = Vec3::default();
                }
                id
            })
            .collect();
        (stage, ids)
    }

    fn position(stage: &Stage, id: LayoutId, pane: &str) -> Vec2 {
        let pane = stage.layout(id).unwrap().find_pane(pane).unwrap();
        pane.global_matrix().transform_2d(Vec2::default())
    }

    #[test]
    fn follows_the_anchor() {
        let (mut stage, ids) = stage(2);
        let (page, button) = (ids[0], ids[1]);
        stage.attach_to(button, page, "W_Window").unwrap();
        assert_eq!(stage.parent(button), Some(page));
        assert_eq!(stage.attached(page), [button]);
        assert_eq!(stage.top(button), page);
        stage
            .layout_mut(button)
            .unwrap()
            .set_offset(Vec2::new(3.0, 4.0));
        let window = stage.layout_mut(page).unwrap();
        window.find_pane_mut("W_Window").unwrap().alpha = 51;
        window.find_pane_mut("W_Window").unwrap().influences_alpha = true;
        stage.calculate_all();
        // The window sits at (100, 20), and the attached root at (0, 10) from there, plus the offset.
        assert_eq!(position(&stage, page, "W_Window"), Vec2::new(100.0, 20.0));
        assert_eq!(position(&stage, button, "RootPane"), Vec2::new(103.0, 34.0));
        let layout = stage.layout(button).unwrap();
        assert_eq!(layout.root().unwrap().global_alpha(), 51.0 / 255.0);
        assert_eq!(
            layout.find_pane("T_Text").unwrap().global_alpha(),
            51.0 / 255.0
        );

        assert!(stage.detach(button));
        assert!(!stage.detach(button));
        stage.calculate(button);
        assert_eq!(position(&stage, button, "RootPane"), Vec2::new(3.0, 14.0));
        let root = stage.layout(button).unwrap().root().unwrap();
        assert!(!root.influences_alpha);
        assert_eq!(root.global_alpha(), 1.0);
    }

    #[test]
    fn visibility_and_draw_order() {
        let (mut stage, ids) = stage(3);
        stage.attach_to(ids[1], ids[0], "P_Picture").unwrap();
        stage.attach_to(ids[2], ids[1], "RootPane").unwrap();
        let order = stage.draw_order(ids[0]);
        let mut want = alloc::vec![(ids[0], 0), (ids[0], 1), (ids[0], 2)];
        want.extend((0..6).map(|p| (ids[1], p)));
        want.extend((0..6).map(|p| (ids[2], p)));
        want.extend((3..6).map(|p| (ids[0], p)));
        assert_eq!(order, want);
        assert!(stage.draw_order(ids[1]).is_empty(), "its parent draws it");

        assert!(stage.is_visible_in_tree(ids[2], 2));
        let page = stage.layout_mut(ids[0]).unwrap();
        page.find_pane_mut("P_Picture").unwrap().visible = false;
        assert!(!stage.is_visible_in_tree(ids[2], 2));
        assert!(stage.draw_order(ids[0]).iter().all(|(id, _)| *id == ids[0]));
    }

    #[test]
    fn the_parent_updates_attached_layouts() {
        let (mut stage, ids) = stage(2);
        let anim = stage
            .create_animation(ids[1], "animation", &Binding::default())
            .unwrap();
        let player = |s: &mut Stage| {
            let layout = s.layout_mut(ids[1]).unwrap();
            layout
                .animation_mut(anim)
                .unwrap()
                .play_mode(PlayMode::Once);
        };
        let frame = |s: &Stage| s.layout(ids[1]).unwrap().animation(anim).unwrap().frame();
        player(&mut stage);
        stage.attach_to(ids[1], ids[0], "N_Part").unwrap();
        assert!(stage.update(ids[1], 1.0).is_empty());
        assert_eq!(frame(&stage), 0.0);
        stage.update(ids[0], 1.0);
        assert_eq!(frame(&stage), 1.0);
        stage.update_all(1.0);
        assert_eq!(frame(&stage), 2.0);
        let ended = (0..40).find_map(|_| stage.update_all(1.0).pop());
        assert_eq!(ended, Some((ids[1], anim)));
    }

    #[test]
    fn refuses_bad_attachments() {
        let (mut stage, ids) = stage(3);
        assert_eq!(
            stage.attach_to(ids[1], ids[0], "nope"),
            Err(Error::NoPane("nope".into()))
        );
        stage.attach_to(ids[1], ids[0], "RootPane").unwrap();
        stage.attach_to(ids[2], ids[1], "RootPane").unwrap();
        for child in [ids[0], ids[1], ids[2]] {
            assert_eq!(
                stage.attach_to(child, ids[2], "RootPane"),
                Err(Error::AttachLoop)
            );
        }
        // Attaching again moves the layout.
        stage.attach_to(ids[2], ids[0], "T_Text").unwrap();
        assert!(stage.attached(ids[1]).is_empty());
        assert_eq!(stage.anchor(ids[2]), Some(3));

        assert!(stage.remove(ids[0]).is_some());
        assert!(stage.remove(ids[0]).is_none());
        assert_eq!(stage.parent(ids[1]), None);
        assert_eq!(stage.ids().collect::<Vec<_>>(), [ids[1], ids[2]]);
        assert_eq!(
            stage.attach_to(ids[1], ids[0], "RootPane"),
            Err(Error::NoLayout)
        );
    }
}
