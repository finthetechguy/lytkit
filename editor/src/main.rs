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
    let runner = eframe::WebRunner::new();
    wasm_bindgen_futures::spawn_local(async move {
        let started = web::start(&runner).await;
        // The page shows a rejected start as an error.
        started.unwrap_or_else(|error| web_sys::wasm_bindgen::throw_val(error));
    });
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{Editor, SystemHost};
    use web_sys::js_sys::Reflect;
    use web_sys::wasm_bindgen::closure::Closure;
    use web_sys::wasm_bindgen::{JsCast, JsValue};

    /// Starts the editor on the canvas of the page and takes away the loading screen.
    pub(super) async fn start(runner: &eframe::WebRunner) -> Result<(), JsValue> {
        let window = web_sys::window().ok_or("no window")?;
        let page = window.document().ok_or("no page")?;
        let canvas = page.get_element_by_id("editor").ok_or("no canvas")?;
        let sample = window.location().hash()? == "#sample";
        let create: eframe::AppCreator<'static> = Box::new(move |context| {
            let mut editor = Editor::new(&context.egui_ctx, Box::new(SystemHost));
            if sample {
                editor.open_sample();
            }
            Ok(Box::new(editor))
        });
        let canvas = canvas.dyn_into()?;
        let options = eframe::WebOptions::default();
        runner.start(canvas, options, create).await?;
        let status = page.get_element_by_id("status").ok_or("no status")?;
        status.set_attribute("hidden", "")?;
        let root = page.document_element().ok_or("no page")?;
        root.set_attribute("data-state", "ready")?;

        // The browser test compares the picture with the one of the desktop.
        let runner = runner.clone();
        let picture = Closure::<dyn Fn() -> Option<String>>::new(move || {
            runner.app_mut::<Editor>()?.picture_hash()
        });
        Reflect::set(&window, &"lytkitPicture".into(), picture.as_ref())?;
        picture.forget();
        Ok(())
    }
}
