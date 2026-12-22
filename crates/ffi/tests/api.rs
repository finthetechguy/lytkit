//! The C interface on the synthetic archive.

use std::ffi::{CStr, c_char};
use std::ptr;

use lytkit_ffi::*;
use lytkit_testkit::fixtures;

fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

fn text(p: *const c_char) -> String {
    assert!(!p.is_null());
    unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned()
}

/// A stage with `count` copies of the fixture layout. The archive is freed, as the stage keeps its files.
fn stage(count: u32) -> *mut LytkitStage {
    let data = fixtures::visible_archive();
    let (mut archive, mut stage) = (ptr::null_mut(), ptr::null_mut());
    unsafe {
        assert_eq!(
            lytkit_archive_load(data.as_ptr(), data.len(), &mut archive),
            LYTKIT_OK
        );
        assert_eq!(lytkit_stage_new(&mut stage), LYTKIT_OK);
        for want in 1..=count {
            let mut layout = 0;
            assert_eq!(
                lytkit_layout_create(stage, archive, c"layout".as_ptr(), &mut layout),
                LYTKIT_OK
            );
            assert_eq!(layout, want);
        }
        lytkit_archive_free(archive);
    }
    stage
}

fn pane(stage: *mut LytkitStage, layout: LytkitLayout, name: &CStr) -> LytkitPane {
    let mut out = LytkitPane::default();
    let status = unsafe { lytkit_pane_get(stage, layout, name.as_ptr(), &mut out) };
    assert_eq!(status, LYTKIT_OK);
    out
}

fn render(stage: *mut LytkitStage, layout: LytkitLayout, options: &LytkitRenderOptions) -> Vec<u8> {
    let mut pixels = vec![0; 400 * 240 * 4];
    let status = unsafe {
        lytkit_stage_render(
            stage,
            layout,
            options,
            pixels.as_mut_ptr(),
            pixels.len(),
            400,
            240,
        )
    };
    assert_eq!(status, LYTKIT_OK);
    pixels
}

#[test]
fn bad_input_gives_errors() {
    let mut archive = ptr::null_mut();
    unsafe {
        assert_eq!(
            lytkit_archive_load(b"nope".as_ptr(), 4, &mut archive),
            LYTKIT_ERROR_INVALID_FILE
        );
        assert!(archive.is_null());
        assert!(!text(lytkit_last_error()).is_empty());
        assert_eq!(
            lytkit_archive_load(ptr::null(), 4, &mut archive),
            LYTKIT_ERROR_NULL_POINTER
        );
        assert_eq!(lytkit_stage_new(ptr::null_mut()), LYTKIT_ERROR_NULL_POINTER);
        assert_eq!(
            lytkit_stage_update(ptr::null_mut(), 1.0),
            LYTKIT_ERROR_NULL_POINTER
        );
        assert!(!lytkit_stage_poll_event(ptr::null_mut(), ptr::null_mut()));
        lytkit_archive_free(ptr::null_mut());
        lytkit_stage_free(ptr::null_mut());
        assert_eq!(text(lytkit_status_string(LYTKIT_OK)), "ok");
        assert_eq!(text(lytkit_status_string(99)), "unknown status");

        let s = stage(1);
        for layout in [0, 2, u32::MAX] {
            assert_eq!(
                lytkit_layout_set_offset(s, layout, 0.0, 0.0),
                LYTKIT_ERROR_NOT_FOUND
            );
        }
        assert_eq!(
            lytkit_pane_set_visible(s, 1, c"nope".as_ptr(), true),
            LYTKIT_ERROR_NOT_FOUND
        );
        assert!(text(lytkit_last_error()).contains("nope"));
        assert_eq!(
            lytkit_pane_set_visible(s, 1, c"\xff".as_ptr(), true),
            LYTKIT_ERROR_INVALID_ARGUMENT
        );
        assert_eq!(
            lytkit_text_set(s, 1, c"P_Picture".as_ptr(), c"x".as_ptr()),
            LYTKIT_ERROR_NOT_FOUND
        );
        assert_eq!(
            lytkit_stage_update(s, f32::NAN),
            LYTKIT_ERROR_INVALID_ARGUMENT
        );
        assert_eq!(lytkit_button_reset(s, 1, true), LYTKIT_ERROR_NOT_FOUND);
        let mut pixels = [0u8; 16];
        for (len, w, h) in [(16, 3, 1), (16, 0, 4), (16, 5000, 1)] {
            assert_eq!(
                lytkit_stage_render(s, 0, ptr::null(), pixels.as_mut_ptr(), len, w, h),
                LYTKIT_ERROR_INVALID_ARGUMENT
            );
        }
        lytkit_stage_free(s);
    }
}

#[test]
fn panes_text_and_materials() {
    let s = stage(1);
    unsafe {
        let (mut w, mut h) = (0.0, 0.0);
        assert_eq!(lytkit_layout_get_size(s, 1, &mut w, &mut h), LYTKIT_OK);
        assert_eq!((w, h), (400.0, 240.0));

        let name = c"P_Picture";
        let mut state = pane(s, 1, name);
        assert_eq!(state.size, [64.0, 64.0]);
        assert!(state.visible);
        state.translate = [1.0, 2.0, 3.0];
        state.vertex_colors[3].g = 7;
        assert_eq!(lytkit_pane_set(s, 1, name.as_ptr(), &state), LYTKIT_OK);
        assert_eq!(pane(s, 1, name), state);
        lytkit_pane_set_visible(s, 1, name.as_ptr(), false);
        lytkit_pane_set_alpha(s, 1, name.as_ptr(), 9);
        lytkit_pane_set_translate(s, 1, name.as_ptr(), 4.0, 5.0, 6.0);
        let now = pane(s, 1, name);
        assert_eq!(
            (now.visible, now.alpha, now.translate),
            (false, 9, [4.0, 5.0, 6.0])
        );

        let options = lytkit_render_options_default();
        let grey = LytkitColor {
            r: 90,
            g: 90,
            b: 90,
            a: 255,
        };
        assert_eq!(
            lytkit_material_set_colors(s, 1, c"T_Text".as_ptr(), grey, grey),
            LYTKIT_OK
        );
        let before = render(s, 0, &options);
        assert_eq!(
            lytkit_text_set(s, 1, c"T_Text".as_ptr(), c"0123".as_ptr()),
            LYTKIT_OK
        );
        let after = render(s, 0, &options);
        assert_eq!(
            lytkit_text_set_utf16(
                s,
                1,
                c"T_Text".as_ptr(),
                [0x30, 0x31, 0x32, 0x33].as_ptr(),
                4
            ),
            LYTKIT_OK
        );
        assert!(render(s, 0, &options) == after);
        assert!(before != after);

        let set = |map, file: &CStr| {
            lytkit_material_set_texture(s, 1, c"W_Window".as_ptr(), map, file.as_ptr())
        };
        assert_eq!(set(0, c"texture_00.bclim"), LYTKIT_OK);
        assert_eq!(set(1, c"texture_00.bclim"), LYTKIT_ERROR_NOT_FOUND);
        assert_eq!(set(0, c"missing.bclim"), LYTKIT_ERROR_NOT_FOUND);
        lytkit_stage_free(s);
    }
}

#[test]
fn fonts_can_be_supplied() {
    let (data, font) = (fixture("archive_LZ.bin"), fixture("font.bcfnt"));
    let mut archive = ptr::null_mut();
    unsafe {
        lytkit_archive_load(data.as_ptr(), data.len(), &mut archive);
        for name in [ptr::null(), c"other.bcfnt".as_ptr()] {
            assert_eq!(
                lytkit_archive_set_font(archive, name, font.as_ptr(), font.len()),
                LYTKIT_OK
            );
            assert_eq!(
                lytkit_archive_set_font(archive, name, data.as_ptr(), data.len()),
                LYTKIT_ERROR_INVALID_FILE
            );
        }
        lytkit_archive_free(archive);
    }
}

#[test]
fn animations_play_and_finish() {
    let s = stage(1);
    unsafe {
        let mut anim = 0;
        let create = |group: *const c_char, out| {
            lytkit_animation_create(s, 1, c"animation".as_ptr(), group, out)
        };
        assert_eq!(
            create(c"G_Nope".as_ptr(), &mut anim),
            LYTKIT_ERROR_NOT_FOUND
        );
        assert_eq!(create(ptr::null(), &mut anim), LYTKIT_OK);
        assert_eq!(
            lytkit_animation_play(s, 1, anim, 77),
            LYTKIT_ERROR_INVALID_ARGUMENT
        );
        assert_eq!(
            lytkit_animation_play(s, 1, anim, LYTKIT_PLAY_DEFAULT),
            LYTKIT_OK
        );
        let (mut layout, mut done) = (0, 0);
        let mut updates = 0;
        while !lytkit_stage_poll_finished(s, &mut layout, &mut done) {
            assert_eq!(lytkit_stage_update(s, 1.0), LYTKIT_OK);
            updates += 1;
            assert!(updates < 100);
        }
        assert_eq!((layout, done, updates), (1, anim, 31));
        assert_eq!(pane(s, 1, c"P_Picture").translate[0], 100.0);

        lytkit_animation_set_frame(s, 1, anim, 0.0);
        let (mut frame, mut playing) = (9.0, true);
        lytkit_animation_get(s, 1, anim, &mut frame, &mut playing);
        assert_eq!((frame, playing), (0.0, false));
        lytkit_stage_update(s, 0.0);
        assert_eq!(pane(s, 1, c"P_Picture").translate[0], -100.0);
        assert_eq!(lytkit_animation_stop(s, 1, anim), LYTKIT_OK);
        assert_eq!(lytkit_animation_destroy(s, 1, anim), LYTKIT_OK);
        assert_eq!(lytkit_animation_destroy(s, 1, anim), LYTKIT_ERROR_NOT_FOUND);
        lytkit_stage_free(s);
    }
}

#[test]
fn buttons_report_events() {
    let s = stage(2);
    unsafe {
        // Every pane upright and centred, so the hit pane covers the middle of the screen.
        for layout in [1, 2] {
            for name in [c"RootPane", c"P_Picture", c"B_Hit"] {
                let mut p = pane(s, layout, name);
                p.translate = [0.0; 3];
                p.rotate = [0.0; 3];
                lytkit_pane_set(s, layout, name.as_ptr(), &p);
            }
        }
        lytkit_layout_set_offset(s, 2, 100.0, 0.0);
        let (mut ok, mut toggle) = (0, 0);
        assert_eq!(lytkit_button_add(s, 1, &mut ok), LYTKIT_OK);
        assert_eq!(
            lytkit_button_add_as(s, 2, 9, c"x".as_ptr(), &mut toggle),
            LYTKIT_ERROR_INVALID_ARGUMENT
        );
        assert_eq!(
            lytkit_button_add_as(s, 2, LYTKIT_BUTTON_TOGGLE, c"x".as_ptr(), &mut toggle),
            LYTKIT_OK
        );

        let step = |input: LytkitInput| {
            assert_eq!(lytkit_stage_input(s, &input), LYTKIT_OK);
            lytkit_stage_update(s, 1.0);
            let mut events = Vec::new();
            let mut event = LytkitEvent::default();
            while lytkit_stage_poll_event(s, &mut event) {
                events.push((event.button, event.kind));
            }
            events
        };
        let state = |b| {
            let mut out = 99;
            assert_eq!(lytkit_button_get_state(s, b, &mut out), LYTKIT_OK);
            out
        };
        let none = LytkitInput::default();
        let touch = |x| LytkitInput {
            touching: true,
            touch_x: x,
            touch_y: 120,
            ..none
        };
        assert_eq!(step(touch(160)), [(ok, LYTKIT_EVENT_PRESSED)]);
        assert_eq!(state(ok), LYTKIT_STATE_PRESSED);
        assert_eq!(step(none), [(ok, LYTKIT_EVENT_RELEASED)]);
        assert_eq!(step(none), [(ok, LYTKIT_EVENT_CLICKED)]);
        assert_eq!(state(ok), LYTKIT_STATE_DECIDED);
        assert_eq!(lytkit_button_reset(s, ok, true), LYTKIT_OK);

        lytkit_button_set_radio_group(s, toggle, 3);
        lytkit_button_set_checked(s, toggle, true, false);
        assert_eq!(state(toggle), LYTKIT_STATE_CHECKED);
        lytkit_button_set_invalid(s, ok, true, true);
        assert_eq!(step(touch(160)), [(ok, LYTKIT_EVENT_REJECTED)]);
        step(none);
        lytkit_button_set_invalid(s, ok, false, false);
        lytkit_button_set_enabled(s, ok, false);
        assert!(step(touch(160)).is_empty());
        step(none);
        lytkit_button_set_enabled(s, ok, true);

        assert_eq!(lytkit_stage_set_focus(s, ok), LYTKIT_OK);
        assert_eq!(state(ok), LYTKIT_STATE_FOCUSED);
        let decide = LytkitInput {
            pressed: 1,
            held: 1,
            ..none
        };
        assert_eq!(step(decide), [(ok, LYTKIT_EVENT_RELEASED)]);
        assert_eq!(lytkit_stage_set_focus(s, 0), LYTKIT_OK);

        // Removing a layout removes its button.
        assert_eq!(lytkit_layout_remove(s, 1), LYTKIT_OK);
        assert_eq!(lytkit_button_remove(s, ok), LYTKIT_ERROR_NOT_FOUND);
        assert_eq!(lytkit_button_remove(s, toggle), LYTKIT_OK);
        lytkit_stage_free(s);
    }
}

#[test]
fn renders_and_attaches() {
    let s = stage(2);
    unsafe {
        let mut options = lytkit_render_options_default();
        options.clear_color = LytkitColor {
            r: 32,
            g: 64,
            b: 128,
            a: 255,
        };
        let one = render(s, 1, &options);
        assert!(one.chunks(4).any(|p| p != [32, 64, 128, 255]));
        assert!(one.chunks(4).all(|p| p[3] == 255));

        // Drawing the second layout over the first is the same as drawing all.
        let all = render(s, 0, &options);
        let mut over = one.clone();
        let keep = LytkitRenderOptions {
            clear: false,
            ..options
        };
        assert_eq!(
            lytkit_stage_render(s, 2, &keep, over.as_mut_ptr(), over.len(), 400, 240),
            LYTKIT_OK
        );
        assert!(over == all);

        assert_eq!(
            lytkit_layout_attach(s, 2, 1, c"nope".as_ptr()),
            LYTKIT_ERROR_NOT_FOUND
        );
        assert_eq!(lytkit_layout_attach(s, 2, 1, c"N_Part".as_ptr()), LYTKIT_OK);
        assert_eq!(
            lytkit_layout_attach(s, 1, 2, c"N_Part".as_ptr()),
            LYTKIT_ERROR_INVALID_ARGUMENT
        );
        let attached = render(s, 1, &options);
        assert!(attached != one);
        assert!(render(s, 0, &options) == attached);
        assert_eq!(lytkit_layout_detach(s, 2), LYTKIT_OK);
        assert!(render(s, 1, &options) == one);

        // The panes sit at Z = 0, so an eye changes nothing until one is raised.
        options.eye = LYTKIT_EYE_LEFT;
        options.slider = 1.0;
        assert!(render(s, 1, &options) == one);
        lytkit_pane_set_translate(s, 1, c"W_Window".as_ptr(), 100.0, 10.0, 30.0);
        let left = render(s, 1, &options);
        options.eye = LYTKIT_EYE_RIGHT;
        assert!(render(s, 1, &options) != left);
        lytkit_stage_free(s);
    }
}
