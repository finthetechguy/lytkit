//! Renders of System Settings screens compared with reference captures from an emulator and the console.
//!
//! Needs `LYTKIT_CORPUS` (with `settings/` and `sysfont/`) and `LYTKIT_CAPTURES` (with
//! `azahar/SystemSettings/screens/` and `hardware/SystemSettings/screens/`). Each test is skipped when
//! either is unset. Regions leave out what the files cannot know, such as text the app sets at run time;
//! text tests supply that text.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use lytkit_format::animation::Keys;
use lytkit_format::{Font, Vec2};
use lytkit_render::{ColorRounding, Scene, StageRenderer, Target};
use lytkit_runtime::{Binding, DarcAccessor, Layout, Resources, Stage};
use lytkit_testkit::{read_png, read_unzipped, require_captures, require_corpus};

/// Where the inputs live.
#[derive(Debug)]
pub struct Paths {
    /// The System Settings archives.
    pub settings: PathBuf,
    /// The system font.
    pub system_font: PathBuf,
    /// The screen captures.
    pub screens: PathBuf,
    /// Screen captures from the console itself.
    pub hardware: PathBuf,
}

impl Paths {
    /// The paths below a corpus folder and a captures folder.
    pub fn new(corpus: &Path, captures: &Path) -> Paths {
        Paths {
            settings: corpus.join("settings"),
            system_font: corpus.join("sysfont/cbf_std.bcfnt.gz"),
            screens: captures.join("azahar/SystemSettings/screens"),
            hardware: captures.join("hardware/SystemSettings/screens"),
        }
    }
}

/// One layout of a scene: archive, layout, offset, and text to set in its text boxes.
type LayerSpec = (
    &'static str,
    &'static str,
    f32,
    f32,
    &'static [(&'static str, &'static str)],
);

/// A capture and how to rebuild it: an optional capture to draw over, the size and the layouts.
struct SceneSpec {
    capture: &'static str,
    under: Option<&'static str>,
    size: (usize, usize),
    layers: &'static [LayerSpec],
}

const MAIN_BOTTOM: SceneSpec = SceneSpec {
    capture: "main_bottom.png",
    under: None,
    size: (320, 240),
    layers: &[
        ("base_LZ.bin", "Bg_D_00", 0.0, 0.0, &[]),
        ("button_LZ.bin", "I_TopLTs", -74.0, 43.0, &[]),
        ("button_LZ.bin", "I_TopRTs", 74.0, 43.0, &[]),
        ("button_LZ.bin", "I_TopLBs", -74.0, -42.0, &[]),
        ("button_LZ.bin", "I_TopRBs", 74.0, -42.0, &[]),
        ("base_LZ.bin", "TopBase_D_00", 0.0, 0.0, &[]),
    ],
};

const MAIN_TOP: SceneSpec = SceneSpec {
    capture: "main_top.png",
    under: None,
    size: (400, 240),
    layers: &[
        ("base_LZ.bin", "Bg_U_00", 0.0, 0.0, &[]),
        ("up_LZ.bin", "TopText_U_00", 0.0, 0.0, &[]),
        ("hud_LZ.bin", "HudMset_00", 0.0, 0.0, &[]),
    ],
};

const DIALOG: SceneSpec = SceneSpec {
    capture: "dialog_bottom.png",
    under: Some("parental_bottom.png"),
    size: (320, 240),
    layers: &[
        ("dialog_LZ.bin", "DlgMask_D_00", 0.0, 0.0, &[]),
        ("dialog_LZ.bin", "Dialog_D_01", 0.0, 0.0, &[]),
    ],
};

const DATA_MANAGEMENT: SceneSpec = SceneSpec {
    capture: "datamgmt_bottom.png",
    under: None,
    size: (320, 240),
    layers: &[
        ("base_LZ.bin", "Bg_D_00", 0.0, 0.0, &[]),
        ("layout_LZ.bin", "SMngTop_D_00", 0.0, 0.0, &[]),
        ("button_LZ.bin", "B_SMngCTRO", -68.0, 64.0, &[]),
        ("button_LZ.bin", "B_SMngDSiO", 80.0, 64.0, &[]),
        ("base_LZ.bin", "Base_D_00", 0.0, 0.0, &[]),
    ],
};

const OTHER_BOTTOM: SceneSpec = SceneSpec {
    capture: "other_bottom.png",
    under: None,
    size: (320, 240),
    layers: &[
        ("base_LZ.bin", "Bg_D_00", 0.0, 0.0, &[]),
        ("layout_LZ.bin", "BasicTop_D_00", 0.0, 0.0, &[]),
        ("button_LZ.bin", "I_User", 0.0, 49.0, &[]),
        ("button_LZ.bin", "I_Date", 0.0, 1.0, &[]),
        ("button_LZ.bin", "I_Touch", 0.0, -47.0, &[]),
        ("base_LZ.bin", "Base_D_00", 0.0, 0.0, &[]),
    ],
};

/// Regions without text: (scene, what, x, y, width, height). Each must be within 2 levels everywhere.
const REGIONS: &[(&str, &str, usize, usize, usize, usize)] = &[
    (
        "main_bottom",
        "background vertical gradient",
        0,
        36,
        12,
        160,
    ),
    ("main_bottom", "Internet button icon", 64, 36, 44, 26),
    (
        "main_bottom",
        "Parental Controls button icon",
        212,
        36,
        44,
        26,
    ),
    ("main_bottom", "button drop shadows", 14, 112, 292, 10),
    ("main_bottom", "button side shadows and caps", 12, 40, 8, 70),
    (
        "main_bottom",
        "close bar left of the label",
        4,
        204,
        100,
        36,
    ),
    ("main_top", "panel window and wrench", 16, 52, 368, 88),
    ("main_top", "dotted lines", 0, 36, 400, 10),
    ("main_top", "lower line and background", 0, 190, 200, 20),
    ("main_top", "network bar left end", 28, 3, 22, 14),
    ("dialog", "dim mask and dialog shadow", 0, 0, 320, 8),
    ("dialog", "dialog shadow sides", 0, 40, 10, 150),
    ("dialog", "dialog body and border", 10, 10, 300, 12),
    (
        "dialog",
        "button base with inherited alpha",
        20,
        196,
        110,
        34,
    ),
    ("datamgmt", "system data button", 8, 20, 138, 70),
    ("datamgmt", "DSiWare button", 156, 20, 130, 70),
    ("other_bottom", "list panel", 20, 44, 24, 150),
    (
        "other_bottom",
        "profile button cap and icon",
        22,
        50,
        50,
        44,
    ),
    ("other_bottom", "button shadows", 60, 92, 200, 8),
];

const MAX_DELTA: i32 = 2;

/// x, y, width and height in pixels.
type Region = (usize, usize, usize, usize);

/// Fonts the text scenes use, both supplied by the caller as on the console.
struct Fonts {
    system: Arc<Font>,
    hud: Arc<Font>,
}

impl Fonts {
    fn load(paths: &Paths) -> Fonts {
        let read = |p: &Path| {
            Arc::new(
                Font::read(&read_unzipped(p)).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
            )
        };
        Fonts {
            system: read(&paths.system_font),
            hud: read(&paths.settings.join("font/Hud_JP.bcfnt")),
        }
    }
}

fn render(paths: &Paths, spec: &SceneSpec, fonts: Option<&Fonts>) -> Target {
    render_with(paths, spec, fonts, ColorRounding::Nearest)
}

fn render_with(
    paths: &Paths,
    spec: &SceneSpec,
    fonts: Option<&Fonts>,
    rounding: ColorRounding,
) -> Target {
    let mut resources = BTreeMap::new();
    for (archive, ..) in spec.layers {
        resources.entry(*archive).or_insert_with(|| {
            let path = paths.settings.join(archive);
            let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let res = Resources::new(DarcAccessor::read(&data).expect("archive reads"));
            if let Some(f) = fonts {
                res.set_system_font(Some(f.system.clone()));
                res.register_font("Hud.bcfnt", f.hud.clone());
            }
            res
        });
    }
    let mut target = match spec.under {
        Some(under) => {
            let (w, h, px) = read_png(&paths.screens.join(under));
            Target::from_rgba(w, h, px).expect("capture size")
        }
        None => Target::new(spec.size.0, spec.size.1),
    };
    let mut scene = Scene::new();
    scene.color_rounding = rounding;
    if spec.under.is_some() {
        scene.clear = None;
    }
    for (archive, name, x, y, texts) in spec.layers {
        let res = &resources[archive];
        let mut layout = Layout::create(res, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (pane, text) in *texts {
            layout
                .find_pane_mut(pane)
                .and_then(|p| p.text_mut())
                .unwrap_or_else(|| panic!("{name}: no text box {pane}"))
                .set_text(text);
        }
        scene.push(layout, res, Vec2::new(*x, *y));
    }
    scene.render(&mut target);
    target
}

/// Largest and mean difference of the colour channels in a region.
fn compare(ours: &Target, capture: &[u8], x: usize, y: usize, w: usize, h: usize) -> (i32, f64) {
    let (mut max, mut sum, mut n) = (0, 0i64, 0i64);
    for yy in y..y + h {
        for xx in x..x + w {
            let o = (yy * ours.width() + xx) * 4;
            for c in 0..3 {
                let d = (i32::from(ours.pixels()[o + c]) - i32::from(capture[o + c])).abs();
                max = max.max(d);
                sum += i64::from(d);
                n += 1;
            }
        }
    }
    (max, sum as f64 / n as f64)
}

fn capture(paths: &Paths, name: &str) -> Vec<u8> {
    read_png(&paths.screens.join(name)).2
}

/// Regions without text. Returns a line for each region over the limit.
pub fn check_regions(paths: &Paths) -> Vec<String> {
    let scenes = [
        ("main_bottom", &MAIN_BOTTOM),
        ("main_top", &MAIN_TOP),
        ("dialog", &DIALOG),
        ("datamgmt", &DATA_MANAGEMENT),
        ("other_bottom", &OTHER_BOTTOM),
    ];
    let mut failures = Vec::new();
    for (name, spec) in scenes {
        let ours = render(paths, spec, None);
        let cap = capture(paths, spec.capture);
        for (_, what, x, y, w, h) in REGIONS.iter().filter(|r| r.0 == name) {
            let (max, mean) = compare(&ours, &cap, *x, *y, *w, *h);
            if max > MAX_DELTA {
                failures.push(format!("{name} {what}: max {max}, mean {mean:.3}"));
            }
        }
    }
    failures
}

/// Adds a line to `failures` when a region's largest difference or mean is over its limit.
fn check(
    failures: &mut Vec<String>,
    what: &str,
    ours: &Target,
    cap: &[u8],
    r: Region,
    max_limit: Option<i32>,
    mean_limit: f64,
) {
    let (max, mean) = compare(ours, cap, r.0, r.1, r.2, r.3);
    if max_limit.is_some_and(|m| max > m) || mean > mean_limit {
        failures.push(format!("{what}: max {max}, mean {mean:.3}"));
    }
}

/// Text the app sets at run time, drawn with the system font and the app's own font.
///
/// The title must be within 3 levels everywhere. The other regions are held to a mean, because the
/// captures differ at a few anti-aliased glyph edges, and a glyph one pixel off moves the mean far more.
pub fn check_text(paths: &Paths) -> Vec<String> {
    let fonts = Fonts::load(paths);
    let mut failures = Vec::new();

    let top = SceneSpec {
        layers: &[
            ("base_LZ.bin", "Bg_U_00", 0.0, 0.0, &[]),
            (
                "up_LZ.bin",
                "TopText_U_00",
                0.0,
                0.0,
                &[
                    ("TextBoxTitle_00", "System Settings"),
                    ("T_ver_00", "Ver. 11.17.0-50E"),
                ],
            ),
            (
                "hud_LZ.bin",
                "HudMset_00",
                0.0,
                0.0,
                &[
                    ("T_Date_00", "22/09 (Tue)"),
                    ("T_TimeL_00", "20"),
                    ("T_TimeC_00", ":"),
                    ("T_TimeR_00", "31"),
                    ("T_NetMode_00", "Internet"),
                ],
            ),
        ],
        ..MAIN_TOP
    };
    let ours = render(paths, &top, Some(&fonts));
    let cap = capture(paths, top.capture);
    check(
        &mut failures,
        "title",
        &ours,
        &cap,
        (100, 140, 200, 40),
        Some(3),
        1.0,
    );
    check(
        &mut failures,
        "date and time",
        &ours,
        &cap,
        (220, 0, 150, 20),
        None,
        0.5,
    );
    check(
        &mut failures,
        "version line",
        &ours,
        &cap,
        (220, 205, 175, 25),
        None,
        0.5,
    );

    let bottom = SceneSpec {
        layers: &[
            ("base_LZ.bin", "Bg_D_00", 0.0, 0.0, &[]),
            (
                "button_LZ.bin",
                "I_TopLTs",
                -74.0,
                43.0,
                &[("TextBox_00", "Internet\nSettings")],
            ),
            (
                "button_LZ.bin",
                "I_TopRTs",
                74.0,
                43.0,
                &[("TextBox_00", "Parental\nControls")],
            ),
            (
                "button_LZ.bin",
                "I_TopLBs",
                -74.0,
                -42.0,
                &[("TextBox_00", "Data\nManagement")],
            ),
            (
                "button_LZ.bin",
                "I_TopRBs",
                74.0,
                -42.0,
                &[("TextBox_00", "Other Settings")],
            ),
            ("base_LZ.bin", "TopBase_D_00", 0.0, 0.0, &[]),
        ],
        ..MAIN_BOTTOM
    };
    let ours = render(paths, &bottom, Some(&fonts));
    let cap = capture(paths, bottom.capture);
    for (what, r) in [
        ("Internet Settings label", (30, 60, 110, 55)),
        ("Parental Controls label", (178, 60, 110, 55)),
        ("Data Management label", (25, 145, 120, 55)),
        ("Other Settings label", (170, 160, 130, 30)),
    ] {
        check(&mut failures, what, &ours, &cap, r, None, 1.0);
    }

    const MESSAGE: &str = "If you forget your PIN and\nthe answer to your secret\nquestion, you will be unable\nto remove Parental Controls\nrestrictions without first\nobtaining a master key.";
    let dialog = SceneSpec {
        layers: &[
            ("dialog_LZ.bin", "DlgMask_D_00", 0.0, 0.0, &[]),
            (
                "dialog_LZ.bin",
                "Dialog_D_01",
                0.0,
                0.0,
                &[
                    ("TextBoxDialog_00", MESSAGE),
                    ("TextBox_00", "OK"),
                    ("TextBoxShdw_00", "OK"),
                ],
            ),
        ],
        ..DIALOG
    };
    let blank = SceneSpec {
        layers: &[
            ("dialog_LZ.bin", "DlgMask_D_00", 0.0, 0.0, &[]),
            (
                "dialog_LZ.bin",
                "Dialog_D_01",
                0.0,
                0.0,
                &[
                    ("TextBoxDialog_00", ""),
                    ("TextBox_00", ""),
                    ("TextBoxShdw_00", ""),
                ],
            ),
        ],
        ..DIALOG
    };
    let ours = render(paths, &dialog, Some(&fonts));
    let without = render(paths, &blank, Some(&fonts));
    let cap = capture(paths, dialog.capture);
    for (what, r) in [
        ("dialog message", (30, 30, 260, 140)),
        ("OK label", (130, 192, 60, 26)),
    ] {
        check(&mut failures, what, &ours, &cap, r, None, 1.0);
        let (_, drawn) = compare(&ours, &cap, r.0, r.1, r.2, r.3);
        let (_, missing) = compare(&without, &cap, r.0, r.1, r.2, r.3);
        if drawn * 3.0 >= missing {
            failures.push(format!(
                "{what}: mean {drawn:.3} is not clearly better than no text ({missing:.3})"
            ));
        }
    }
    failures
}

/// The top screen with `edit` applied to `TopText_U_00` before drawing.
fn top_with(paths: &Paths, edit: &dyn Fn(&Resources, &mut Layout)) -> Target {
    let load = |name: &str| {
        let data = std::fs::read(paths.settings.join(name)).expect("archive exists");
        Resources::new(DarcAccessor::read(&data).expect("archive reads"))
    };
    let (base, up) = (load("base_LZ.bin"), load("up_LZ.bin"));
    let mut top = Layout::create(&up, "TopText_U_00").expect("layout exists");
    edit(&up, &mut top);
    let mut scene = Scene::new();
    scene.push(
        Layout::create(&base, "Bg_U_00").expect("layout exists"),
        &base,
        Vec2::default(),
    );
    scene.push(top, &up, Vec2::default());
    let mut target = Target::new(400, 240);
    scene.render(&mut target);
    target
}

/// Texture transforms changed in place, against captures of the same change on the console: translation
/// direction, no flip of t, the rotation sign and the centre pivot.
pub fn check_texture_srt(paths: &Paths) -> Vec<String> {
    let mut failures = Vec::new();
    let translated = top_with(paths, &|_, l| {
        l.find_material_mut("UpLine_00").expect("material").tex_srts[0]
            .translate
            .y = 0.25;
        l.find_material_mut("UpLine_01").expect("material").tex_srts[0]
            .translate
            .x = 0.25;
    });
    let turned = top_with(paths, &|_, l| {
        l.find_material_mut("IconTop_00")
            .expect("material")
            .tex_srts[0]
            .rotate = 30.0;
        l.find_material_mut("UpLine_00").expect("material").tex_srts[0]
            .scale
            .x = 2.0;
    });
    for (what, ours, cap, r) in [
        (
            "translate t",
            &translated,
            "srt_translate_top.png",
            (0, 34, 400, 14),
        ),
        (
            "translate s",
            &translated,
            "srt_translate_top.png",
            (0, 188, 400, 14),
        ),
        (
            "scale s",
            &turned,
            "srt_rotate_scale_top.png",
            (0, 34, 400, 14),
        ),
        (
            "rotate",
            &turned,
            "srt_rotate_scale_top.png",
            (150, 55, 100, 70),
        ),
    ] {
        let (max, mean) = compare(ours, &capture(paths, cap), r.0, r.1, r.2, r.3);
        if max > MAX_DELTA {
            failures.push(format!("{what}: max {max}, mean {mean:.3}"));
        }
    }
    failures
}

/// An animation still: the wrench's highlight texture pinned in view by zeroing its texture
/// translation keys, posed at frame 370. Its last TEV stage reads the alpha of a constant colour.
pub fn check_posed_still(paths: &Paths) -> Vec<String> {
    let ours = top_with(paths, &|res, l| {
        let mut anim = (*res
            .animation("TopText_U_00_IconLoop.bclan")
            .expect("animation"))
        .clone();
        let entry = anim
            .info_mut()
            .and_then(|i| {
                i.entries
                    .iter_mut()
                    .find(|e| e.name.to_str() == "IconTop_00")
            })
            .expect("entry");
        let tag = entry
            .tags
            .iter_mut()
            .find(|t| &t.magic == b"CLTS")
            .expect("tag");
        let track = tag
            .tracks
            .iter_mut()
            .find(|t| t.target == 1)
            .expect("track");
        match &mut track.keys {
            Keys::Hermite(keys) => keys.iter_mut().for_each(|k| k.value = 0.0),
            Keys::Step(keys) | Keys::Constant(keys) => keys.iter_mut().for_each(|k| k.value = 0),
        }
        let i = l
            .add_animation(Arc::new(anim), "TopText_U_00_IconLoop", &Binding::default())
            .expect("binds");
        l.animation_mut(i).unwrap().stop();
        l.animation_mut(i).unwrap().set_frame(370.0);
        l.update(0.0);
    });
    let (max, mean) = compare(
        &ours,
        &capture(paths, "reflex_pinned_top.png"),
        158,
        61,
        84,
        84,
    );
    if max > MAX_DELTA {
        return vec![format!("pinned highlight: max {max}, mean {mean:.3}")];
    }
    Vec::new()
}

/// Regions without text against console captures. Truncated vertex colours must come closer than
/// nearest rounding overall, be no worse in any region, and stay within 7 levels everywhere.
pub fn check_hardware(paths: &Paths) -> Vec<String> {
    let scenes = [
        ("main_bottom", &MAIN_BOTTOM),
        ("main_top", &MAIN_TOP),
        ("datamgmt", &DATA_MANAGEMENT),
        ("other_bottom", &OTHER_BOTTOM),
    ];
    let mut failures = Vec::new();
    let (mut nearest_total, mut truncated_total) = (0.0, 0.0);
    for (name, spec) in scenes {
        let cap = read_png(&paths.hardware.join(format!("{name}.png"))).2;
        let nearest = render_with(paths, spec, None, ColorRounding::Nearest);
        let truncated = render_with(paths, spec, None, ColorRounding::Truncate);
        for (_, what, x, y, w, h) in REGIONS.iter().filter(|r| r.0 == name) {
            let (_, near_mean) = compare(&nearest, &cap, *x, *y, *w, *h);
            let (max, mean) = compare(&truncated, &cap, *x, *y, *w, *h);
            nearest_total += near_mean;
            truncated_total += mean;
            if max > 7 || mean > near_mean + 0.01 {
                failures.push(format!(
                    "{name} {what}: max {max}, mean {mean:.3} (nearest {near_mean:.3})"
                ));
            }
        }
    }
    if truncated_total >= nearest_total {
        failures.push(format!(
            "truncation is not closer overall: {truncated_total:.3} vs {nearest_total:.3}"
        ));
    }
    failures
}

/// The other settings screen with its buttons attached to the panes of the list. Returns a line for each
/// region over the limit, and one if attaching gives other pixels than placing by offset.
pub fn check_attached(paths: &Paths) -> Vec<String> {
    let load = |name: &str| {
        let data = std::fs::read(paths.settings.join(name)).expect("archive exists");
        Rc::new(Resources::new(
            DarcAccessor::read(&data).expect("archive reads"),
        ))
    };
    let (base, layouts, buttons) = (
        load("base_LZ.bin"),
        load("layout_LZ.bin"),
        load("button_LZ.bin"),
    );
    let mut stage = Stage::new();
    let back = stage.create(&base, "Bg_D_00").expect("layout exists");
    let page = stage
        .create(&layouts, "BasicTop_D_00")
        .expect("layout exists");
    let front = stage.create(&base, "Base_D_00").expect("layout exists");
    for (name, pane) in [
        ("I_User", "N_I_Button_00"),
        ("I_Date", "N_I_Button_01"),
        ("I_Touch", "N_I_Button_02"),
    ] {
        let button = stage.create(&buttons, name).expect("layout exists");
        stage.attach_to(button, page, pane).expect("pane exists");
    }
    stage.calculate_all();
    let mut ours = Target::new(320, 240);
    ours.clear(lytkit_format::Rgba::new(0, 0, 0, 255));
    let mut renderer = StageRenderer::new();
    for id in [back, page, front] {
        renderer.render(&stage, id, &mut ours);
    }
    ours.make_opaque();

    let mut failures = Vec::new();
    let cap = capture(paths, OTHER_BOTTOM.capture);
    for (_, what, x, y, w, h) in REGIONS.iter().filter(|r| r.0 == "other_bottom") {
        let (max, mean) = compare(&ours, &cap, *x, *y, *w, *h);
        if max > MAX_DELTA {
            failures.push(format!("{what}: max {max}, mean {mean:.3}"));
        }
    }
    let placed = render(paths, &OTHER_BOTTOM, None);
    let (max, mean) = compare(&ours, placed.pixels(), 0, 0, 320, 240);
    if max > 0 {
        failures.push(format!("placed by offset: max {max}, mean {mean:.3}"));
    }
    failures
}

fn paths(corpus: &Path, captures: &Path) -> Paths {
    Paths::new(corpus, captures)
}

#[test]
fn regions_match_captures() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_regions(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn attached_scene_matches_capture() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_attached(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn text_matches_captures() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_text(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn texture_srt_matches_captures() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_texture_srt(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn posed_still_matches_capture() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_posed_still(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn truncated_colours_match_the_console() {
    let corpus = require_corpus!();
    let captures = require_captures!();
    let failures = check_hardware(&paths(&corpus, &captures));
    assert!(failures.is_empty(), "{failures:#?}");
}
