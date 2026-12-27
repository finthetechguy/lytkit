//! An editor without dialogs, and ways to use it.

#![allow(dead_code, reason = "each test program uses some of these")]

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::Editor;
use lytkit_editor::host::{Host, OpenedFile, Replies, Reply};
use lytkit_testkit::fixtures;

/// Answers each request with the next of some replies, in place of a dialog.
pub(crate) struct FakeHost(pub(crate) Vec<Reply>);

impl Host for FakeHost {
    fn open(&mut self, replies: Replies) {
        if !self.0.is_empty() {
            replies.send(self.0.remove(0));
        }
    }
}

pub(crate) fn opened(name: &str, data: Vec<u8>) -> Reply {
    Reply::Opened(OpenedFile {
        name: name.into(),
        path: None,
        data,
    })
}

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

pub(crate) fn start(replies: Vec<Reply>) -> Harness<'static, Editor> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 1000.0))
        .with_max_steps(100)
        .build_eframe(|context| Editor::new(&context.egui_ctx, Box::new(FakeHost(replies))));
    run(&mut harness);
    harness
}

/// Runs the editor until the picture is ready and nothing moves.
pub(crate) fn run(harness: &mut Harness<'_, Editor>) {
    let start = Instant::now();
    loop {
        harness.run();
        if !harness.state().is_drawing() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no picture");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// An editor that has opened one archive through the start page.
pub(crate) fn open(name: &str, data: Vec<u8>) -> Harness<'static, Editor> {
    let mut harness = start(vec![opened(name, data)]);
    click(&mut harness, "Open archive");
    harness
}

pub(crate) fn click(harness: &mut Harness<'_, Editor>, label: &str) {
    harness.get_by_label(label).click();
    run(harness);
}

pub(crate) fn position(harness: &Harness<'_, Editor>, x: f32, y: f32) -> egui::Pos2 {
    harness.state().window_position([x, y]).unwrap()
}

/// Presses and releases a button at a pixel of the picture.
pub(crate) fn click_at(
    harness: &mut Harness<'_, Editor>,
    button: egui::PointerButton,
    x: f32,
    y: f32,
) {
    let pos = position(harness, x, y);
    press_at(harness, pos, button);
}

/// Presses and releases a button at a place in the window.
pub(crate) fn press_at(
    harness: &mut Harness<'_, Editor>,
    pos: egui::Pos2,
    button: egui::PointerButton,
) {
    harness.hover_at(pos);
    harness.run();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
    run(harness);
}
