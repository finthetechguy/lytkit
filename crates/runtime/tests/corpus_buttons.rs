//! Scripted input on System Settings buttons. Skipped unless `LYTKIT_CORPUS` is set.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use lytkit_format::Vec2;
use lytkit_runtime::{
    Animation, ButtonAnimation, ButtonEvent, ButtonId, ButtonKind, ButtonManager, ButtonState,
    DarcAccessor, InputState, Keys, LayoutId, PlayMode, Resources, Stage,
};
use lytkit_testkit::require_corpus;

const NONE: InputState = InputState {
    pressed: Keys::NONE,
    held: Keys::NONE,
    touch: None,
};

fn touch(x: i32, y: i32) -> InputState {
    InputState::touch(x, y)
}

/// Buttons stepped a frame at a time as an app would: buttons first, then animations.
struct Screen {
    settings: PathBuf,
    archives: BTreeMap<String, Rc<Resources>>,
    stage: Stage,
    buttons: ButtonManager,
    events: Vec<(ButtonId, ButtonEvent)>,
}

impl Screen {
    fn new(corpus: PathBuf) -> Screen {
        Screen {
            settings: corpus.join("settings"),
            archives: BTreeMap::new(),
            stage: Stage::new(),
            buttons: ButtonManager::new(),
            events: Vec::new(),
        }
    }

    fn load(&mut self, archive: &str, name: &str, x: f32, y: f32) -> LayoutId {
        let path = self.settings.join(archive);
        let res = self.archives.entry(archive.to_string()).or_insert_with(|| {
            let data = std::fs::read(path).expect("archive exists");
            Rc::new(Resources::new(
                DarcAccessor::read(&data).expect("archive reads"),
            ))
        });
        let id = self.stage.create(res, name).expect("layout loads");
        self.stage
            .layout_mut(id)
            .unwrap()
            .set_offset(Vec2::new(x, y));
        id
    }

    fn button(&mut self, name: &str, x: f32, y: f32) -> ButtonId {
        let layout = self.load("button_LZ.bin", name, x, y);
        self.buttons.add(&mut self.stage, layout).unwrap()
    }

    fn main_menu(&mut self) -> [ButtonId; 4] {
        [
            self.button("I_TopLTs", -74.0, 43.0),
            self.button("I_TopRTs", 74.0, 43.0),
            self.button("I_TopLBs", -74.0, -42.0),
            self.button("I_TopRBs", 74.0, -42.0),
        ]
    }

    fn step(&mut self, input: InputState) {
        self.buttons.update(&mut self.stage, &input);
        self.stage.update_all(1.0);
        while let Some(event) = self.buttons.poll_event() {
            self.events.push(event);
        }
    }

    fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.step(NONE);
        }
    }

    /// Steps until the event comes, and returns the number of frames.
    fn step_until(&mut self, id: ButtonId, event: ButtonEvent, input: InputState) -> usize {
        for frame in 1..=200 {
            let before = self.events.len();
            self.step(input);
            if self.events[before..].contains(&(id, event)) {
                return frame;
            }
        }
        panic!("{event:?} never came");
    }

    fn count(&self, id: ButtonId, event: ButtonEvent) -> usize {
        self.events.iter().filter(|e| **e == (id, event)).count()
    }

    fn state(&self, id: ButtonId) -> ButtonState {
        self.buttons.button(id).unwrap().state()
    }

    fn anim(&self, id: ButtonId, which: ButtonAnimation) -> Option<&Animation> {
        let b = self.buttons.button(id).unwrap();
        self.stage
            .layout(b.layout())
            .unwrap()
            .animation(b.animation(which)?)
    }

    fn hit(&self, id: ButtonId, x: f32, y: f32) -> bool {
        self.buttons
            .button(id)
            .unwrap()
            .hit_test(&self.stage, Vec2::new(x, y))
    }
}

#[test]
fn hit_their_bounding_panes() {
    let mut s = Screen::new(require_corpus!());
    let grid = s.main_menu();
    s.stage.calculate_all();
    // The hit pane is 140×78 around the layout's origin.
    assert_eq!(
        s.buttons.button(grid[0]).unwrap().kind(),
        ButtonKind::Normal
    );
    assert!(s.hit(grid[0], -144.0, 4.0));
    assert!(s.hit(grid[0], -4.0, 82.0));
    assert!(!s.hit(grid[0], -3.0, 40.0));
    assert!(!s.hit(grid[0], -74.0, 83.0));
    assert!(s.anim(grid[0], ButtonAnimation::Select).is_some());
    assert!(s.anim(grid[0], ButtonAnimation::Decide).is_some());
    assert!(s.anim(grid[0], ButtonAnimation::UnSelect).is_none());

    let layout = s.buttons.button(grid[0]).unwrap().layout();
    let pane = s.stage.layout_mut(layout).unwrap();
    pane.find_pane_mut("Bounding_00").unwrap().visible = false;
    assert!(!s.hit(grid[0], -74.0, 40.0));
}

#[test]
fn normal_buttons_press_decide_and_click() {
    let mut s = Screen::new(require_corpus!());
    let grid = s.main_menu();
    let b = grid[0];
    // Pixel (86, 77) is the button's centre.
    s.step(touch(86, 77));
    assert_eq!(s.state(b), ButtonState::Pressed);
    assert_eq!(s.count(b, ButtonEvent::Pressed), 1);
    assert!(s.anim(b, ButtonAnimation::Select).unwrap().is_playing());
    assert_eq!(s.buttons.captured(), Some(b));
    for _ in 0..10 {
        s.step(touch(88, 78));
    }
    assert_eq!(s.state(b), ButtonState::Pressed);

    s.step(NONE);
    assert_eq!(s.state(b), ButtonState::Decided);
    assert_eq!(s.count(b, ButtonEvent::Released), 1);
    let decide = s.anim(b, ButtonAnimation::Decide).unwrap();
    assert!(decide.is_playing());
    // The click comes on the frame after the last frame of the animation shows.
    let size = usize::from(decide.frame_size());
    assert_eq!(s.step_until(b, ButtonEvent::Clicked, NONE), size);
    assert_eq!(s.state(b), ButtonState::Decided);

    // A decided button keeps the input until it is reset.
    s.step(touch(234, 77));
    s.step(NONE);
    assert_eq!(s.state(grid[1]), ButtonState::Idle);
    assert_eq!(s.count(grid[1], ButtonEvent::Pressed), 0);
    assert_eq!(s.count(b, ButtonEvent::Clicked), 1);

    s.buttons.reset(&mut s.stage, b, true);
    assert_eq!(s.state(b), ButtonState::Idle);
    s.step(NONE);
    assert_eq!(s.anim(b, ButtonAnimation::Select).unwrap().frame(), 0.0);
    s.step(touch(234, 77));
    assert_eq!(s.state(grid[1]), ButtonState::Pressed);
}

#[test]
fn sliding_off_cancels_a_press() {
    let mut s = Screen::new(require_corpus!());
    let grid = s.main_menu();
    let b = grid[3];
    s.step(touch(234, 162));
    assert_eq!(s.state(b), ButtonState::Pressed);

    // Onto the button above while held.
    s.step(touch(234, 60));
    assert_eq!(s.state(b), ButtonState::SlidOff);
    let select = s.anim(b, ButtonAnimation::Select).unwrap();
    assert!(select.is_playing());
    assert_eq!(select.mode(), PlayMode::OnceReverse);
    assert_eq!(s.state(grid[1]), ButtonState::Idle);

    s.step(touch(234, 162));
    assert_eq!(s.state(b), ButtonState::Pressed);
    assert_eq!(s.count(b, ButtonEvent::Reentered), 1);
    let select = s.anim(b, ButtonAnimation::Select).unwrap();
    assert_eq!(select.mode(), PlayMode::Once);

    s.step(touch(234, 60));
    s.step(NONE);
    assert_eq!(s.state(b), ButtonState::Idle);
    s.steps(20);
    assert_eq!(s.count(b, ButtonEvent::Released), 0);
    assert_eq!(s.count(b, ButtonEvent::Clicked), 0);
    assert_eq!(s.buttons.captured(), None);
}

#[test]
fn repeat_buttons_click_while_held() {
    let mut s = Screen::new(require_corpus!());
    let b = s.button("R_ArrowL", 0.0, 0.0);
    assert_eq!(s.buttons.button(b).unwrap().kind(), ButtonKind::Repeat);
    let held = touch(160, 120);
    s.step(held);
    assert_eq!(s.state(b), ButtonState::Pressed);
    assert_eq!(s.step_until(b, ButtonEvent::Clicked, held), 20);
    assert!(s.anim(b, ButtonAnimation::Repeat).unwrap().is_playing());
    assert_eq!(s.step_until(b, ButtonEvent::Clicked, held), 5);
    assert_eq!(s.step_until(b, ButtonEvent::Clicked, held), 5);

    // Letting go after a repeat adds no click.
    s.step(NONE);
    assert_eq!(s.state(b), ButtonState::Idle);
    assert!(!s.anim(b, ButtonAnimation::Repeat).unwrap().is_playing());
    assert_eq!(s.count(b, ButtonEvent::Clicked), 3);

    // A tap clicks once, when let go.
    s.step(held);
    s.step(held);
    assert_eq!(s.count(b, ButtonEvent::Clicked), 3);
    s.step(NONE);
    assert_eq!(s.count(b, ButtonEvent::Clicked), 4);
    assert_eq!(s.count(b, ButtonEvent::Released), 0);
}

#[test]
fn toggles_act_as_radio_groups() {
    let mut s = Screen::new(require_corpus!());
    let on = s.button("T_OnOff", 0.0, 30.0);
    let off = s.button("T_OnOff", 0.0, -30.0);
    let checked = |s: &Screen, id| s.buttons.button(id).unwrap().is_checked();
    assert_eq!(s.buttons.button(on).unwrap().kind(), ButtonKind::Toggle);

    s.step(touch(160, 90));
    s.step(NONE);
    assert_eq!(s.state(on), ButtonState::Decided);
    s.step_until(on, ButtonEvent::Clicked, NONE);
    assert!(checked(&s, on));
    assert_eq!(s.buttons.captured(), None);

    // A checked toggle ignores touches.
    s.step(touch(160, 90));
    s.step(NONE);
    assert!(checked(&s, on));
    assert_eq!(s.count(on, ButtonEvent::Pressed), 1);

    s.step(touch(160, 150));
    s.step(NONE);
    assert!(!checked(&s, on));
    assert!(s.anim(on, ButtonAnimation::UnDecide).unwrap().is_playing());
    s.step_until(off, ButtonEvent::Clicked, NONE);
    assert!(checked(&s, off));

    // Checking from code reports no click.
    s.buttons.set_checked(&mut s.stage, on, true, true);
    s.steps(60);
    assert!(checked(&s, on) && !checked(&s, off));
    assert_eq!(s.count(on, ButtonEvent::Clicked), 1);

    // Checking again while the last decide animation plays leaves only the newest checked.
    s.buttons.set_checked(&mut s.stage, off, true, true);
    s.step(NONE);
    s.buttons.set_checked(&mut s.stage, on, true, true);
    s.steps(60);
    assert!(checked(&s, on) && !checked(&s, off));

    s.buttons.button_mut(off).unwrap().set_radio_group(1);
    s.buttons.set_checked(&mut s.stage, off, true, false);
    assert!(checked(&s, on) && checked(&s, off));
}

#[test]
fn invalid_buttons_reject() {
    let mut s = Screen::new(require_corpus!());
    let b = s.button("B_L", 0.0, 0.0);
    s.buttons.set_invalid(&mut s.stage, b, true, true);
    assert_eq!(s.state(b), ButtonState::Invalid);
    assert!(s.anim(b, ButtonAnimation::Invalid).unwrap().is_playing());
    s.step(touch(160, 120));
    s.step(NONE);
    assert_eq!(s.count(b, ButtonEvent::Rejected), 1);
    assert_eq!(s.count(b, ButtonEvent::Pressed), 0);

    s.buttons.set_invalid(&mut s.stage, b, false, true);
    let invalid = s.anim(b, ButtonAnimation::Invalid).unwrap();
    assert_eq!(invalid.mode(), PlayMode::OnceReverse);
    assert_eq!(s.state(b), ButtonState::Invalid);
    s.steps(60);
    assert_eq!(s.state(b), ButtonState::Idle);
    s.step(touch(160, 120));
    assert_eq!(s.state(b), ButtonState::Pressed);
}

#[test]
fn the_dpad_moves_the_focus() {
    let mut s = Screen::new(require_corpus!());
    let grid = s.main_menu();
    let press = InputState::press;
    s.step(press(Keys::DPAD_RIGHT));
    assert_eq!(s.buttons.focus(), Some(grid[0]));
    assert_eq!(s.state(grid[0]), ButtonState::Focused);
    assert!(
        s.anim(grid[0], ButtonAnimation::Select)
            .unwrap()
            .is_playing()
    );
    s.step(press(Keys::DPAD_RIGHT));
    assert_eq!(s.buttons.focus(), Some(grid[1]));
    assert_eq!(s.state(grid[0]), ButtonState::Idle);
    s.step(press(Keys::CIRCLE_DOWN));
    assert_eq!(s.buttons.focus(), Some(grid[3]));
    s.step(press(Keys::DPAD_LEFT));
    assert_eq!(s.buttons.focus(), Some(grid[2]));
    s.step(press(Keys::DPAD_LEFT));
    assert_eq!(s.buttons.focus(), Some(grid[2]));
    assert_eq!(s.count(grid[2], ButtonEvent::Focused), 1);

    s.step(press(Keys::A));
    assert_eq!(s.state(grid[2]), ButtonState::Decided);
    s.step_until(grid[2], ButtonEvent::Clicked, NONE);

    // After a reset the focus shows again, and a touch elsewhere clears it.
    s.buttons.reset(&mut s.stage, grid[2], true);
    s.step(NONE);
    assert_eq!(s.state(grid[2]), ButtonState::Focused);
    s.step(touch(234, 60));
    assert_eq!(s.buttons.focus(), None);
    assert_eq!(s.state(grid[2]), ButtonState::Idle);
    assert_eq!(s.state(grid[1]), ButtonState::Pressed);
}

#[test]
fn attached_buttons_are_hit_where_they_are_drawn() {
    let mut s = Screen::new(require_corpus!());
    let page = s.load("layout_LZ.bin", "BasicTop_D_00", 0.0, 0.0);
    let user = s.load("button_LZ.bin", "I_User", 0.0, 0.0);
    s.stage.attach_to(user, page, "N_I_Button_00").unwrap();
    let b = s.buttons.add(&mut s.stage, user).unwrap();
    assert!(s.anim(b, ButtonAnimation::Select).is_some());
    s.step(touch(160, 71));
    assert_eq!(s.state(b), ButtonState::Pressed);
    s.step(touch(300, 71));

    for shown in [false, true] {
        let layout = s.stage.layout_mut(page).unwrap();
        layout.find_pane_mut("Null_Page").unwrap().visible = shown;
        s.stage.calculate(page);
        assert_eq!(s.hit(b, 0.0, 49.0), shown);
    }
}

#[test]
fn buttons_can_borrow_animations() {
    let mut s = Screen::new(require_corpus!());
    let date = s.load("button_LZ.bin", "I_Date", 0.0, 0.0);
    let tab = s.load("button_LZ.bin", "T_Page03", 0.0, 0.0);
    let own = s.buttons.add(&mut s.stage, date).unwrap();
    assert!(s.anim(own, ButtonAnimation::Select).is_none());
    assert!(s.buttons.remove(own));
    let borrowed = s
        .buttons
        .add_as(&mut s.stage, date, ButtonKind::Normal, "I_User")
        .unwrap();
    let select = s.anim(borrowed, ButtonAnimation::Select).unwrap();
    assert_eq!(select.name(), "I_User_Select");
    let page = s
        .buttons
        .add_as(&mut s.stage, tab, ButtonKind::Toggle, "T_Page01")
        .unwrap();
    assert!(s.anim(page, ButtonAnimation::UnDecide).is_some());
    assert_eq!(s.buttons.buttons().len(), 2);
}
