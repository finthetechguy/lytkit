//! Binding an animation to a layout's panes, and playing it.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use lytkit_format::animation::{AnimInfo, AnimTarget};

use crate::Error;
use crate::animation::target::{apply_material, apply_pane};
use crate::layout::Pane;
use crate::material::Material;

/// How an animation steps through its frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    /// Plays frames 0 to size − 1 once, then stops.
    Once,
    /// Plays frames size − 1 to 0 once, then stops.
    OnceReverse,
    /// Plays forwards and wraps at the frame size.
    Loop,
    /// Plays backwards and wraps at the frame size.
    LoopReverse,
    /// Plays forwards to size − 1, then backwards to 0, and so on.
    PingPong,
}

/// Which panes an animation drives.
///
/// Only the panes a bound group lists animate, with their own materials, even when the file has tracks for
/// other panes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Binding {
    /// Groups to bind. Empty means the first group the animation names that the layout has, or the whole
    /// layout if the animation names none.
    pub groups: Vec<String>,
    /// Every pane and material, ignoring groups.
    pub whole_layout: bool,
    /// Also bind the descendants of the group panes.
    pub descendants: bool,
}

impl Binding {
    /// One group, its listed panes only.
    pub fn group(name: &str) -> Binding {
        Binding {
            groups: alloc::vec![name.to_string()],
            ..Binding::default()
        }
    }

    /// One group with the descendants of its panes.
    pub fn group_with_descendants(name: &str) -> Binding {
        Binding {
            descendants: true,
            ..Binding::group(name)
        }
    }

    /// Every pane and material.
    pub fn whole_layout() -> Binding {
        Binding {
            whole_layout: true,
            ..Binding::default()
        }
    }
}

/// Refers to an animation of one layout, and to nothing once that animation is destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnimationId(pub(crate) u32);

impl AnimationId {
    /// The number behind the handle, for other languages. Numbers count up from zero.
    pub const fn to_raw(self) -> u32 {
        self.0
    }

    /// The handle for a number from [`AnimationId::to_raw`].
    pub const fn from_raw(raw: u32) -> AnimationId {
        AnimationId(raw)
    }
}

/// An animation bound to a layout. The layout owns it and plays it in [`crate::Layout::update`].
///
/// Values it applied stay after it stops.
#[derive(Debug, Clone)]
pub struct Animation {
    id: AnimationId,
    resource: Arc<lytkit_format::Animation>,
    name: String,
    groups: Vec<String>,
    panes: Vec<usize>,
    materials: Vec<usize>,
    pane_targets: Vec<(usize, usize)>,
    material_targets: Vec<(usize, usize)>,
    textures: Vec<Option<usize>>,
    mode: PlayMode,
    frame: f32,
    min_frame: f32,
    max_frame: f32,
    speed: f32,
    playing: bool,
    finished: bool,
    reverse: bool,
    pose_dirty: bool,
}

/// The parts of a layout an animation binds to.
pub(crate) struct Target<'a> {
    pub(crate) resource: &'a lytkit_format::Layout,
    pub(crate) panes: &'a [Pane],
    pub(crate) materials: &'a [Material],
}

impl Animation {
    /// Binds an animation file to a layout. `textures` gives a layout texture index for each name in the
    /// animation's texture list, or `None` where the texture is missing.
    pub(crate) fn bind(
        id: AnimationId,
        resource: Arc<lytkit_format::Animation>,
        name: &str,
        binding: &Binding,
        layout: Target<'_>,
        textures: Vec<Option<usize>>,
    ) -> Result<Animation, Error> {
        let mut groups = binding.groups.clone();
        let mut whole = binding.whole_layout;
        if !whole && groups.is_empty() {
            let named = resource
                .tag()
                .map(|t| t.groups.as_slice())
                .unwrap_or_default();
            match named
                .iter()
                .find(|g| layout.resource.group(&g.name.to_str()).is_some())
            {
                Some(g) => groups.push(g.name.to_str().to_string()),
                None if named.is_empty() => whole = true,
                None => return Err(Error::NoGroup(name.to_string())),
            }
        }

        let mut panes = Vec::new();
        if whole {
            panes.extend(0..layout.panes.len());
            groups.clear();
        } else {
            for group in &groups {
                let g = layout
                    .resource
                    .group(group)
                    .ok_or_else(|| Error::NoGroup(group.clone()))?;
                for pane in &g.panes {
                    let Some(i) = layout.panes.iter().position(|p| p.name() == pane.to_str())
                    else {
                        continue;
                    };
                    if binding.descendants {
                        add_subtree(layout.panes, i, &mut panes);
                    } else if !panes.contains(&i) {
                        panes.push(i);
                    }
                }
            }
        }

        let mut materials = Vec::new();
        for &p in &panes {
            let pane = &layout.panes[p];
            // A window's frames have their own materials.
            for m in pane
                .material()
                .into_iter()
                .chain(pane.frame_materials().iter().copied())
            {
                if !materials.contains(&m) {
                    materials.push(m);
                }
            }
        }

        let mut pane_targets = Vec::new();
        let mut material_targets = Vec::new();
        let entries = resource
            .info()
            .map(|i| i.entries.as_slice())
            .unwrap_or_default();
        for (e, entry) in entries.iter().enumerate() {
            let entry_name = entry.name.to_str();
            if entry.target == AnimTarget::Material {
                for &m in &materials {
                    if layout.materials[m].name() == entry_name {
                        material_targets.push((m, e));
                    }
                }
            } else {
                for &p in &panes {
                    if layout.panes[p].name() == entry_name {
                        pane_targets.push((p, e));
                    }
                }
            }
        }

        let mut anim = Animation {
            id,
            name: name.to_string(),
            groups,
            panes,
            materials,
            pane_targets,
            material_targets,
            textures,
            mode: PlayMode::Once,
            frame: 0.0,
            min_frame: 0.0,
            max_frame: 0.0,
            speed: 1.0,
            playing: false,
            finished: false,
            reverse: false,
            pose_dirty: false,
            resource,
        };
        anim.set_range(anim.default_mode());
        Ok(anim)
    }

    /// Its handle in the layout that owns it.
    pub fn id(&self) -> AnimationId {
        self.id
    }

    /// The name it was made with, without the extension.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The parsed animation.
    pub fn resource(&self) -> &Arc<lytkit_format::Animation> {
        &self.resource
    }

    /// The groups it is bound to; empty when bound to the whole layout.
    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    /// Indices of the panes it drives.
    pub fn panes(&self) -> &[usize] {
        &self.panes
    }

    /// Indices of the materials it drives.
    pub fn materials(&self) -> &[usize] {
        &self.materials
    }

    /// Number of frames in the file.
    pub fn frame_size(&self) -> u16 {
        self.resource.info().map_or(0, |i| i.frame_size)
    }

    /// The mode the file asks for: [`PlayMode::Loop`] if it loops, otherwise [`PlayMode::Once`].
    pub fn default_mode(&self) -> PlayMode {
        if self.resource.info().is_some_and(AnimInfo::is_loop) {
            PlayMode::Loop
        } else {
            PlayMode::Once
        }
    }

    /// Plays from the start, in the mode the file asks for.
    pub fn play(&mut self) {
        self.play_mode(self.default_mode());
    }

    /// Plays from the start, or from the end for [`PlayMode::OnceReverse`].
    pub fn play_mode(&mut self, mode: PlayMode) {
        self.set_range(mode);
        self.frame = if mode == PlayMode::OnceReverse {
            self.max_frame
        } else {
            self.min_frame
        };
        self.finished = false;
        self.reverse = false;
        self.playing = true;
    }

    /// Stops moving; the current pose stays.
    pub fn stop(&mut self) {
        self.playing = false;
    }

    /// True while playing.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The current play mode.
    pub fn mode(&self) -> PlayMode {
        self.mode
    }

    /// The current frame.
    pub fn frame(&self) -> f32 {
        self.frame
    }

    /// Moves to `frame`. The next update applies it, even while stopped.
    pub fn set_frame(&mut self, frame: f32) {
        self.frame = frame;
        self.finished = false;
        self.pose_dirty = true;
    }

    /// The first frame of the play range.
    pub fn min_frame(&self) -> f32 {
        self.min_frame
    }

    /// The last frame of the play range: size − 1 for one-shot modes, size for loops.
    pub fn max_frame(&self) -> f32 {
        self.max_frame
    }

    /// Frames moved per update frame.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Sets the frames moved per update frame.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    /// Writes the pose at the current frame into the bound panes and materials.
    pub(crate) fn apply(&self, panes: &mut [Pane], materials: &mut [Material]) {
        let Some(info) = self.resource.info() else {
            return;
        };
        for &(p, e) in &self.pane_targets {
            apply_pane(&mut panes[p], &info.entries[e], self.frame);
        }
        for &(m, e) in &self.material_targets {
            apply_material(
                &mut materials[m],
                &info.entries[e],
                self.frame,
                &self.textures,
            );
        }
    }

    /// Applies the current frame if needed, then moves on. Returns true when a one-shot play has just
    /// ended.
    pub(crate) fn update(
        &mut self,
        frames: f32,
        panes: &mut [Pane],
        materials: &mut [Material],
    ) -> bool {
        if !self.playing {
            if self.pose_dirty {
                self.apply(panes, materials);
            }
            self.pose_dirty = false;
            return false;
        }
        self.apply(panes, materials);
        self.pose_dirty = false;
        if self.finished {
            self.playing = false;
            return true;
        }
        self.advance(frames * self.speed);
        false
    }

    fn set_range(&mut self, mode: PlayMode) {
        let size = f32::from(self.frame_size());
        self.mode = mode;
        self.min_frame = 0.0;
        self.max_frame = if matches!(mode, PlayMode::Loop | PlayMode::LoopReverse) {
            size
        } else {
            (size - 1.0).max(0.0)
        };
    }

    fn advance(&mut self, step: f32) {
        let (min, max) = (self.min_frame, self.max_frame);
        match self.mode {
            PlayMode::Once => {
                self.frame += step;
                if self.frame >= max {
                    self.frame = max;
                    self.finished = true;
                }
            }
            PlayMode::OnceReverse => {
                self.frame -= step;
                if self.frame <= min {
                    self.frame = min;
                    self.finished = true;
                }
            }
            PlayMode::Loop => {
                self.frame = wrap_down(self.frame + step, min, max);
            }
            PlayMode::LoopReverse => {
                self.frame = wrap_up(self.frame - step, min, max);
            }
            PlayMode::PingPong => {
                if self.reverse {
                    self.frame -= step;
                    if self.frame <= min {
                        self.frame = min;
                        self.reverse = false;
                    }
                } else {
                    self.frame += step;
                    if self.frame >= max {
                        self.frame = max;
                        self.reverse = true;
                    }
                }
            }
        }
    }
}

/// Most spans taken off one at a time, which keeps the rounding of ordinary steps.
const NEAR_SPANS: f32 = 64.0;

/// Takes whole ranges off `frame` until it is below `max`.
fn wrap_down(mut frame: f32, min: f32, max: f32) -> f32 {
    let span = max - min;
    if span <= 0.0 || !frame.is_finite() {
        return min;
    }
    if frame - max > span * NEAR_SPANS {
        frame = min + libm::fmodf(frame - min, span);
    }
    while frame >= max {
        frame -= span;
    }
    frame
}

/// Adds whole ranges to `frame` until it is above `min`.
fn wrap_up(mut frame: f32, min: f32, max: f32) -> f32 {
    let span = max - min;
    if span <= 0.0 || !frame.is_finite() {
        return max;
    }
    if min - frame > span * NEAR_SPANS {
        frame = max - libm::fmodf(max - frame, span);
    }
    while frame <= min {
        frame += span;
    }
    frame
}

fn add_subtree(panes: &[Pane], index: usize, out: &mut Vec<usize>) {
    if out.contains(&index) {
        return;
    }
    out.push(index);
    for &child in panes[index].children() {
        add_subtree(panes, child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layout;
    use lytkit_format::animation::AnimBlock;
    use lytkit_testkit::fixtures;

    fn layout() -> Layout {
        Layout::new(Arc::new(fixtures::layout()), "layout")
    }

    fn file() -> Arc<lytkit_format::Animation> {
        Arc::new(fixtures::animation())
    }

    fn file_with_groups(groups: &[&str]) -> Arc<lytkit_format::Animation> {
        let mut anim = fixtures::animation();
        for block in &mut anim.blocks {
            if let AnimBlock::Tag(tag) = block {
                let first = tag.groups[0];
                tag.groups = groups
                    .iter()
                    .map(|g| lytkit_format::animation::AnimGroupRef {
                        name: lytkit_format::FixedName::new(g).unwrap(),
                        ..first
                    })
                    .collect();
            }
        }
        Arc::new(anim)
    }

    fn names(lyt: &Layout, panes: &[usize]) -> Vec<String> {
        panes
            .iter()
            .map(|&p| lyt.panes()[p].name().to_string())
            .collect()
    }

    #[test]
    fn default_binding_uses_the_first_group() {
        let mut lyt = layout();
        let i = lyt
            .add_animation(file(), "show", &Binding::default())
            .unwrap();
        let anim = &lyt.animation(i).unwrap();
        assert_eq!(anim.groups(), ["G_Show"]);
        assert_eq!(names(&lyt, anim.panes()), ["P_Picture", "T_Text"]);
        let mats: Vec<&str> = anim
            .materials()
            .iter()
            .map(|&m| lyt.materials()[m].name())
            .collect();
        assert_eq!(mats, ["P_Picture", "T_Text"]);
        assert_eq!(anim.pane_targets.len(), 1);
        assert_eq!(anim.material_targets.len(), 1);
    }

    #[test]
    fn skips_missing_groups_and_fails_when_none_exist() {
        let mut lyt = layout();
        let i = lyt
            .add_animation(
                file_with_groups(&["G_Nope", "G_Window"]),
                "a",
                &Binding::default(),
            )
            .unwrap();
        assert_eq!(lyt.animation(i).unwrap().groups(), ["G_Window"]);
        assert_eq!(names(&lyt, lyt.animation(i).unwrap().panes()), ["W_Window"]);
        let err = lyt.add_animation(file_with_groups(&["G_Nope"]), "b", &Binding::default());
        assert!(matches!(err, Err(Error::NoGroup(_))));
        let none = lyt
            .add_animation(file_with_groups(&[]), "c", &Binding::default())
            .unwrap();
        assert_eq!(
            lyt.animation(none).unwrap().panes().len(),
            lyt.panes().len()
        );
        assert!(
            lyt.add_animation(file(), "d", &Binding::group("G_Nope"))
                .is_err()
        );
    }

    #[test]
    fn other_bindings() {
        let mut lyt = layout();
        let d = lyt
            .add_animation(file(), "d", &Binding::group_with_descendants("G_Show"))
            .unwrap();
        assert_eq!(
            names(&lyt, lyt.animation(d).unwrap().panes()),
            ["P_Picture", "B_Hit", "T_Text"]
        );
        let w = lyt
            .add_animation(file(), "w", &Binding::whole_layout())
            .unwrap();
        assert!(lyt.animation(w).unwrap().groups().is_empty());
        assert_eq!(lyt.animation(w).unwrap().panes().len(), lyt.panes().len());
        let win = lyt
            .add_animation(file(), "win", &Binding::group("G_Window"))
            .unwrap();
        let window = lyt.pane_index("W_Window").unwrap();
        let mut want: Vec<usize> = lyt.panes()[window].material().into_iter().collect();
        for &m in lyt.panes()[window].frame_materials() {
            if !want.contains(&m) {
                want.push(m);
            }
        }
        assert_eq!(lyt.animation(win).unwrap().materials(), want.as_slice());
    }

    fn played(mode: PlayMode, updates: usize) -> (Layout, Vec<usize>) {
        let mut lyt = layout();
        let i = lyt
            .add_animation(file(), "show", &Binding::default())
            .unwrap();
        lyt.animation_mut(i).unwrap().play_mode(mode);
        let mut ended = Vec::new();
        for n in 0..updates {
            if !lyt.update(1.0).is_empty() {
                ended.push(n);
            }
        }
        (lyt, ended)
    }

    #[test]
    fn once_stops_on_the_last_frame() {
        let (lyt, ended) = played(PlayMode::Once, 40);
        let anim = &lyt.animations()[0];
        assert_eq!(anim.max_frame(), 30.0);
        assert_eq!(ended, [30], "ends after applying frame 30");
        assert!(!anim.is_playing());
        assert_eq!(anim.frame(), 30.0);
        assert_eq!(lyt.find_pane("P_Picture").unwrap().translate.x, 100.0);
    }

    #[test]
    fn once_reverse_ends_at_zero() {
        let (lyt, ended) = played(PlayMode::OnceReverse, 40);
        assert_eq!(ended, [30]);
        assert_eq!(lyt.animations()[0].frame(), 0.0);
        assert_eq!(lyt.find_pane("P_Picture").unwrap().translate.x, -100.0);
    }

    #[test]
    fn loops_wrap_at_the_size() {
        let (lyt, ended) = played(PlayMode::Loop, 31);
        assert!(ended.is_empty());
        assert_eq!(lyt.animations()[0].max_frame(), 31.0);
        assert_eq!(lyt.animations()[0].frame(), 0.0);
        let (lyt, _) = played(PlayMode::Loop, 33);
        assert_eq!(lyt.animations()[0].frame(), 2.0);
        let (lyt, _) = played(PlayMode::LoopReverse, 1);
        assert_eq!(lyt.animations()[0].frame(), 30.0);
        let (lyt, _) = played(PlayMode::LoopReverse, 32);
        assert_eq!(lyt.animations()[0].frame(), 30.0);
    }

    #[test]
    fn ping_pong_turns_at_both_ends() {
        let (lyt, ended) = played(PlayMode::PingPong, 30);
        assert!(ended.is_empty());
        assert_eq!(lyt.animations()[0].frame(), 30.0);
        let (lyt, _) = played(PlayMode::PingPong, 35);
        assert_eq!(lyt.animations()[0].frame(), 25.0);
        let (lyt, _) = played(PlayMode::PingPong, 62);
        assert_eq!(lyt.animations()[0].frame(), 2.0);
        assert!(lyt.animations()[0].is_playing());
    }

    #[test]
    fn file_loop_flag_picks_the_mode() {
        let mut anim = fixtures::animation();
        if let Some(info) = anim.info_mut() {
            info.looped = 1;
        }
        let mut lyt = layout();
        let i = lyt
            .add_animation(Arc::new(anim), "loop", &Binding::default())
            .unwrap();
        assert_eq!(lyt.animation(i).unwrap().default_mode(), PlayMode::Loop);
        lyt.animation_mut(i).unwrap().play();
        assert_eq!(lyt.animation(i).unwrap().mode(), PlayMode::Loop);
        let j = lyt
            .add_animation(file(), "once", &Binding::default())
            .unwrap();
        assert_eq!(lyt.animation(j).unwrap().default_mode(), PlayMode::Once);
    }

    #[test]
    fn set_frame_poses_while_stopped_and_the_pose_stays() {
        let mut lyt = layout();
        let i = lyt
            .add_animation(file(), "show", &Binding::default())
            .unwrap();
        lyt.update(1.0);
        let start = lyt.find_pane("P_Picture").unwrap().translate.x;
        assert_ne!(start, 100.0, "not playing, nothing applied");
        lyt.animation_mut(i).unwrap().set_frame(30.0);
        lyt.update(1.0);
        assert_eq!(lyt.find_pane("P_Picture").unwrap().translate.x, 100.0);
        assert_eq!(
            lyt.animation(i).unwrap().frame(),
            30.0,
            "stopped, so it does not move"
        );
        lyt.find_pane_mut("P_Picture").unwrap().translate.x = 5.0;
        lyt.update(1.0);
        assert_eq!(lyt.find_pane("P_Picture").unwrap().translate.x, 5.0);
        assert!(lyt.destroy_animation(i));
        assert!(!lyt.destroy_animation(i));
        assert!(lyt.animations().is_empty());
    }

    #[test]
    fn later_animations_win_and_speed_scales() {
        let mut lyt = layout();
        let a = lyt.add_animation(file(), "a", &Binding::default()).unwrap();
        let b = lyt.add_animation(file(), "b", &Binding::default()).unwrap();
        lyt.animation_mut(a).unwrap().set_frame(0.0);
        lyt.animation_mut(b).unwrap().set_frame(30.0);
        lyt.update(1.0);
        assert_eq!(lyt.find_pane("P_Picture").unwrap().translate.x, 100.0);
        assert_eq!(lyt.find_animation("b"), Some(b));

        lyt.animation_mut(a).unwrap().play_mode(PlayMode::Once);
        lyt.animation_mut(a).unwrap().set_speed(2.5);
        lyt.update(1.0);
        assert_eq!(lyt.animation(a).unwrap().frame(), 2.5);
    }

    #[test]
    fn texture_pattern_uses_layout_indices() {
        let mut lyt = layout();
        let i = lyt
            .add_animation(file(), "show", &Binding::default())
            .unwrap();
        lyt.animation_mut(i).unwrap().set_frame(15.0);
        lyt.update(1.0);
        let mat = lyt.find_material("P_Picture").unwrap();
        // Pattern 1 names texture_00.bclim, which is index 1 in the layout's list.
        assert_eq!(mat.textures[0], Some(1));
    }

    #[test]
    fn huge_steps_wrap_without_hanging() {
        let mut lyt = layout();
        let id = lyt
            .add_animation(file(), "animation", &Binding::default())
            .unwrap();
        for mode in [PlayMode::Loop, PlayMode::LoopReverse] {
            for step in [31.0 * 70.0 + 5.0, 1e9, f32::MAX, f32::INFINITY, f32::NAN] {
                let anim = lyt.animation_mut(id).unwrap();
                anim.play_mode(mode);
                lyt.update(step);
                let frame = lyt.animation(id).unwrap().frame();
                assert!((0.0..=31.0).contains(&frame), "{mode:?} {step}: {frame}");
            }
        }
        assert_eq!(wrap_down(31.0 * 70.0 + 5.0, 0.0, 31.0), 5.0);
        assert_eq!(wrap_up(-31.0 * 70.0 - 5.0, 0.0, 31.0), 26.0);
    }
}
