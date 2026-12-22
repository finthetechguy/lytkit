#![no_main]

use std::rc::Rc;

use libfuzzer_sys::fuzz_target;
use lytkit_archive::{Compression, Darc, Node, lz10, lz11};
use lytkit_render::{StageRenderer, Target};
use lytkit_runtime::{
    Binding, ButtonManager, DarcAccessor, Error, InputState, Keys, PlayMode, Resources, Stage,
};

const MODES: [PlayMode; 5] = [
    PlayMode::Once,
    PlayMode::OnceReverse,
    PlayMode::Loop,
    PlayMode::LoopReverse,
    PlayMode::PingPong,
];

fn names(darc: &Darc, ext: &str) -> Vec<String> {
    let files = darc.files().into_iter();
    files
        .map(|(_, file)| file.name.clone())
        .filter(|name| name.ends_with(ext))
        .take(3)
        .collect()
}

fn play(darc: &Darc) -> Result<(), Error> {
    let resources = Rc::new(Resources::new(DarcAccessor::new(darc)));
    let mut stage = Stage::new();
    let mut buttons = ButtonManager::new();
    let mut layouts = Vec::new();
    for name in names(darc, ".bclyt") {
        if let Ok(id) = stage.create(&resources, &name) {
            layouts.push(id);
        }
    }
    // Drawing time grows with the pane count, not only with the target.
    let panes: usize = layouts
        .iter()
        .filter_map(|&id| stage.layout(id))
        .map(|l| l.panes().len())
        .sum();
    if panes > 200 {
        return Ok(());
    }
    for (i, &id) in layouts.iter().enumerate() {
        for (k, name) in names(darc, ".bclan").iter().enumerate() {
            if let Ok(anim) = stage.create_animation(id, name, &Binding::whole_layout())
                && let Some(a) = stage.layout_mut(id).and_then(|l| l.animation_mut(anim))
            {
                a.play_mode(MODES[(i + k) % MODES.len()]);
            }
        }
        buttons.add(&mut stage, id)?;
        if i > 0 {
            let pane = stage.layout(layouts[0]).and_then(|l| l.root());
            let pane = pane.map(|p| p.name().to_string()).unwrap_or_default();
            // An unusable name is fine; the layout then stands by itself.
            let _ = stage.attach_to(id, layouts[0], &pane);
        }
    }
    let mut renderer = StageRenderer::new();
    let mut target = Target::new(32, 24);
    for (step, input) in [
        (1.0, InputState::touch(160, 120)),
        (0.5, InputState::default()),
        (1e30, InputState::press(Keys::DPAD_DOWN)),
        (1.0, InputState::press(Keys::A)),
    ] {
        buttons.update(&mut stage, &input);
        stage.update_all(step);
        stage.calculate_all();
        for &id in &layouts {
            renderer.render(&stage, id, &mut target);
        }
    }
    Ok(())
}

fuzz_target!(|data: &[u8]| {
    // Compressed data can claim far more than it holds.
    let raw = match Compression::detect(data) {
        Compression::Lz11 => lz11::decode_with_limit(data, 8 << 20),
        Compression::Lz10 => lz10::decode_with_limit(data, 8 << 20),
        _ => Ok(data.to_vec()),
    };
    let Ok(mut darc) = raw.and_then(|raw| Darc::read(&raw)) else {
        return;
    };
    // Large pictures only cost time here, and their own target covers them.
    if darc.files().iter().map(|(_, f)| f.data.len()).sum::<usize>() > 1 << 18 {
        return;
    }
    if let Some(Node::Dir(dir)) = darc.root.children.first_mut() {
        dir.children.truncate(32);
    }
    let _ = play(&darc);
});
