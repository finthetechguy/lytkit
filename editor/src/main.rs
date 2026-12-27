//! Starts the editor in a window or on a web page.

#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use lytkit_editor::Editor;
use lytkit_editor::host::SystemHost;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("lytkit-editor")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "lytkit editor",
        options,
        Box::new(|context| {
            let mut editor = Editor::new(&context.egui_ctx, Box::new(SystemHost));
            if let Some(storage) = context.storage {
                editor.restore(storage);
            }
            if let Some(path) = file {
                let name = path.file_name().unwrap_or_default();
                let name = name.to_string_lossy().into_owned();
                editor.replies().send(lytkit_editor::host::read(path, name));
            }
            Ok(Box::new(editor))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use web_sys::wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("editor"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("the page has a canvas with the id `editor`");
        eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|context| {
                    let editor = Editor::new(&context.egui_ctx, Box::new(SystemHost));
                    Ok(Box::new(editor))
                }),
            )
            .await
            .expect("the editor starts");
    });
}
