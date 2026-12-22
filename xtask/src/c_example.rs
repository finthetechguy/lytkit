//! Builds the C example against the C library, runs it and compares its pixels with a Rust render.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::rc::Rc;

use lytkit_format::Rgba;
use lytkit_render::{Screen, StageRenderer, Target};
use lytkit_runtime::{Binding, DarcAccessor, PlayMode, Resources, Stage};
use lytkit_testkit::fixtures;

const LAYOUT: &str = "layout";
const ANIMATION: &str = "animation";
const FRAMES: usize = 20;

pub(crate) fn run(root: &Path) -> ExitCode {
    match check(root) {
        Ok(()) => {
            println!("c-example: C render matches the Rust render");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("c-example: {e}");
            ExitCode::FAILURE
        }
    }
}

fn check(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    status(
        Command::new(cargo)
            .args(["build", "-p", "lytkit-ffi"])
            .current_dir(root),
    )?;

    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let out_dir = target.join("c-example");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let exe = out_dir.join(format!("render{}", std::env::consts::EXE_SUFFIX));
    compile(root, &target.join("debug"), &out_dir, &exe)?;

    let data = fixtures::visible_archive();
    let archive = out_dir.join("archive_LZ.bin");
    std::fs::write(&archive, &data).map_err(|e| format!("{}: {e}", archive.display()))?;
    let raw = out_dir.join("render.rgba");
    status(
        Command::new(&exe)
            .arg(&archive)
            .args([LAYOUT, ANIMATION, &FRAMES.to_string()])
            .arg(&raw),
    )?;
    let c = std::fs::read(&raw).map_err(|e| format!("{}: {e}", raw.display()))?;
    let rust = rust_render(&data).map_err(|e| e.to_string())?;
    if rust.chunks(4).all(|p| p == &rust[..4]) {
        return Err("the Rust render is empty".into());
    }
    if c.len() != rust.len() {
        return Err(format!(
            "C render has {} bytes, Rust render has {}",
            c.len(),
            rust.len()
        ));
    }
    match c.chunks(4).zip(rust.chunks(4)).position(|(a, b)| a != b) {
        Some(i) => Err(format!("C and Rust renders differ at pixel {i}")),
        None => Ok(()),
    }
}

fn rust_render(archive: &[u8]) -> Result<Vec<u8>, lytkit_runtime::Error> {
    let resources = Rc::new(Resources::new(DarcAccessor::read(archive)?));
    let mut stage = Stage::new();
    let id = stage.create(&resources, LAYOUT)?;
    let show = stage.create_animation(id, ANIMATION, &Binding::default())?;
    if let Some(a) = stage.layout_mut(id).and_then(|l| l.animation_mut(show)) {
        a.play_mode(PlayMode::Once);
    }
    for _ in 0..FRAMES {
        stage.update_all(1.0);
    }
    stage.calculate_all();
    let mut target = Target::for_screen(Screen::Top);
    target.clear(Rgba::new(32, 64, 128, 255));
    StageRenderer::new().render(&stage, id, &mut target);
    target.make_opaque();
    Ok(target.into_pixels())
}

fn compile(root: &Path, libs: &Path, out_dir: &Path, exe: &Path) -> Result<(), String> {
    let source = root.join("examples/c/render.c");
    let include = root.join("crates/ffi/include");
    if cfg!(all(windows, target_env = "msvc")) {
        let mut cmd = cc::windows_registry::find("x86_64-pc-windows-msvc", "cl.exe")
            .ok_or("cannot find `cl.exe`")?;
        cmd.args(["/nologo", "/W3", "/WX", "/MD", "/D_CRT_SECURE_NO_WARNINGS"])
            .arg("/I")
            .arg(&include)
            .arg(&source)
            .arg(libs.join("lytkit_ffi.lib"))
            .args([
                "kernel32.lib",
                "ntdll.lib",
                "userenv.lib",
                "ws2_32.lib",
                "synchronization.lib",
                "dbghelp.lib",
            ])
            .arg(format!("/Fe:{}", exe.display()))
            .current_dir(out_dir);
        return status(&mut cmd);
    }
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let system: &[&str] = if cfg!(target_os = "linux") {
        &["-lm", "-lpthread", "-ldl"]
    } else {
        &["-lm"]
    };
    status(
        Command::new(cc)
            .args(["-std=c99", "-Wall", "-Wextra", "-Werror", "-I"])
            .arg(&include)
            .arg(&source)
            .arg(libs.join("liblytkit_ffi.a"))
            .args(system)
            .arg("-o")
            .arg(exe),
    )
}

fn status(cmd: &mut Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let s = cmd
        .status()
        .map_err(|e| format!("cannot run `{name}`: {e}"))?;
    if s.success() {
        Ok(())
    } else {
        Err(format!("`{name}` failed: {s}"))
    }
}
