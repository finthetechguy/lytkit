//! C interface to the layout runtime.
//!
//! Every pointer passed in must be null or valid for the access its function describes, and every string
//! is UTF-8 with a zero at the end. Handles are numbers, and zero is no handle. An archive and the stages
//! that use it must stay on one thread.
//!
//! The header is `include/lytkit.h`. A call returns a [`LytkitStatus`], and [`lytkit_last_error`] gives the
//! message of the last failure on the calling thread.
//!
//! # Example
//!
//! ```c
//! LytkitArchive *archive = NULL;
//! LytkitStage *stage = NULL;
//! LytkitLayout layout = 0;
//! LytkitAnimation show = 0;
//! static uint8_t pixels[400 * 240 * 4];
//!
//! lytkit_archive_load(data, len, &archive);
//! lytkit_stage_new(&stage);
//! lytkit_layout_create(stage, archive, "Menu", &layout);
//! lytkit_archive_free(archive); /* the stage keeps its own reference */
//! lytkit_text_set(stage, layout, "T_Title", "Ready");
//! lytkit_animation_create(stage, layout, "Menu_Show", NULL, &show);
//! lytkit_animation_play(stage, layout, show, LYTKIT_PLAY_ONCE);
//! lytkit_stage_update(stage, 1.0f);
//! lytkit_stage_render(stage, 0, NULL, pixels, sizeof pixels, 400, 240);
//! lytkit_stage_free(stage);
//! ```
//!
//! `examples/c/render.c` in the repository is a full program that checks every status.

#![deny(missing_docs)]
#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char};
use std::fmt::Display;
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;

use lytkit_format::{Font, Rgba, Vec2, Vec3};
use lytkit_render::{ColorRounding, StageRenderer, Target};
use lytkit_runtime::{
    Animation, AnimationId, Binding, ButtonEvent, ButtonId, ButtonKind, ButtonManager, ButtonState,
    DarcAccessor, Error, Eye, InputState, Keys, Layout, LayoutId, Pane, PlayMode, Resources, Stage,
    StereoView,
};

/// Result of a call; `LYTKIT_OK` is zero and every other value is an error.
pub type LytkitStatus = i32;
/// The call worked.
pub const LYTKIT_OK: LytkitStatus = 0;
/// A pointer that must be set was null.
pub const LYTKIT_ERROR_NULL_POINTER: LytkitStatus = 1;
/// An argument was out of range.
pub const LYTKIT_ERROR_INVALID_ARGUMENT: LytkitStatus = 2;
/// The bytes are not a valid file of the expected kind.
pub const LYTKIT_ERROR_INVALID_FILE: LytkitStatus = 3;
/// No file, handle, pane, material or group matches.
pub const LYTKIT_ERROR_NOT_FOUND: LytkitStatus = 4;

/// Refers to a layout of a stage, and to nothing once it is removed.
pub type LytkitLayout = u32;
/// Refers to an animation of one layout, and to nothing once it is destroyed.
pub type LytkitAnimation = u32;
/// Refers to a button of a stage, and to nothing once it is removed.
pub type LytkitButton = u32;

/// How an animation steps through its frames.
pub type LytkitPlayMode = u32;
/// The mode the file asks for: once, or a loop.
pub const LYTKIT_PLAY_DEFAULT: LytkitPlayMode = 0;
/// From the first frame to the last.
pub const LYTKIT_PLAY_ONCE: LytkitPlayMode = 1;
/// From the last frame to the first.
pub const LYTKIT_PLAY_ONCE_REVERSE: LytkitPlayMode = 2;
/// Forwards again and again.
pub const LYTKIT_PLAY_LOOP: LytkitPlayMode = 3;
/// Backwards again and again.
pub const LYTKIT_PLAY_LOOP_REVERSE: LytkitPlayMode = 4;
/// Forwards, then backwards, again and again.
pub const LYTKIT_PLAY_PING_PONG: LytkitPlayMode = 5;

/// How a button reacts.
pub type LytkitButtonKind = u32;
/// Acts once when released, then waits for a reset.
pub const LYTKIT_BUTTON_NORMAL: LytkitButtonKind = 0;
/// Acts again and again while held.
pub const LYTKIT_BUTTON_REPEAT: LytkitButtonKind = 1;
/// Stays checked, and unchecks the others in its radio group.
pub const LYTKIT_BUTTON_TOGGLE: LytkitButtonKind = 2;

/// What a button is doing.
pub type LytkitButtonState = u32;
/// At rest.
pub const LYTKIT_STATE_IDLE: LytkitButtonState = 0;
/// Held.
pub const LYTKIT_STATE_PRESSED: LytkitButtonState = 1;
/// Released on the button; a normal button waits here for a reset.
pub const LYTKIT_STATE_DECIDED: LytkitButtonState = 2;
/// The touch that pressed it moved off and is still held.
pub const LYTKIT_STATE_SLID_OFF: LytkitButtonState = 3;
/// A toggle that is chosen.
pub const LYTKIT_STATE_CHECKED: LytkitButtonState = 4;
/// Shown as unavailable.
pub const LYTKIT_STATE_INVALID: LytkitButtonState = 5;
/// Picked with the D-pad.
pub const LYTKIT_STATE_FOCUSED: LytkitButtonState = 6;

/// Something that happened to a button.
pub type LytkitEventKind = u32;
/// Touched, or the decide key went down on a focused repeat button.
pub const LYTKIT_EVENT_PRESSED: LytkitEventKind = 0;
/// The held touch slid back on.
pub const LYTKIT_EVENT_REENTERED: LytkitEventKind = 1;
/// The held touch slid off.
pub const LYTKIT_EVENT_SLID_OFF: LytkitEventKind = 2;
/// A normal or toggle button was released or decided.
pub const LYTKIT_EVENT_RELEASED: LytkitEventKind = 3;
/// The button acts.
pub const LYTKIT_EVENT_CLICKED: LytkitEventKind = 4;
/// Touched or decided while invalid.
pub const LYTKIT_EVENT_REJECTED: LytkitEventKind = 5;
/// The focus moved onto it.
pub const LYTKIT_EVENT_FOCUSED: LytkitEventKind = 6;

/// The image being drawn.
pub type LytkitEye = u32;
/// One image for both eyes.
pub const LYTKIT_EYE_NONE: LytkitEye = 0;
/// The left eye's image.
pub const LYTKIT_EYE_LEFT: LytkitEye = 1;
/// The right eye's image.
pub const LYTKIT_EYE_RIGHT: LytkitEye = 2;

/// An RGBA colour.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LytkitColor {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha, 255 for opaque.
    pub a: u8,
}

/// The state of a pane.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LytkitPane {
    /// Position relative to the parent: X, Y (up) and Z.
    pub translate: [f32; 3],
    /// Rotation about X, Y and Z, in degrees.
    pub rotate: [f32; 3],
    /// Scale.
    pub scale: [f32; 2],
    /// Width and height.
    pub size: [f32; 2],
    /// Colours of the top left, top right, bottom left and bottom right corners.
    pub vertex_colors: [LytkitColor; 4],
    /// Alpha, 255 for opaque.
    pub alpha: u8,
    /// Shown or hidden, with its children.
    pub visible: bool,
    /// Whether its alpha multiplies into its children's.
    pub influences_alpha: bool,
}

/// One frame of input. Key bits are those of the console's input service.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LytkitInput {
    /// Keys that went down this frame.
    pub pressed: u32,
    /// Keys that are down.
    pub held: u32,
    /// True while the screen is touched.
    pub touching: bool,
    /// Touched column of the 320x240 screen.
    pub touch_x: i32,
    /// Touched row of the 320x240 screen, from the top.
    pub touch_y: i32,
}

/// An event of a button.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LytkitEvent {
    /// The button.
    pub button: LytkitButton,
    /// A `LYTKIT_EVENT_*` value.
    pub kind: LytkitEventKind,
}

/// How to draw; get the defaults from `lytkit_render_options_default`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LytkitRenderOptions {
    /// Fills the buffer with `clear_color` first; otherwise draws over what is there.
    pub clear: bool,
    /// The colour the buffer is filled with.
    pub clear_color: LytkitColor,
    /// Makes every pixel opaque at the end, as a screen shows it.
    pub opaque: bool,
    /// Rounds colours and texture positions down as the console does, not as emulators do.
    pub console_rounding: bool,
    /// A `LYTKIT_EYE_*` value.
    pub eye: LytkitEye,
    /// The 3D slider position, from 0 to 1.
    pub slider: f32,
}

/// The files of an archive.
#[derive(Debug)]
pub struct LytkitArchive {
    resources: Rc<Resources>,
}

/// The layouts, animations and buttons of a screen.
#[derive(Debug)]
pub struct LytkitStage {
    stage: Stage,
    buttons: ButtonManager,
    renderer: StageRenderer,
    finished: VecDeque<(LayoutId, AnimationId)>,
}

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Why a call failed.
struct Fail(LytkitStatus, String);

impl Fail {
    fn argument(what: impl Display) -> Fail {
        Fail(LYTKIT_ERROR_INVALID_ARGUMENT, what.to_string())
    }

    fn not_found(what: impl Display) -> Fail {
        Fail(LYTKIT_ERROR_NOT_FOUND, what.to_string())
    }
}

impl From<Error> for Fail {
    fn from(e: Error) -> Fail {
        let status = match &e {
            Error::Parse { .. } => LYTKIT_ERROR_INVALID_FILE,
            Error::AttachLoop => LYTKIT_ERROR_INVALID_ARGUMENT,
            _ => LYTKIT_ERROR_NOT_FOUND,
        };
        Fail(status, e.to_string())
    }
}

fn run(call: impl FnOnce() -> Result<(), Fail>) -> LytkitStatus {
    match call() {
        Ok(()) => LYTKIT_OK,
        Err(Fail(status, message)) => {
            let text = CString::new(message.replace('\0', " ")).unwrap_or_default();
            LAST_ERROR.with(|e| *e.borrow_mut() = Some(text));
            status
        }
    }
}

fn null() -> Fail {
    Fail(LYTKIT_ERROR_NULL_POINTER, "null pointer".into())
}

/// The caller gives a null or live pointer that nothing else uses during the call.
unsafe fn exclusive<'a, T>(p: *mut T) -> Result<&'a mut T, Fail> {
    // SAFETY: upheld by the caller.
    unsafe { p.as_mut() }.ok_or_else(null)
}

/// The caller gives a null or live pointer.
unsafe fn shared<'a, T>(p: *const T) -> Result<&'a T, Fail> {
    // SAFETY: upheld by the caller.
    unsafe { p.as_ref() }.ok_or_else(null)
}

/// The caller gives a null or writable pointer.
unsafe fn put<T>(out: *mut T, value: T) -> Result<(), Fail> {
    if out.is_null() {
        return Err(null());
    }
    // SAFETY: `out` is non-null and writable.
    unsafe { out.write(value) };
    Ok(())
}

/// The caller gives `len` readable items at `data`, or null.
unsafe fn items<'a, T>(data: *const T, len: usize) -> Result<&'a [T], Fail> {
    if len == 0 {
        return Ok(&[]);
    }
    if data.is_null() {
        return Err(null());
    }
    // SAFETY: upheld by the caller.
    Ok(unsafe { std::slice::from_raw_parts(data, len) })
}

/// The caller gives null or a string with a zero at the end.
unsafe fn string<'a>(p: *const c_char) -> Result<&'a str, Fail> {
    if p.is_null() {
        return Err(null());
    }
    // SAFETY: upheld by the caller.
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map_err(|_| Fail::argument("the string is not UTF-8"))
}

// Handles are one above the runtime's numbers, so that zero is free.
fn layout_id(handle: LytkitLayout) -> Result<LayoutId, Fail> {
    let raw = handle.checked_sub(1);
    raw.map(LayoutId::from_raw)
        .ok_or_else(|| Fail::not_found("no such layout"))
}

fn button_id(handle: LytkitButton) -> Result<ButtonId, Fail> {
    let raw = handle.checked_sub(1);
    raw.map(ButtonId::from_raw)
        .ok_or_else(|| Fail::not_found("no such button"))
}

impl LytkitStage {
    fn layout(&mut self, handle: LytkitLayout) -> Result<&mut Layout, Fail> {
        let id = layout_id(handle)?;
        self.stage
            .layout_mut(id)
            .ok_or_else(|| Fail::not_found("no such layout"))
    }

    fn pane(&mut self, layout: LytkitLayout, name: &str) -> Result<&mut Pane, Fail> {
        self.layout(layout)?
            .find_pane_mut(name)
            .ok_or_else(|| Fail::not_found(format!("{name}: no such pane")))
    }

    fn animation(
        &mut self,
        layout: LytkitLayout,
        animation: LytkitAnimation,
    ) -> Result<&mut Animation, Fail> {
        let id = animation.checked_sub(1).map(AnimationId::from_raw);
        let layout = self.layout(layout)?;
        id.and_then(|id| layout.animation_mut(id))
            .ok_or_else(|| Fail::not_found("no such animation"))
    }

    fn button(&mut self, handle: LytkitButton) -> Result<ButtonId, Fail> {
        let id = button_id(handle)?;
        self.buttons
            .button(id)
            .map(|b| b.id())
            .ok_or_else(|| Fail::not_found("no such button"))
    }
}

fn color(c: LytkitColor) -> Rgba {
    Rgba::new(c.r, c.g, c.b, c.a)
}

fn from_color(c: Rgba) -> LytkitColor {
    LytkitColor {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Text of the last error on this thread, or null; it stays valid until the next failing call on this thread.
#[unsafe(no_mangle)]
pub extern "C" fn lytkit_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ref().map_or(ptr::null(), |s| s.as_ptr()))
}

/// Short fixed text for `status`.
#[unsafe(no_mangle)]
pub extern "C" fn lytkit_status_string(status: LytkitStatus) -> *const c_char {
    let text: &CStr = match status {
        LYTKIT_OK => c"ok",
        LYTKIT_ERROR_NULL_POINTER => c"null pointer",
        LYTKIT_ERROR_INVALID_ARGUMENT => c"invalid argument",
        LYTKIT_ERROR_INVALID_FILE => c"invalid file",
        LYTKIT_ERROR_NOT_FOUND => c"not found",
        _ => c"unknown status",
    };
    text.as_ptr()
}

/// Reads a darc archive, plain or inside LZ10 or LZ11 data, from `len` bytes at `data`; the bytes are copied.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_archive_load(
    data: *const u8,
    len: usize,
    out: *mut *mut LytkitArchive,
) -> LytkitStatus {
    run(|| {
        if out.is_null() {
            return Err(null());
        }
        // SAFETY: the caller gives `len` readable bytes at `data`.
        let files = DarcAccessor::read(unsafe { items(data, len) }?)?;
        let archive = Box::new(LytkitArchive {
            resources: Rc::new(Resources::new(files)),
        });
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, Box::into_raw(archive)) }
    })
}

/// Frees an archive; layouts made from it keep working.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_archive_free(archive: *mut LytkitArchive) {
    if !archive.is_null() {
        // SAFETY: the pointer came from `lytkit_archive_load` and is freed once.
        drop(unsafe { Box::from_raw(archive) });
    }
}

/// Reads a font from `len` bytes at `data` and gives it to text boxes that name `name`.
///
/// With a null `name`, it is the system font: used for `cbf_*` names that the archive has no file for.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_archive_set_font(
    archive: *const LytkitArchive,
    name: *const c_char,
    data: *const u8,
    len: usize,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live archive and `len` readable bytes at `data`.
        let (archive, data) = unsafe { (shared(archive)?, items(data, len)?) };
        let font = Font::read(data)
            .map_err(|e| Fail(LYTKIT_ERROR_INVALID_FILE, e.to_string()))
            .map(Arc::new)?;
        if name.is_null() {
            archive.resources.set_system_font(Some(font));
        } else {
            // SAFETY: the caller gives a string.
            let name = unsafe { string(name) }?;
            archive.resources.register_font(name, font);
        }
        Ok(())
    })
}

/// Makes an empty stage in `*out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_new(out: *mut *mut LytkitStage) -> LytkitStatus {
    run(|| {
        if out.is_null() {
            return Err(null());
        }
        let stage = Box::new(LytkitStage {
            stage: Stage::new(),
            buttons: ButtonManager::new(),
            renderer: StageRenderer::new(),
            finished: VecDeque::new(),
        });
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, Box::into_raw(stage)) }
    })
}

/// Frees a stage with its layouts, animations and buttons.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_free(stage: *mut LytkitStage) {
    if !stage.is_null() {
        // SAFETY: the pointer came from `lytkit_stage_new` and is freed once.
        drop(unsafe { Box::from_raw(stage) });
    }
}

/// Loads the layout called `name` onto a stage; the extension is optional.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_create(
    stage: *mut LytkitStage,
    archive: *const LytkitArchive,
    name: *const c_char,
    out: *mut LytkitLayout,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and archive, and a string.
        let (s, archive, name) = unsafe { (exclusive(stage)?, shared(archive)?, string(name)?) };
        if out.is_null() {
            return Err(null());
        }
        let id = s.stage.create(&archive.resources, name)?;
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, id.to_raw() + 1) }
    })
}

/// Removes a layout and its button; layouts attached to it are detached and stay.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_remove(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        s.layout(layout)?;
        let id = layout_id(layout)?;
        s.stage.remove(id);
        s.finished.retain(|(l, _)| *l != id);
        let buttons = s.buttons.buttons().iter();
        let dead: Vec<ButtonId> = buttons
            .filter(|b| b.layout() == id)
            .map(|b| b.id())
            .collect();
        for button in dead {
            s.buttons.remove(button);
        }
        Ok(())
    })
}

/// Width and height of a layout's screen.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_get_size(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    width: *mut f32,
    height: *mut f32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let size = unsafe { exclusive(stage) }?.layout(layout)?.size();
        // SAFETY: the caller gives writable `width` and `height`.
        unsafe {
            put(width, size.x)?;
            put(height, size.y)
        }
    })
}

/// Moves a layout: `x` to the right and `y` up, from the screen centre or from its anchor pane.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_set_offset(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    x: f32,
    y: f32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let layout = unsafe { exclusive(stage) }?.layout(layout)?;
        layout.set_offset(Vec2::new(x, y));
        Ok(())
    })
}

/// Places `child` on a pane of `parent`: it follows the pane, and is updated and drawn with `parent`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_attach(
    stage: *mut LytkitStage,
    child: LytkitLayout,
    parent: LytkitLayout,
    pane: *const c_char,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, pane) = unsafe { (exclusive(stage)?, string(pane)?) };
        s.stage
            .attach_to(layout_id(child)?, layout_id(parent)?, pane)?;
        Ok(())
    })
}

/// Makes an attached layout stand by itself again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_layout_detach(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        s.layout(layout)?;
        s.stage.detach(layout_id(layout)?);
        Ok(())
    })
}

/// Reads the state of the pane called `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_pane_get(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    out: *mut LytkitPane,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        let p = s.pane(layout, name)?;
        let state = LytkitPane {
            translate: [p.translate.x, p.translate.y, p.translate.z],
            rotate: [p.rotate.x, p.rotate.y, p.rotate.z],
            scale: [p.scale.x, p.scale.y],
            size: [p.size.x, p.size.y],
            vertex_colors: p.vertex_colors().map(from_color),
            alpha: p.alpha,
            visible: p.visible,
            influences_alpha: p.influences_alpha,
        };
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, state) }
    })
}

/// Replaces the state of the pane called `name`; start from `lytkit_pane_get`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_pane_set(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    state: *const LytkitPane,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage, a string and a readable `state`.
        let (s, name, v) = unsafe { (exclusive(stage)?, string(name)?, shared(state)?) };
        let p = s.pane(layout, name)?;
        p.translate = Vec3::new(v.translate[0], v.translate[1], v.translate[2]);
        p.rotate = Vec3::new(v.rotate[0], v.rotate[1], v.rotate[2]);
        p.scale = Vec2::new(v.scale[0], v.scale[1]);
        p.size = Vec2::new(v.size[0], v.size[1]);
        for (corner, c) in v.vertex_colors.iter().enumerate() {
            p.set_vertex_color(corner, color(*c));
        }
        p.alpha = v.alpha;
        p.visible = v.visible;
        p.influences_alpha = v.influences_alpha;
        Ok(())
    })
}

/// Shows or hides the pane called `name` with its children.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_pane_set_visible(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    visible: bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        s.pane(layout, name)?.visible = visible;
        Ok(())
    })
}

/// Sets the alpha of the pane called `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_pane_set_alpha(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    alpha: u8,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        s.pane(layout, name)?.alpha = alpha;
        Ok(())
    })
}

/// Moves the pane called `name`, relative to its parent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_pane_set_translate(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    x: f32,
    y: f32,
    z: f32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        s.pane(layout, name)?.translate = Vec3::new(x, y, z);
        Ok(())
    })
}

/// Replaces the text of the text box called `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_text_set(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    text: *const c_char,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and two strings.
        let (s, name, text) = unsafe { (exclusive(stage)?, string(name)?, string(text)?) };
        let text_box = s.pane(layout, name)?.text_mut();
        text_box
            .ok_or_else(|| Fail::not_found(format!("{name}: not a text box")))?
            .set_text(text);
        Ok(())
    })
}

/// Replaces the text of the text box called `name` with `len` UTF-16 units.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_text_set_utf16(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    text: *const u16,
    len: usize,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage, a string and `len` readable units at `text`.
        let (s, name, text) = unsafe { (exclusive(stage)?, string(name)?, items(text, len)?) };
        let text_box = s.pane(layout, name)?.text_mut();
        text_box
            .ok_or_else(|| Fail::not_found(format!("{name}: not a text box")))?
            .set_text_utf16(text);
        Ok(())
    })
}

/// Sets the black and white colours of the material called `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_material_set_colors(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    black: LytkitColor,
    white: LytkitColor,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        let material = s
            .layout(layout)?
            .find_material_mut(name)
            .ok_or_else(|| Fail::not_found(format!("{name}: no such material")))?;
        material.black = color(black);
        material.white = color(white);
        Ok(())
    })
}

/// Shows the texture file `texture` in map `map` of the material called `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_material_set_texture(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    map: u32,
    texture: *const c_char,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and two strings.
        let (s, name, texture) = unsafe { (exclusive(stage)?, string(name)?, string(texture)?) };
        s.layout(layout)?;
        let id = layout_id(layout)?;
        if let Some(resources) = s.stage.resources(id) {
            resources.texture(texture)?;
        }
        if s.layout(layout)?.set_texture(name, map as usize, texture) {
            Ok(())
        } else {
            Err(Fail::not_found(format!("{name}: no texture map {map}")))
        }
    })
}

/// Loads the animation called `name` and binds it to `group`, or to the group its file names for null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_create(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    name: *const c_char,
    group: *const c_char,
    out: *mut LytkitAnimation,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, name) = unsafe { (exclusive(stage)?, string(name)?) };
        if out.is_null() {
            return Err(null());
        }
        let binding = if group.is_null() {
            Binding::default()
        } else {
            // SAFETY: the caller gives a string.
            Binding::group(unsafe { string(group) }?)
        };
        let id = s
            .stage
            .create_animation(layout_id(layout)?, name, &binding)?;
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, id.to_raw() + 1) }
    })
}

/// Destroys an animation; the pose it applied stays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_destroy(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    animation: LytkitAnimation,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.animation(layout, animation)?.id();
        s.layout(layout)?.destroy_animation(id);
        Ok(())
    })
}

/// Plays an animation from its start with a `LYTKIT_PLAY_*` mode.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_play(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    animation: LytkitAnimation,
    mode: LytkitPlayMode,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let anim = unsafe { exclusive(stage) }?.animation(layout, animation)?;
        let mode = match mode {
            LYTKIT_PLAY_DEFAULT => anim.default_mode(),
            LYTKIT_PLAY_ONCE => PlayMode::Once,
            LYTKIT_PLAY_ONCE_REVERSE => PlayMode::OnceReverse,
            LYTKIT_PLAY_LOOP => PlayMode::Loop,
            LYTKIT_PLAY_LOOP_REVERSE => PlayMode::LoopReverse,
            LYTKIT_PLAY_PING_PONG => PlayMode::PingPong,
            _ => return Err(Fail::argument(format!("{mode}: no such play mode"))),
        };
        anim.play_mode(mode);
        Ok(())
    })
}

/// Stops an animation; the pose stays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_stop(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    animation: LytkitAnimation,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let anim = unsafe { exclusive(stage) }?.animation(layout, animation)?;
        anim.stop();
        Ok(())
    })
}

/// Moves an animation to `frame`; the next update applies it, even while stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_set_frame(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    animation: LytkitAnimation,
    frame: f32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let anim = unsafe { exclusive(stage) }?.animation(layout, animation)?;
        if !frame.is_finite() {
            return Err(Fail::argument("the frame is not a number"));
        }
        anim.set_frame(frame);
        Ok(())
    })
}

/// Reads the current frame of an animation and whether it is playing; either pointer may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_animation_get(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    animation: LytkitAnimation,
    frame: *mut f32,
    playing: *mut bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let anim = unsafe { exclusive(stage) }?.animation(layout, animation)?;
        // SAFETY: the caller gives writable pointers or null.
        unsafe {
            if !frame.is_null() {
                put(frame, anim.frame())?;
            }
            if !playing.is_null() {
                put(playing, anim.is_playing())?;
            }
        }
        Ok(())
    })
}

/// Applies every playing animation, then moves it on by `frames`; call it once for each displayed frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_update(stage: *mut LytkitStage, frames: f32) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        if !frames.is_finite() || frames < 0.0 {
            return Err(Fail::argument(
                "the frame count is below zero or not a number",
            ));
        }
        s.finished = s.stage.update_all(frames).into();
        Ok(())
    })
}

/// Takes the next one-shot animation that ended in the last update; returns false when there are no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_poll_finished(
    stage: *mut LytkitStage,
    layout: *mut LytkitLayout,
    animation: *mut LytkitAnimation,
) -> bool {
    // SAFETY: the caller gives a null or live stage.
    let next = unsafe { stage.as_mut() }.and_then(|s| s.finished.pop_front());
    let Some((l, a)) = next else {
        return false;
    };
    // SAFETY: the caller gives writable pointers or null.
    unsafe {
        let _ = put(layout, l.to_raw() + 1);
        let _ = put(animation, a.to_raw() + 1);
    }
    true
}

/// Makes a layout a button, with the kind and the animations its name asks for.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_add(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    out: *mut LytkitButton,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        if out.is_null() {
            return Err(null());
        }
        let id = s.buttons.add(&mut s.stage, layout_id(layout)?)?;
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, id.to_raw() + 1) }
    })
}

/// Makes a layout a button of a `LYTKIT_BUTTON_*` kind, with animations named `<prefix>_Select` and so on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_add_as(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    kind: LytkitButtonKind,
    prefix: *const c_char,
    out: *mut LytkitButton,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a string.
        let (s, prefix) = unsafe { (exclusive(stage)?, string(prefix)?) };
        if out.is_null() {
            return Err(null());
        }
        let kind = match kind {
            LYTKIT_BUTTON_NORMAL => ButtonKind::Normal,
            LYTKIT_BUTTON_REPEAT => ButtonKind::Repeat,
            LYTKIT_BUTTON_TOGGLE => ButtonKind::Toggle,
            _ => return Err(Fail::argument(format!("{kind}: no such button kind"))),
        };
        let id = s
            .buttons
            .add_as(&mut s.stage, layout_id(layout)?, kind, prefix)?;
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, id.to_raw() + 1) }
    })
}

/// Removes a button; its layout stays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_remove(
    stage: *mut LytkitStage,
    button: LytkitButton,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        s.buttons.remove(id);
        Ok(())
    })
}

/// Reads what a button is doing, as a `LYTKIT_STATE_*` value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_get_state(
    stage: *mut LytkitStage,
    button: LytkitButton,
    out: *mut LytkitButtonState,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        let state = s.buttons.button(id).map(|b| b.state());
        let state = match state.unwrap_or(ButtonState::Idle) {
            ButtonState::Idle => LYTKIT_STATE_IDLE,
            ButtonState::Pressed => LYTKIT_STATE_PRESSED,
            ButtonState::Decided => LYTKIT_STATE_DECIDED,
            ButtonState::SlidOff => LYTKIT_STATE_SLID_OFF,
            ButtonState::Checked => LYTKIT_STATE_CHECKED,
            ButtonState::Invalid => LYTKIT_STATE_INVALID,
            ButtonState::Focused => LYTKIT_STATE_FOCUSED,
        };
        // SAFETY: the caller gives a writable `out`.
        unsafe { put(out, state) }
    })
}

/// Brings a decided or checked button back to idle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_reset(
    stage: *mut LytkitStage,
    button: LytkitButton,
    animate: bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        s.buttons.reset(&mut s.stage, id, animate);
        Ok(())
    })
}

/// Makes a button take input or ignore it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_set_enabled(
    stage: *mut LytkitStage,
    button: LytkitButton,
    enabled: bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        s.buttons.set_enabled(id, enabled);
        Ok(())
    })
}

/// Shows a button as unavailable, or as available again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_set_invalid(
    stage: *mut LytkitStage,
    button: LytkitButton,
    invalid: bool,
    animate: bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        s.buttons.set_invalid(&mut s.stage, id, invalid, animate);
        Ok(())
    })
}

/// Checks or unchecks a toggle without a clicked event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_set_checked(
    stage: *mut LytkitStage,
    button: LytkitButton,
    checked: bool,
    animate: bool,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        s.buttons.set_checked(&mut s.stage, id, checked, animate);
        Ok(())
    })
}

/// Moves a toggle to another radio group; every toggle starts in group zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_button_set_radio_group(
    stage: *mut LytkitStage,
    button: LytkitButton,
    group: u32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = s.button(button)?;
        if let Some(b) = s.buttons.button_mut(id) {
            b.set_radio_group(group);
        }
        Ok(())
    })
}

/// Moves the focus to a button, or clears it for zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_set_focus(
    stage: *mut LytkitStage,
    button: LytkitButton,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage.
        let s = unsafe { exclusive(stage) }?;
        let id = match button {
            0 => None,
            _ => Some(s.button(button)?),
        };
        s.buttons.set_focus(&mut s.stage, id);
        Ok(())
    })
}

/// Runs the buttons for one frame of input; call it before `lytkit_stage_update`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_input(
    stage: *mut LytkitStage,
    input: *const LytkitInput,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage and a readable `input`.
        let (s, input) = unsafe { (exclusive(stage)?, shared(input)?) };
        let input = InputState {
            pressed: Keys(input.pressed),
            held: Keys(input.held),
            touch: input.touching.then_some((input.touch_x, input.touch_y)),
        };
        s.buttons.update(&mut s.stage, &input);
        Ok(())
    })
}

/// The number of an event, or `None` for one that C has no number for.
fn event_kind(event: ButtonEvent) -> Option<LytkitEventKind> {
    Some(match event {
        ButtonEvent::Pressed => LYTKIT_EVENT_PRESSED,
        ButtonEvent::Reentered => LYTKIT_EVENT_REENTERED,
        ButtonEvent::SlidOff => LYTKIT_EVENT_SLID_OFF,
        ButtonEvent::Released => LYTKIT_EVENT_RELEASED,
        ButtonEvent::Clicked => LYTKIT_EVENT_CLICKED,
        ButtonEvent::Rejected => LYTKIT_EVENT_REJECTED,
        ButtonEvent::Focused => LYTKIT_EVENT_FOCUSED,
        _ => return None,
    })
}

/// Takes the next button event of the last input; returns false when there are no more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_poll_event(
    stage: *mut LytkitStage,
    out: *mut LytkitEvent,
) -> bool {
    // SAFETY: the caller gives a null or live stage.
    let next = unsafe { stage.as_mut() }.and_then(|s| {
        std::iter::from_fn(|| s.buttons.poll_event())
            .find_map(|(button, event)| Some((button, event_kind(event)?)))
    });
    let Some((button, kind)) = next else {
        return false;
    };
    let event = LytkitEvent {
        button: button.to_raw() + 1,
        kind,
    };
    // SAFETY: the caller gives a writable `out` or null.
    let _ = unsafe { put(out, event) };
    true
}

/// The options used for null: an opaque image for both eyes over black.
#[unsafe(no_mangle)]
pub extern "C" fn lytkit_render_options_default() -> LytkitRenderOptions {
    LytkitRenderOptions {
        clear: true,
        clear_color: LytkitColor {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
        opaque: true,
        console_rounding: false,
        eye: LYTKIT_EYE_NONE,
        slider: 0.0,
    }
}

/// Largest width and height of a render.
const MAX_SIDE: u32 = 4096;

/// Draws a layout, or for zero every layout in the order they were made, into RGBA bytes with the top row first.
///
/// `pixels` holds `len` bytes, which must be `width * height * 4`. Null `options` are the defaults.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lytkit_stage_render(
    stage: *mut LytkitStage,
    layout: LytkitLayout,
    options: *const LytkitRenderOptions,
    pixels: *mut u8,
    len: usize,
    width: u32,
    height: u32,
) -> LytkitStatus {
    run(|| {
        // SAFETY: the caller gives a live stage, and readable `options` or null.
        let (s, options) = unsafe { (exclusive(stage)?, options.as_ref()) };
        let options = match options {
            Some(options) => *options,
            None => lytkit_render_options_default(),
        };
        if pixels.is_null() {
            return Err(null());
        }
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(Fail::argument(format!(
                "{width}x{height}: each side must be from 1 to {MAX_SIDE}"
            )));
        }
        let (width, height) = (width as usize, height as usize);
        if len != width * height * 4 {
            return Err(Fail::argument(format!(
                "{len} bytes do not hold {width}x{height} pixels"
            )));
        }
        let eye = match options.eye {
            LYTKIT_EYE_NONE => Eye::None,
            LYTKIT_EYE_LEFT => Eye::Left,
            LYTKIT_EYE_RIGHT => Eye::Right,
            other => return Err(Fail::argument(format!("{other}: no such eye"))),
        };
        let ids: Vec<LayoutId> = if layout == 0 {
            s.stage.ids().collect()
        } else {
            s.layout(layout)?;
            vec![layout_id(layout)?]
        };

        let mut target = Target::new(width, height);
        if options.clear {
            target.clear(color(options.clear_color));
        } else {
            // SAFETY: the caller gives `len` readable bytes at `pixels`.
            let old = unsafe { std::slice::from_raw_parts(pixels, len) };
            target.pixels_mut().copy_from_slice(old);
        }
        s.renderer.view = StereoView::new(eye, options.slider);
        s.renderer.color_rounding = if options.console_rounding {
            ColorRounding::Truncate
        } else {
            ColorRounding::Nearest
        };
        s.stage.calculate_all();
        for id in ids {
            s.renderer.render(&s.stage, id, &mut target);
        }
        if options.opaque {
            target.make_opaque();
        }
        // SAFETY: the caller gives `len` writable bytes at `pixels`, and the target is a separate buffer.
        unsafe { ptr::copy_nonoverlapping(target.pixels().as_ptr(), pixels, len) };
        Ok(())
    })
}
