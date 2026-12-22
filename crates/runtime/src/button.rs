//! Buttons made from layouts, driven by touch and keys.
//!
//! A button is a layout with bounding panes to touch and animations named after it. A touched button takes
//! the touch, and is the only one updated until it lets go. A normal button that was decided keeps the
//! input until [`ButtonManager::reset`]. The D-pad moves a focus between buttons, and touching the screen
//! clears it.

use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use lytkit_format::Vec2;

use crate::animation::{Animation, AnimationId, Binding, PlayMode};
use crate::input::{InputState, Keys};
use crate::layout::PaneType;
use crate::stage::{LayoutId, Stage};
use crate::{Error, Layout};

/// How a button reacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Acts once when released, then waits for a reset.
    Normal,
    /// Acts again and again while held.
    Repeat,
    /// Stays checked, and unchecks the others in its radio group.
    Toggle,
}

impl ButtonKind {
    /// The kind a layout's name asks for: `R` at the start for repeat, `T` for toggle, anything else for
    /// normal.
    pub fn from_name(name: &str) -> ButtonKind {
        match name.as_bytes().first() {
            Some(b'R') => ButtonKind::Repeat,
            Some(b'T') => ButtonKind::Toggle,
            _ => ButtonKind::Normal,
        }
    }
}

/// What a button is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    /// At rest.
    Idle,
    /// Held by the touch, or by the decide key on a focused repeat button.
    Pressed,
    /// Released on the button. A normal button stays here until it is reset.
    Decided,
    /// The touch that pressed it moved off and is still held.
    SlidOff,
    /// A toggle that is chosen.
    Checked,
    /// Shown as unavailable.
    Invalid,
    /// Picked with the D-pad.
    Focused,
}

/// Something that happened to a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ButtonEvent {
    /// Touched, or the decide key went down on a focused repeat button.
    Pressed,
    /// The held touch slid back on.
    Reentered,
    /// The held touch slid off.
    SlidOff,
    /// A normal or toggle button was released or decided.
    Released,
    /// The button acts: after its decide animation, or on a repeat button's tap and each repeat.
    Clicked,
    /// Touched or decided while invalid.
    Rejected,
    /// The focus moved onto it.
    Focused,
}

/// The animations of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonAnimation {
    /// `_Select`: pressed or focused.
    Select,
    /// `_UnSelect`: let go; without it, `_Select` plays backwards.
    UnSelect,
    /// `_Decide`: released on the button.
    Decide,
    /// `_UnDecide`: reset or unchecked.
    UnDecide,
    /// `_Invalid`: made unavailable; plays backwards when available again.
    Invalid,
    /// `_Repeat`: held long enough to repeat.
    Repeat,
}

impl ButtonAnimation {
    // In the order they are bound, so a later one wins where two drive the same pane.
    const ALL: [ButtonAnimation; 6] = [
        ButtonAnimation::Select,
        ButtonAnimation::Decide,
        ButtonAnimation::UnSelect,
        ButtonAnimation::UnDecide,
        ButtonAnimation::Invalid,
        ButtonAnimation::Repeat,
    ];

    /// What the animation's name ends with.
    pub fn suffix(self) -> &'static str {
        match self {
            ButtonAnimation::Select => "_Select",
            ButtonAnimation::UnSelect => "_UnSelect",
            ButtonAnimation::Decide => "_Decide",
            ButtonAnimation::UnDecide => "_UnDecide",
            ButtonAnimation::Invalid => "_Invalid",
            ButtonAnimation::Repeat => "_Repeat",
        }
    }
}

/// A way the focus can move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// Refers to a button of one [`ButtonManager`], and to nothing once that button is removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ButtonId(u32);

impl ButtonId {
    /// The number behind the handle, for other languages. Numbers count up from zero.
    pub const fn to_raw(self) -> u32 {
        self.0
    }

    /// The handle for a number from [`ButtonId::to_raw`].
    pub const fn from_raw(raw: u32) -> ButtonId {
        ButtonId(raw)
    }
}

/// The keys that move the focus and decide. Each may hold several keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonKeys {
    /// Decides the focused button.
    pub decide: Keys,
    /// Moves the focus up.
    pub up: Keys,
    /// Moves the focus down.
    pub down: Keys,
    /// Moves the focus left.
    pub left: Keys,
    /// Moves the focus right.
    pub right: Keys,
}

impl Default for ButtonKeys {
    /// A decides, and the D-pad and Circle Pad move.
    fn default() -> ButtonKeys {
        ButtonKeys {
            decide: Keys::A,
            up: Keys::DPAD_UP | Keys::CIRCLE_UP,
            down: Keys::DPAD_DOWN | Keys::CIRCLE_DOWN,
            left: Keys::DPAD_LEFT | Keys::CIRCLE_LEFT,
            right: Keys::DPAD_RIGHT | Keys::CIRCLE_RIGHT,
        }
    }
}

/// The group whose bounding panes are touched.
const HIT_GROUP: &str = "Group_00";

/// Moves shorter than this many pixels are smoothed.
const JITTER: f32 = 1.5;

/// The touch and decide key as the buttons see them.
#[derive(Debug, Clone, Copy, Default)]
struct Frame {
    touch_down: bool,
    touch_held: bool,
    touch_up: bool,
    point: Vec2,
    decide_held: bool,
}

/// One button of a [`ButtonManager`].
#[derive(Debug, Clone)]
pub struct Button {
    id: ButtonId,
    layout: LayoutId,
    name: String,
    kind: ButtonKind,
    state: ButtonState,
    animations: [Option<AnimationId>; 6],
    neighbors: [Option<ButtonId>; 4],
    hit_panes: Vec<usize>,
    enabled: bool,
    captured: bool,
    key_press: bool,
    clicked: bool,
    quiet_check: bool,
    restoring: bool,
    radio_group: u32,
    repeat_delay: u32,
    repeat_interval: u32,
    repeat_count: u32,
}

impl Button {
    /// Its handle in the manager that owns it.
    pub fn id(&self) -> ButtonId {
        self.id
    }

    /// The layout it is made from.
    pub fn layout(&self) -> LayoutId {
        self.layout
    }

    /// The name of its layout.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How it reacts.
    pub fn kind(&self) -> ButtonKind {
        self.kind
    }

    /// What it is doing.
    pub fn state(&self) -> ButtonState {
        self.state
    }

    /// True for a toggle that is chosen.
    pub fn is_checked(&self) -> bool {
        self.state == ButtonState::Checked
    }

    /// True while it is unavailable, up to the end of the animation that makes it available again.
    pub fn is_invalid(&self) -> bool {
        self.state == ButtonState::Invalid
    }

    /// False if it ignores input.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// One of its animations, in its layout.
    pub fn animation(&self, which: ButtonAnimation) -> Option<AnimationId> {
        self.animations[which as usize]
    }

    /// Replaces one of its animations with another one of its layout.
    pub fn set_animation(&mut self, which: ButtonAnimation, animation: Option<AnimationId>) {
        self.animations[which as usize] = animation;
    }

    /// Checking a toggle unchecks the others with the same number. Zero at first.
    pub fn radio_group(&self) -> u32 {
        self.radio_group
    }

    /// Moves a toggle to another radio group.
    pub fn set_radio_group(&mut self, group: u32) {
        self.radio_group = group;
    }

    /// Sets the frames a repeat button is held before the first repeat, 20 at first, and between repeats,
    /// 5 at first. Zero counts as one.
    pub fn set_repeat_timing(&mut self, delay: u32, interval: u32) {
        self.repeat_delay = delay.max(1);
        self.repeat_interval = interval.max(1);
    }

    /// Where the focus goes from here, if it was set.
    pub fn neighbor(&self, direction: Direction) -> Option<ButtonId> {
        self.neighbors[direction as usize]
    }

    /// Sets where the focus goes from here. Without one, it goes to the nearest button that way.
    pub fn set_neighbor(&mut self, direction: Direction, button: Option<ButtonId>) {
        self.neighbors[direction as usize] = button;
    }

    /// True if a point (Y up, from the screen centre) is on one of its visible hit panes, with the matrices
    /// from the last [`Stage::calculate`].
    pub fn hit_test(&self, stage: &Stage, point: Vec2) -> bool {
        self.visible_hit_panes(stage).any(|p| p.hit_test(point))
    }

    fn visible_hit_panes<'a>(
        &'a self,
        stage: &'a Stage,
    ) -> impl Iterator<Item = &'a crate::Pane> + 'a {
        self.hit_panes
            .iter()
            .filter(|&&p| stage.is_visible_in_tree(self.layout, p))
            .filter_map(|&p| stage.layout(self.layout)?.panes().get(p))
    }

    /// The centre of the first visible hit pane, or the root's origin for a button without hit panes.
    fn center(&self, stage: &Stage) -> Option<Vec2> {
        if self.hit_panes.is_empty() {
            let root = stage.layout(self.layout)?.root()?;
            return stage
                .is_visible_in_tree(self.layout, 0)
                .then(|| root.global_matrix().transform_2d(Vec2::default()));
        }
        let pane = self.visible_hit_panes(stage).next()?;
        let tl = pane.top_left();
        let middle = Vec2::new(tl.x + pane.size.x / 2.0, tl.y - pane.size.y / 2.0);
        Some(pane.global_matrix().transform_2d(middle))
    }

    fn player<'a>(
        &self,
        stage: &'a mut Stage,
        which: ButtonAnimation,
    ) -> Option<&'a mut Animation> {
        let id = self.animation(which)?;
        stage.layout_mut(self.layout)?.animation_mut(id)
    }

    fn has(&self, stage: &Stage, which: ButtonAnimation) -> bool {
        self.animation(which).is_some_and(|id| {
            stage
                .layout(self.layout)
                .and_then(|l| l.animation(id))
                .is_some()
        })
    }

    fn play(&self, stage: &mut Stage, which: ButtonAnimation, mode: PlayMode) {
        if let Some(anim) = self.player(stage, which) {
            anim.play_mode(mode);
        }
    }

    fn stop(&self, stage: &mut Stage, which: ButtonAnimation) {
        if let Some(anim) = self.player(stage, which) {
            anim.stop();
        }
    }

    fn is_playing(&self, stage: &mut Stage, which: ButtonAnimation) -> bool {
        self.player(stage, which).is_some_and(|a| a.is_playing())
    }

    fn show_first(&self, stage: &mut Stage, which: ButtonAnimation) {
        if let Some(anim) = self.player(stage, which) {
            anim.stop();
            anim.set_frame(0.0);
        }
    }

    fn show_last(&self, stage: &mut Stage, which: ButtonAnimation) {
        if let Some(anim) = self.player(stage, which) {
            anim.stop();
            anim.set_frame((f32::from(anim.frame_size()) - 1.0).max(0.0));
        }
    }

    fn play_select(&self, stage: &mut Stage) {
        self.stop(stage, ButtonAnimation::UnSelect);
        self.play(stage, ButtonAnimation::Select, PlayMode::Once);
    }

    fn play_unselect(&self, stage: &mut Stage) {
        if self.has(stage, ButtonAnimation::UnSelect) {
            self.stop(stage, ButtonAnimation::Select);
            self.play(stage, ButtonAnimation::UnSelect, PlayMode::Once);
        } else {
            self.play(stage, ButtonAnimation::Select, PlayMode::OnceReverse);
        }
    }

    /// Goes back to idle, showing the first frame of select or playing undecide.
    fn rest(&mut self, stage: &mut Stage, undecide: bool) {
        self.stop(stage, ButtonAnimation::Decide);
        if undecide && self.has(stage, ButtonAnimation::UnDecide) {
            self.play(stage, ButtonAnimation::UnDecide, PlayMode::Once);
        } else {
            self.show_first(stage, ButtonAnimation::Select);
        }
        self.quiet_check = false;
        self.captured = false;
        self.state = ButtonState::Idle;
    }

    fn reset(&mut self, stage: &mut Stage, animate: bool) {
        if self.state == ButtonState::Invalid {
            return;
        }
        let decided = matches!(self.state, ButtonState::Decided | ButtonState::Checked);
        self.stop(stage, ButtonAnimation::Repeat);
        self.rest(stage, decided && animate);
        self.key_press = false;
        self.clicked = false;
    }

    fn focus(&mut self, stage: &mut Stage) {
        if self.state == ButtonState::Idle && self.enabled {
            self.play_select(stage);
            self.state = ButtonState::Focused;
        }
    }

    fn unfocus(&mut self, stage: &mut Stage) {
        if self.state == ButtonState::Focused
            || (self.state == ButtonState::Pressed && self.key_press)
        {
            self.stop(stage, ButtonAnimation::Repeat);
            self.play_unselect(stage);
            self.key_press = false;
            self.captured = false;
            self.state = ButtonState::Idle;
        }
    }
}

/// Runs the buttons of a screen.
///
/// Call [`ButtonManager::update`] once a frame, before [`Stage::update_all`], so the animations it starts
/// play from that frame. Then read the events with [`ButtonManager::poll_event`].
#[derive(Debug, Clone)]
pub struct ButtonManager {
    /// The keys that move the focus and decide.
    pub keys: ButtonKeys,
    buttons: Vec<Button>,
    next: u32,
    events: VecDeque<(ButtonId, ButtonEvent)>,
    focus: Option<ButtonId>,
    last_focus: Option<ButtonId>,
    touch_enabled: bool,
    touching: bool,
    busy: bool,
    touch_smooth: Vec2,
    touch_point: Vec2,
}

impl Default for ButtonManager {
    fn default() -> ButtonManager {
        ButtonManager {
            keys: ButtonKeys::default(),
            buttons: Vec::new(),
            next: 0,
            events: VecDeque::new(),
            focus: None,
            last_focus: None,
            touch_enabled: true,
            touching: false,
            busy: false,
            touch_smooth: Vec2::default(),
            touch_point: Vec2::default(),
        }
    }
}

impl ButtonManager {
    /// A manager without buttons.
    pub fn new() -> ButtonManager {
        ButtonManager::default()
    }

    /// Makes a layout a button, with the kind and the animations its name asks for.
    pub fn add(&mut self, stage: &mut Stage, layout: LayoutId) -> Result<ButtonId, Error> {
        let name = stage.layout(layout).ok_or(Error::NoLayout)?.name();
        let (kind, prefix) = (ButtonKind::from_name(name), name.to_string());
        self.add_as(stage, layout, kind, &prefix)
    }

    /// Makes a layout a button of the given kind, with animations named `<prefix>_Select` and so on.
    ///
    /// Animations the layout already has are used, others are loaded, and missing ones are left out.
    pub fn add_as(
        &mut self,
        stage: &mut Stage,
        layout: LayoutId,
        kind: ButtonKind,
        prefix: &str,
    ) -> Result<ButtonId, Error> {
        let name = stage.layout(layout).ok_or(Error::NoLayout)?.name();
        let name = name.to_string();
        let mut animations = [None; 6];
        for which in ButtonAnimation::ALL {
            let file = alloc::format!("{prefix}{}", which.suffix());
            let found = stage.layout(layout).and_then(|l| l.find_animation(&file));
            animations[which as usize] = match found {
                Some(id) => Some(id),
                None => match stage.create_animation(layout, &file, &Binding::default()) {
                    Ok(id) => Some(id),
                    Err(Error::NotFound(_) | Error::NoGroup(_)) => None,
                    Err(e) => return Err(e),
                },
            };
        }
        let id = ButtonId(self.next);
        self.next += 1;
        self.buttons.push(Button {
            id,
            layout,
            name,
            kind,
            state: ButtonState::Idle,
            animations,
            neighbors: [None; 4],
            hit_panes: stage
                .layout(layout)
                .map_or(Vec::new(), |l| hit_panes(l, HIT_GROUP)),
            enabled: true,
            captured: false,
            key_press: false,
            clicked: false,
            quiet_check: false,
            restoring: false,
            radio_group: 0,
            repeat_delay: 20,
            repeat_interval: 5,
            repeat_count: 0,
        });
        Ok(id)
    }

    /// Removes a button and its waiting events. Its layout and animations stay. Returns false if it was
    /// already removed.
    pub fn remove(&mut self, id: ButtonId) -> bool {
        let Some(i) = self.index(id) else {
            return false;
        };
        self.buttons.remove(i);
        self.focus = self.focus.filter(|&f| f != id);
        self.last_focus = self.last_focus.filter(|&f| f != id);
        for slot in self.buttons.iter_mut().flat_map(|b| &mut b.neighbors) {
            *slot = slot.filter(|&n| n != id);
        }
        self.events.retain(|(b, _)| *b != id);
        true
    }

    /// Every button, in the order they were added.
    pub fn buttons(&self) -> &[Button] {
        &self.buttons
    }

    /// A button, or `None` once it is removed.
    pub fn button(&self, id: ButtonId) -> Option<&Button> {
        self.buttons.iter().find(|b| b.id == id)
    }

    /// A button for changing its settings.
    pub fn button_mut(&mut self, id: ButtonId) -> Option<&mut Button> {
        self.buttons.iter_mut().find(|b| b.id == id)
    }

    /// The first button whose layout is called `name`.
    pub fn find(&self, name: &str) -> Option<ButtonId> {
        self.buttons.iter().find(|b| b.name == name).map(|b| b.id)
    }

    /// Takes the bounding panes of a group as the area to touch, instead of those of `Group_00`. A layout
    /// without the group uses all of its bounding panes.
    pub fn set_hit_group(&mut self, stage: &Stage, id: ButtonId, group: &str) {
        if let Some(b) = self.button_mut(id) {
            b.hit_panes = stage
                .layout(b.layout)
                .map_or(Vec::new(), |l| hit_panes(l, group));
        }
    }

    /// Makes a button take input or ignore it. A disabled button keeps its state.
    pub fn set_enabled(&mut self, id: ButtonId, enabled: bool) {
        if let Some(b) = self.button_mut(id) {
            b.enabled = enabled;
            b.captured = enabled && (b.captured || b.state == ButtonState::Decided);
        }
    }

    /// Shows a button as unavailable, or as available again. A checked toggle stays as it is.
    pub fn set_invalid(&mut self, stage: &mut Stage, id: ButtonId, invalid: bool, animate: bool) {
        let Some(b) = self.button_mut(id) else {
            return;
        };
        if b.state == ButtonState::Checked || invalid == b.is_invalid() {
            return;
        }
        b.restoring = false;
        b.captured = false;
        b.key_press = false;
        let animated = animate && b.has(stage, ButtonAnimation::Invalid);
        if invalid {
            b.stop(stage, ButtonAnimation::Decide);
            b.show_last(stage, ButtonAnimation::Repeat);
            b.show_first(stage, ButtonAnimation::Select);
            if animated {
                b.play(stage, ButtonAnimation::Invalid, PlayMode::Once);
            } else {
                b.show_last(stage, ButtonAnimation::Invalid);
            }
            b.state = ButtonState::Invalid;
        } else if animated {
            b.play(stage, ButtonAnimation::Invalid, PlayMode::OnceReverse);
            b.restoring = true;
        } else {
            let shown = if b.has(stage, ButtonAnimation::Invalid) {
                ButtonAnimation::Invalid
            } else {
                ButtonAnimation::Select
            };
            b.show_first(stage, shown);
            b.state = ButtonState::Idle;
        }
    }

    /// Brings a decided or checked button back to idle. An invalid button stays as it is.
    pub fn reset(&mut self, stage: &mut Stage, id: ButtonId, animate: bool) {
        if let Some(b) = self.button_mut(id) {
            b.reset(stage, animate);
        }
    }

    /// Checks or unchecks a toggle without a [`ButtonEvent::Clicked`]. Other kinds and invalid toggles stay
    /// as they are.
    pub fn set_checked(&mut self, stage: &mut Stage, id: ButtonId, checked: bool, animate: bool) {
        let Some(i) = self.index(id) else {
            return;
        };
        if self.buttons[i].kind != ButtonKind::Toggle {
            return;
        }
        let state = self.buttons[i].state;
        if !checked {
            if matches!(state, ButtonState::Checked | ButtonState::Decided) {
                self.buttons[i].reset(stage, animate);
            }
            return;
        }
        if matches!(state, ButtonState::Checked | ButtonState::Invalid) {
            return;
        }
        self.uncheck_others(stage, i, animate);
        let b = &mut self.buttons[i];
        if animate {
            b.quiet_check = true;
            b.play(stage, ButtonAnimation::Decide, PlayMode::Once);
            b.state = ButtonState::Decided;
        } else {
            b.show_last(stage, ButtonAnimation::Decide);
            b.captured = false;
            b.state = ButtonState::Checked;
        }
    }

    /// False if touches are ignored, as for buttons on a screen without touch.
    pub fn is_touch_enabled(&self) -> bool {
        self.touch_enabled
    }

    /// Makes the manager take touches or ignore them.
    pub fn set_touch_enabled(&mut self, enabled: bool) {
        self.touch_enabled = enabled;
        self.touching &= enabled;
    }

    /// The button with the focus.
    pub fn focus(&self) -> Option<ButtonId> {
        self.focus
    }

    /// Moves the focus to a button, or clears it.
    pub fn set_focus(&mut self, stage: &mut Stage, button: Option<ButtonId>) {
        let button = button.filter(|&id| self.button(id).is_some());
        if button == self.focus {
            return;
        }
        if let Some(b) = self.focus.and_then(|id| self.button_mut(id)) {
            b.unfocus(stage);
        }
        self.focus = button;
        if let Some(id) = button {
            self.last_focus = button;
            if let Some(b) = self.button_mut(id) {
                b.focus(stage);
            }
            self.events.push_back((id, ButtonEvent::Focused));
        }
    }

    /// The button that holds the touch, or a decided one that waits for a reset.
    pub fn captured(&self) -> Option<ButtonId> {
        self.buttons
            .iter()
            .find(|b| b.enabled && b.captured)
            .map(|b| b.id)
    }

    /// The smoothed touch point (Y up, from the screen centre). It stays after the touch ends.
    pub fn touch_point(&self) -> Vec2 {
        self.touch_point
    }

    /// True while the screen is touched.
    pub fn is_touching(&self) -> bool {
        self.touching
    }

    /// The next event of the last update, oldest first.
    pub fn poll_event(&mut self) -> Option<(ButtonId, ButtonEvent)> {
        self.events.pop_front()
    }

    /// Runs one frame. Works out the matrices of the buttons' layouts first, and drops events that were
    /// not read.
    pub fn update(&mut self, stage: &mut Stage, input: &InputState) {
        self.events.clear();
        let mut frame = self.read_touch(input);
        frame.decide_held = input.held.intersects(self.keys.decide);

        let mut tops: Vec<LayoutId> = Vec::new();
        for b in &self.buttons {
            let top = stage.top(b.layout);
            if !tops.contains(&top) {
                tops.push(top);
                stage.calculate(top);
            }
        }

        // Touching the focused button presses it, and any other touch clears the focus.
        if let Some(b) = self.focus.filter(|_| frame.touch_down) {
            let on = self
                .button(b)
                .is_some_and(|b| b.state == ButtonState::Focused && b.hit_test(stage, frame.point));
            if on {
                self.focus = None;
            } else {
                self.set_focus(stage, None);
            }
        }

        // While a button holds the touch the others wait, from the frame in which it takes it.
        self.busy = self.captured().is_some();
        for i in 0..self.buttons.len() {
            let b = &self.buttons[i];
            if b.enabled && (!self.busy || b.captured) {
                self.step(stage, i, &frame);
            }
        }

        if self.busy || self.touching {
            return;
        }
        let keys = self.keys;
        let moved = [
            (keys.up, Direction::Up),
            (keys.down, Direction::Down),
            (keys.left, Direction::Left),
            (keys.right, Direction::Right),
        ]
        .into_iter()
        .find(|(k, _)| input.pressed.intersects(*k));
        if let Some((_, direction)) = moved {
            self.move_focus(stage, direction);
        }
        let Some(i) = self.focus.and_then(|id| self.index(id)) else {
            return;
        };
        if !self.buttons[i].enabled {
            return;
        }
        if input.pressed.intersects(keys.decide) {
            self.press_with_key(stage, i);
        } else {
            self.buttons[i].focus(stage);
        }
    }

    fn index(&self, id: ButtonId) -> Option<usize> {
        self.buttons.iter().position(|b| b.id == id)
    }

    fn emit(&mut self, i: usize, event: ButtonEvent) {
        self.events.push_back((self.buttons[i].id, event));
    }

    fn capture(&mut self, i: usize) {
        self.buttons[i].captured = true;
        self.busy = true;
    }

    fn step(&mut self, stage: &mut Stage, i: usize, frame: &Frame) {
        let focused = self.focus == Some(self.buttons[i].id);
        let b = &mut self.buttons[i];
        // A normal button that lost the touch while pressed goes back to rest.
        if b.kind == ButtonKind::Normal
            && !b.captured
            && matches!(
                b.state,
                ButtonState::Pressed | ButtonState::Decided | ButtonState::SlidOff
            )
        {
            b.show_first(stage, ButtonAnimation::Select);
            b.state = ButtonState::Idle;
        }

        match b.state {
            ButtonState::Idle | ButtonState::Focused => {
                let idle = b.state == ButtonState::Idle;
                if idle {
                    b.captured = false;
                }
                if frame.touch_down && b.hit_test(stage, frame.point) {
                    if idle {
                        b.play_select(stage);
                    }
                    b.repeat_count = 0;
                    b.state = ButtonState::Pressed;
                    self.capture(i);
                    self.emit(i, ButtonEvent::Pressed);
                } else if !idle && !focused {
                    b.unfocus(stage);
                }
            }
            ButtonState::Pressed => self.step_pressed(stage, i, frame),
            ButtonState::SlidOff => {
                if !frame.touch_held {
                    b.state = ButtonState::Idle;
                } else if b.hit_test(stage, frame.point) {
                    b.play_select(stage);
                    b.state = ButtonState::Pressed;
                    self.emit(i, ButtonEvent::Reentered);
                }
            }
            ButtonState::Decided => {
                if b.is_playing(stage, ButtonAnimation::Decide) {
                    return;
                }
                if b.kind == ButtonKind::Toggle {
                    let quiet = core::mem::take(&mut b.quiet_check);
                    b.captured = false;
                    b.state = ButtonState::Checked;
                    if !quiet {
                        self.emit(i, ButtonEvent::Clicked);
                    }
                } else if !b.clicked {
                    b.clicked = true;
                    self.emit(i, ButtonEvent::Clicked);
                }
            }
            ButtonState::Invalid => {
                if b.restoring {
                    if !b.is_playing(stage, ButtonAnimation::Invalid) {
                        b.restoring = false;
                        b.state = ButtonState::Idle;
                    }
                } else if frame.touch_down && b.hit_test(stage, frame.point) {
                    self.emit(i, ButtonEvent::Rejected);
                }
            }
            ButtonState::Checked => {}
        }
    }

    fn step_pressed(&mut self, stage: &mut Stage, i: usize, frame: &Frame) {
        let b = &self.buttons[i];
        if b.key_press {
            self.step_repeat(stage, i, frame.decide_held, true);
            return;
        }
        let on = b.hit_test(stage, frame.point);
        if b.kind == ButtonKind::Repeat {
            self.step_repeat(stage, i, frame.touch_held, on);
        } else if !on {
            self.slide_off(stage, i);
        } else if frame.touch_up {
            self.decide(stage, i);
        }
    }

    fn slide_off(&mut self, stage: &mut Stage, i: usize) {
        let b = &mut self.buttons[i];
        b.play_unselect(stage);
        b.state = ButtonState::SlidOff;
        self.emit(i, ButtonEvent::SlidOff);
    }

    /// Held, it clicks after the delay and then after each interval. Let go before the first repeat, it
    /// clicks once.
    fn step_repeat(&mut self, stage: &mut Stage, i: usize, held: bool, on: bool) {
        let b = &mut self.buttons[i];
        if held && !on {
            b.stop(stage, ButtonAnimation::Repeat);
            b.repeat_count = 0;
            self.slide_off(stage, i);
            return;
        }
        if held {
            b.repeat_count = b.repeat_count.saturating_add(1);
            let over = b.repeat_count.checked_sub(b.repeat_delay);
            let repeat = over.is_some_and(|n| n % b.repeat_interval == 0);
            if repeat {
                b.repeat_count = b.repeat_delay;
            }
            if over.is_some()
                && b.has(stage, ButtonAnimation::Repeat)
                && !b.is_playing(stage, ButtonAnimation::Repeat)
            {
                b.stop(stage, ButtonAnimation::Select);
                b.play(stage, ButtonAnimation::Repeat, PlayMode::Once);
            }
            if repeat {
                self.emit(i, ButtonEvent::Clicked);
            }
            return;
        }

        let tap = b.repeat_count < b.repeat_delay;
        b.stop(stage, ButtonAnimation::Repeat);
        if b.key_press {
            b.show_last(stage, ButtonAnimation::Select);
            b.key_press = false;
            b.captured = false;
            b.state = ButtonState::Focused;
        } else {
            b.play_unselect(stage);
            b.state = ButtonState::Idle;
        }
        if tap {
            self.emit(i, ButtonEvent::Clicked);
        }
    }

    fn decide(&mut self, stage: &mut Stage, i: usize) {
        if self.buttons[i].kind == ButtonKind::Toggle {
            self.uncheck_others(stage, i, true);
        }
        let b = &mut self.buttons[i];
        b.quiet_check = false;
        b.play(stage, ButtonAnimation::Decide, PlayMode::Once);
        b.clicked = false;
        b.state = ButtonState::Decided;
        self.emit(i, ButtonEvent::Released);
    }

    /// Unchecks the other toggles of a radio group, also those whose decide animation still plays.
    fn uncheck_others(&mut self, stage: &mut Stage, i: usize, animate: bool) {
        let group = self.buttons[i].radio_group;
        for (k, b) in self.buttons.iter_mut().enumerate() {
            if k != i
                && b.kind == ButtonKind::Toggle
                && b.radio_group == group
                && matches!(b.state, ButtonState::Checked | ButtonState::Decided)
            {
                b.rest(stage, animate);
            }
        }
    }

    fn press_with_key(&mut self, stage: &mut Stage, i: usize) {
        let b = &mut self.buttons[i];
        match b.state {
            ButtonState::Invalid if !b.restoring => {
                self.emit(i, ButtonEvent::Rejected);
                return;
            }
            ButtonState::Idle => b.play_select(stage),
            ButtonState::Focused => {}
            _ => return,
        }
        self.capture(i);
        let b = &mut self.buttons[i];
        if b.kind == ButtonKind::Repeat {
            b.key_press = true;
            b.repeat_count = 0;
            b.state = ButtonState::Pressed;
            self.emit(i, ButtonEvent::Pressed);
        } else {
            self.decide(stage, i);
        }
    }

    /// Reads the touch in layout space. Small moves go a tenth of the way each frame, larger ones are taken
    /// as they are, and the result is cut to whole units.
    fn read_touch(&mut self, input: &InputState) -> Frame {
        let touch = input.touch.filter(|_| self.touch_enabled);
        if let Some((x, y)) = touch {
            let point = Vec2::new(x as f32 - 160.0, 120.0 - y as f32);
            let s = &mut self.touch_smooth;
            let (dx, dy) = (s.x - point.x, s.y - point.y);
            if self.touching && dx * dx + dy * dy < JITTER * JITTER {
                s.x += (point.x - s.x) * 0.1;
                s.y += (point.y - s.y) * 0.1;
            } else {
                *s = point;
            }
            self.touch_point = Vec2::new(libm::truncf(s.x), libm::truncf(s.y));
        }
        let was = core::mem::replace(&mut self.touching, touch.is_some());
        Frame {
            touch_down: self.touching && !was,
            touch_held: self.touching,
            touch_up: was && !self.touching,
            point: self.touch_point,
            decide_held: false,
        }
    }

    fn move_focus(&mut self, stage: &mut Stage, direction: Direction) {
        let Some(from) = self.focus.and_then(|id| self.button(id)) else {
            let enabled = |id: &ButtonId| self.button(*id).is_some_and(|b| b.enabled);
            let first = || self.buttons.iter().find(|b| b.enabled).map(|b| b.id);
            let start = self.last_focus.filter(enabled).or_else(first);
            self.set_focus(stage, start);
            return;
        };
        let next = from
            .neighbor(direction)
            .or_else(|| self.nearest(stage, from, direction));
        if next.is_some() {
            self.set_focus(stage, next);
        }
    }

    /// The nearest enabled button that way, with the distance to the side counted twice.
    fn nearest(&self, stage: &Stage, from: &Button, direction: Direction) -> Option<ButtonId> {
        let origin = from.center(stage)?;
        let mut best: Option<(f32, ButtonId)> = None;
        for b in self.buttons.iter().filter(|b| b.enabled && b.id != from.id) {
            let Some(center) = b.center(stage) else {
                continue;
            };
            let (dx, dy) = (center.x - origin.x, center.y - origin.y);
            let (along, across) = match direction {
                Direction::Up => (dy, dx),
                Direction::Down => (-dy, dx),
                Direction::Left => (-dx, dy),
                Direction::Right => (dx, dy),
            };
            if along < 1.0 {
                continue;
            }
            let score = along + 2.0 * libm::fabsf(across);
            if best.is_none_or(|(s, _)| score < s) {
                best = Some((score, b.id));
            }
        }
        best.map(|(_, id)| id)
    }
}

/// The bounding panes a group lists, or all of them if the layout has no such group.
fn hit_panes(layout: &Layout, group: &str) -> Vec<usize> {
    let bounding = |&p: &usize| layout.panes()[p].kind() == PaneType::Bounding;
    match layout.resource().group(group) {
        Some(g) => g
            .panes
            .iter()
            .filter_map(|name| layout.pane_index(&name.to_str()))
            .filter(bounding)
            .collect(),
        None => (0..layout.panes().len()).filter(bounding).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Accessor, Resources};
    use alloc::rc::Rc;
    use alloc::sync::Arc;
    use lytkit_format::Vec3;
    use lytkit_testkit::fixtures;

    /// Every layout is the fixture layout, and only the listed animations exist.
    struct Files(&'static [&'static str]);

    impl Accessor for Files {
        fn find(&self, name: &str) -> Option<Arc<[u8]>> {
            if name.ends_with(".bclyt") {
                return Some(fixtures::layout().write().unwrap().into());
            }
            self.0
                .iter()
                .any(|a| name.strip_suffix(".bclan") == Some(a))
                .then(|| fixtures::animation().write().unwrap().into())
        }
    }

    const HIT: InputState = InputState {
        pressed: Keys::NONE,
        held: Keys::NONE,
        touch: Some((160, 120)),
    };

    struct Screen {
        stage: Stage,
        buttons: ButtonManager,
        resources: Rc<Resources>,
    }

    impl Screen {
        fn new(animations: &'static [&'static str]) -> Screen {
            Screen {
                stage: Stage::new(),
                buttons: ButtonManager::new(),
                resources: Rc::new(Resources::new(Files(animations))),
            }
        }

        /// A button whose 32×32 hit pane has its centre at a point.
        fn add(&mut self, name: &str, x: f32, y: f32) -> ButtonId {
            let id = self.stage.create(&self.resources, name).unwrap();
            let layout = self.stage.layout_mut(id).unwrap();
            layout.set_offset(Vec2::new(x, y));
            for name in ["RootPane", "P_Picture", "B_Hit"] {
                let pane = layout.find_pane_mut(name).unwrap();
                pane.translate = Vec3::default();
                pane.rotate = Vec3::default();
            }
            self.buttons.add(&mut self.stage, id).unwrap()
        }

        fn step(&mut self, input: InputState) -> Vec<ButtonEvent> {
            self.buttons.update(&mut self.stage, &input);
            // The fixture animation moves the hit pane's parent, so the pose is not applied here.
            core::iter::from_fn(|| self.buttons.poll_event())
                .map(|(_, e)| e)
                .collect()
        }

        fn state(&self, id: ButtonId) -> ButtonState {
            self.buttons.button(id).unwrap().state()
        }
    }

    #[test]
    fn kinds_follow_names() {
        assert_eq!(ButtonKind::from_name("R_Arrow"), ButtonKind::Repeat);
        assert_eq!(ButtonKind::from_name("T_Page"), ButtonKind::Toggle);
        assert_eq!(ButtonKind::from_name("B_Ok"), ButtonKind::Normal);
        assert_eq!(ButtonKind::from_name(""), ButtonKind::Normal);
    }

    #[test]
    fn buttons_without_animations_click_at_once() {
        let mut s = Screen::new(&[]);
        let b = s.add("B_Ok", 0.0, 0.0);
        assert_eq!(s.step(HIT), [ButtonEvent::Pressed]);
        assert_eq!(s.step(InputState::default()), [ButtonEvent::Released]);
        assert_eq!(s.step(InputState::default()), [ButtonEvent::Clicked]);
        assert!(s.step(InputState::default()).is_empty());
        assert_eq!(s.buttons.captured(), Some(b));
        s.buttons.reset(&mut s.stage, b, true);
        assert_eq!(s.step(HIT), [ButtonEvent::Pressed]);
    }

    #[test]
    fn disabled_buttons_ignore_input() {
        let mut s = Screen::new(&["B_Ok_Select"]);
        let b = s.add("B_Ok", 0.0, 0.0);
        s.buttons.set_enabled(b, false);
        assert!(s.step(HIT).is_empty());
        s.step(InputState::default());
        s.buttons.set_enabled(b, true);
        s.buttons.set_touch_enabled(false);
        assert!(s.step(HIT).is_empty());
        s.buttons.set_touch_enabled(true);
        assert_eq!(s.step(HIT), [ButtonEvent::Pressed]);
    }

    #[test]
    fn keys_repeat_on_a_focused_button() {
        let mut s = Screen::new(&["R_Next_Repeat"]);
        let b = s.add("R_Next", 0.0, 0.0);
        s.buttons.button_mut(b).unwrap().set_repeat_timing(3, 2);
        s.buttons.set_focus(&mut s.stage, Some(b));
        let held = InputState {
            held: Keys::A,
            ..InputState::default()
        };
        assert_eq!(s.step(InputState::press(Keys::A)), [ButtonEvent::Pressed]);
        let clicks: Vec<usize> = (0..7).map(|_| s.step(held).len()).collect();
        assert_eq!(clicks, [0, 0, 1, 0, 1, 0, 1]);
        assert!(s.step(InputState::default()).is_empty());
        assert_eq!(s.state(b), ButtonState::Focused);
    }

    #[test]
    fn neighbours_come_before_the_nearest() {
        let mut s = Screen::new(&[]);
        let left = s.add("B_L", -50.0, 0.0);
        let near = s.add("B_N", 0.0, 0.0);
        let far = s.add("B_F", 50.0, 0.0);
        let right = InputState::press(Keys::DPAD_RIGHT);
        assert_eq!(s.step(right), [ButtonEvent::Focused]);
        assert_eq!(s.buttons.focus(), Some(left));
        s.step(right);
        assert_eq!(s.buttons.focus(), Some(near));
        s.buttons.set_focus(&mut s.stage, Some(left));
        let b = s.buttons.button_mut(left).unwrap();
        b.set_neighbor(Direction::Right, Some(far));
        s.step(right);
        assert_eq!(s.buttons.focus(), Some(far));

        s.buttons.set_focus(&mut s.stage, Some(left));
        assert!(s.buttons.remove(far));
        assert!(!s.buttons.remove(far));
        let b = s.buttons.button(left).unwrap();
        assert_eq!(b.neighbor(Direction::Right), None);
        s.buttons.remove(left);
        assert_eq!(s.buttons.focus(), None);
        assert_eq!(s.buttons.poll_event(), None);
    }

    #[test]
    fn a_removed_layout_leaves_a_dead_button() {
        let mut s = Screen::new(&["B_Ok_Select"]);
        let b = s.add("B_Ok", 0.0, 0.0);
        let layout = s.buttons.button(b).unwrap().layout();
        s.stage.remove(layout);
        assert!(s.step(HIT).is_empty());
        assert_eq!(s.buttons.find("B_Ok"), Some(b));
        assert_eq!(s.buttons.add(&mut s.stage, layout), Err(Error::NoLayout));
    }

    #[test]
    fn small_touch_moves_are_smoothed() {
        let mut s = Screen::new(&[]);
        s.step(InputState::touch(170, 100));
        assert_eq!(s.buttons.touch_point(), Vec2::new(10.0, 20.0));
        for _ in 0..31 {
            s.step(InputState::touch(171, 100));
            assert_eq!(s.buttons.touch_point().x, 10.0);
        }
        s.step(InputState::touch(180, 100));
        assert_eq!(s.buttons.touch_point().x, 20.0);
        s.step(InputState::default());
        assert!(!s.buttons.is_touching());
        assert_eq!(s.buttons.touch_point().x, 20.0);
    }
}
