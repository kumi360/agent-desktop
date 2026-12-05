use agent_desktop_core::{
    AdapterError, CURSOR_ANNOUNCE_LEAD_MS, CURSOR_HIGHLIGHT_HOLD_MS, CursorImage, CursorLook,
    CursorOverlayInstruction, CursorOverlayStyle, CursorPhase, CursorPose, ErrorCode, LabelPill,
    Point, Rect, place_label,
};
use std::ffi::{CString, c_char};

const ANNOUNCE_FIRST: u8 = 1 << 0;
const REDUCE_MOTION: u8 = 1 << 2;
const HIGHLIGHT: u8 = 1 << 3;
const POINT_ON_ARRIVAL: u8 = 1 << 4;
const ARROW_ON_DEPARTURE: u8 = 1 << 5;
const ARROW_AFTER_EFFECT: u8 = 1 << 6;
const FADE_IN: u8 = 1 << 7;
const THINK_PILL: (f64, f64) = (38.0, 24.0);
const ARROW_SLOT: u8 = 0;
const POINTER_SLOT: u8 = 1;

#[repr(C)]
struct NativeCursorStyle {
    fill: [f64; 3],
    rim: [f64; 3],
    accent: [f64; 3],
    size: f64,
    look: u8,
}

#[repr(C)]
struct NativeCursorFrame {
    x: f64,
    y: f64,
    ripple: f64,
    show_tooltip: bool,
}

#[repr(C)]
struct NativeRenderConfig {
    frame_seconds: f64,
    label: *const c_char,
    bubble: [f64; 4],
    target: [f64; 4],
    highlight_seconds: f64,
    lead_seconds: f64,
    flags: u8,
}

/// How one render is paced and introduced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RenderPace {
    pub(super) fps: u32,
    pub(super) reduce_motion: bool,
    /// The label shows where the cursor is, for a moment, before it moves.
    pub(super) announce: bool,
    /// The cursor fades in where it starts, as at a session's opening.
    pub(super) fade_in: bool,
}

unsafe extern "C" {
    fn agent_desktop_cursor_overlay_initial_point(output: *mut f64) -> bool;
    fn agent_desktop_cursor_overlay_screen(x: f64, y: f64, output: *mut f64) -> bool;
    fn agent_desktop_cursor_overlay_run(
        frames: *const NativeCursorFrame,
        frame_count: usize,
        config: *const NativeRenderConfig,
    ) -> bool;
    fn agent_desktop_cursor_overlay_drag_begin(x: f64, y: f64, trail: bool);
    fn agent_desktop_cursor_overlay_drag_end(x: f64, y: f64, completed: bool);
    fn agent_desktop_cursor_overlay_drag_active() -> bool;
    fn agent_desktop_cursor_overlay_style(style: *const NativeCursorStyle);
    fn agent_desktop_cursor_overlay_image(
        slot: u8,
        path: *const c_char,
        hotspot_x: f64,
        hotspot_y: f64,
    ) -> bool;
    fn agent_desktop_cursor_overlay_idle();
    fn agent_desktop_cursor_overlay_label_width(label: *const c_char) -> f64;
    fn agent_desktop_cursor_overlay_caret(x: f64, y: f64, width: f64, height: f64);
    fn agent_desktop_cursor_overlay_caret_clear();
    fn agent_desktop_cursor_overlay_caret_follow(
        present: bool,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    );
    fn agent_desktop_cursor_overlay_hide();
    fn agent_desktop_cursor_overlay_tooltip_hide();
    fn agent_desktop_cursor_overlay_rest();
    fn agent_desktop_cursor_overlay_show();
    fn agent_desktop_cursor_overlay_fade_label();
    fn agent_desktop_cursor_overlay_fade_out(seconds: f64);
    fn agent_desktop_cursor_overlay_hold(seconds: f64);
    fn agent_desktop_cursor_overlay_think(
        on: bool,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        reduce_motion: bool,
    );
    fn agent_desktop_cursor_overlay_stop();
}

pub(super) fn is_caret(instruction: &CursorOverlayInstruction) -> bool {
    matches!(
        instruction.phase(),
        CursorPhase::Caret | CursorPhase::CaretFollow
    )
}

/// Draws the caret at the instruction's target. `CaretFollow` only moves a
/// caret already showing, and hides it when there is no target.
pub(super) fn caret(instruction: &CursorOverlayInstruction) {
    let follow = instruction.phase() == CursorPhase::CaretFollow;
    match instruction.target() {
        Some(at) if follow => unsafe {
            agent_desktop_cursor_overlay_caret_follow(true, at.x, at.y, at.width, at.height)
        },
        Some(at) => unsafe { agent_desktop_cursor_overlay_caret(at.x, at.y, at.width, at.height) },
        None if follow => unsafe {
            agent_desktop_cursor_overlay_caret_follow(false, 0.0, 0.0, 0.0, 0.0)
        },
        None => {}
    }
}

/// Draws a caret instruction and reports that it was one. Any other
/// instruction clears the caret when it sets the cursor off from `at` for
/// somewhere else; see `CursorOverlayInstruction::departs_from`.
pub(super) fn apply_caret(instruction: &CursorOverlayInstruction, at: Option<&Point>) -> bool {
    if is_caret(instruction) {
        caret(instruction);
        return true;
    }
    if instruction.departs_from(at) {
        unsafe { agent_desktop_cursor_overlay_caret_clear() }
    }
    false
}

pub(super) fn begin_drag(from: &Point, trail: bool) {
    unsafe { agent_desktop_cursor_overlay_drag_begin(from.x, from.y, trail) }
}

pub(super) fn end_drag(to: &Point, completed: bool) {
    unsafe { agent_desktop_cursor_overlay_drag_end(to.x, to.y, completed) }
}

pub(super) fn drag_active() -> bool {
    unsafe { agent_desktop_cursor_overlay_drag_active() }
}

pub(super) fn initial_point() -> Result<Point, AdapterError> {
    let mut output = [0.0; 2];
    if !unsafe { agent_desktop_cursor_overlay_initial_point(output.as_mut_ptr()) } {
        return Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "macOS cursor overlay could not select an initial position",
        ));
    }
    Ok(Point {
        x: output[0],
        y: output[1],
    })
}

pub(super) fn screen_at(point: &Point) -> Result<(Rect, u32, bool), AdapterError> {
    let mut output = [0.0; 6];
    if !unsafe { agent_desktop_cursor_overlay_screen(point.x, point.y, output.as_mut_ptr()) } {
        return Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "No macOS display contains the cursor overlay destination",
        ));
    }
    Ok((
        Rect {
            x: output[0],
            y: output[1],
            width: output[2],
            height: output[3],
        },
        (output[4] as u32).clamp(60, 120),
        output[5] != 0.0 || reduce_motion_requested(),
    ))
}

/// `AGENT_DESKTOP_REDUCE_MOTION=1` asks for the still cursor the system
/// Reduce Motion setting gives, without changing System Settings.
fn reduce_motion_requested() -> bool {
    std::env::var("AGENT_DESKTOP_REDUCE_MOTION").is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

pub(super) fn run(
    poses: &[CursorPose],
    pace: RenderPace,
    instruction: &CursorOverlayInstruction,
    screen: &Rect,
) -> Result<(), AdapterError> {
    let RenderPace {
        fps, reduce_motion, ..
    } = pace;
    let placement = super::tooltip::present(instruction, screen);
    if placement.is_none() {
        hide_tooltip();
    }
    let frames = poses
        .iter()
        .map(|pose| NativeCursorFrame {
            x: pose.point.x,
            y: pose.point.y,
            ripple: pose.ripple,
            show_tooltip: placement
                .as_ref()
                .is_some_and(|p| p.clear_at(&pose.point, screen)),
        })
        .collect::<Vec<_>>();
    let label = instruction
        .label()
        .map(|value| CString::new(value.replace('\0', " ")))
        .transpose()
        .map_err(|_| AdapterError::internal("Cursor overlay label encoding failed"))?;
    let anchor = poses
        .last()
        .map_or(instruction.destination(), |pose| &pose.point);
    let _bubble = label
        .as_ref()
        .zip(instruction.label())
        .and_then(|(encoded, text)| {
            let width = unsafe { agent_desktop_cursor_overlay_label_width(encoded.as_ptr()) };
            LabelPill::for_label(text, width, 1.0)
        })
        .map_or([0.0; 4], |pill| {
            let placed = place_label(anchor, pill.size(), screen);
            [placed.x, placed.y, placed.width, placed.height]
        });
    let mut flags = 0;
    if reduce_motion {
        flags |= REDUCE_MOTION;
    }
    let target = instruction
        .target()
        .map(|rect| [rect.x, rect.y, rect.width, rect.height]);
    if target.is_some() {
        flags |= HIGHLIGHT;
    }
    flags |= pointer_flags(instruction);
    if pace.announce && instruction.label().is_some() && poses.len() > 1 {
        flags |= ANNOUNCE_FIRST;
    }
    if pace.fade_in {
        flags |= FADE_IN;
    }
    let config = NativeRenderConfig {
        frame_seconds: 1.0 / f64::from(fps),
        label: label
            .as_ref()
            .map_or(std::ptr::null(), |value| value.as_ptr()),
        bubble: [0.0; 4],
        target: target.unwrap_or_default(),
        highlight_seconds: CURSOR_HIGHLIGHT_HOLD_MS as f64 / 1_000.0,
        lead_seconds: CURSOR_ANNOUNCE_LEAD_MS as f64 / 1_000.0,
        flags,
    };
    if unsafe { agent_desktop_cursor_overlay_run(frames.as_ptr(), frames.len(), &config) } {
        Ok(())
    } else {
        Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "macOS cursor overlay renderer failed",
        ))
    }
}

pub(super) fn apply_style(style: &CursorOverlayStyle, image_changed: bool) {
    let native = NativeCursorStyle {
        fill: style.fill_rgb(),
        rim: style.rim_rgb(),
        accent: style.accent_rgb(),
        size: style.size(),
        look: match style.look() {
            CursorLook::Arrow => 0,
            CursorLook::Orb => 1,
            CursorLook::Codex => 2,
        },
    };
    unsafe { agent_desktop_cursor_overlay_style(&native) }
    if image_changed {
        apply_image(ARROW_SLOT, style.image());
        apply_image(POINTER_SLOT, style.pointer_image());
    }
}

fn pointer_flags(instruction: &CursorOverlayInstruction) -> u8 {
    match instruction.phase() {
        CursorPhase::Effect => ARROW_AFTER_EFFECT,
        CursorPhase::Caret | CursorPhase::CaretFollow => 0,
        CursorPhase::Drag => ARROW_ON_DEPARTURE,
        CursorPhase::Travel if instruction.is_pointer() => ARROW_ON_DEPARTURE | POINT_ON_ARRIVAL,
        CursorPhase::Travel => ARROW_ON_DEPARTURE,
    }
}

fn apply_image(slot: u8, image: Option<&CursorImage>) {
    let path = image.and_then(|image| CString::new(image.path()).ok());
    let hotspot = image.map_or((0.0, 0.0), |image| (image.hotspot().x, image.hotspot().y));
    let pointer = path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr());
    let _ = unsafe { agent_desktop_cursor_overlay_image(slot, pointer, hotspot.0, hotspot.1) };
}

pub(super) fn idle() {
    unsafe { agent_desktop_cursor_overlay_idle() }
}

pub(super) fn stop() {
    unsafe { agent_desktop_cursor_overlay_stop() }
}

pub(super) fn rest() {
    unsafe { agent_desktop_cursor_overlay_rest() }
}

/// Fades the cursor and its label out over `seconds`, then takes them off
/// screen.
pub(super) fn fade_out(seconds: f64) {
    unsafe { agent_desktop_cursor_overlay_fade_out(seconds) }
}

pub(super) fn hide() {
    unsafe { agent_desktop_cursor_overlay_hide() }
}

/// Takes the action chip off screen and leaves the cursor where it is.
pub(super) fn hide_tooltip() {
    unsafe { agent_desktop_cursor_overlay_tooltip_hide() }
}

/// Fades the label away and clears it, leaving the cursor where it is.
pub(super) fn fade_label() {
    unsafe { agent_desktop_cursor_overlay_fade_label() }
}

/// Keeps the overlay live and still for `duration`, so a note can be read.
pub(super) fn hold(duration: std::time::Duration) {
    unsafe { agent_desktop_cursor_overlay_hold(duration.as_secs_f64()) }
}

/// Shows the small thinking spinner in the label's spot beside the cursor at
/// `at`, or takes it away when `at` is `None`.
pub(super) fn think(at: Option<&Point>) {
    let Some(at) = at else {
        unsafe { agent_desktop_cursor_overlay_think(false, 0.0, 0.0, 0.0, 0.0, false) };
        return;
    };
    let Ok((screen, _, reduce_motion)) = screen_at(at) else {
        return;
    };
    let spot = place_label(at, THINK_PILL, &screen);
    unsafe {
        agent_desktop_cursor_overlay_think(
            true,
            spot.x,
            spot.y,
            spot.width,
            spot.height,
            reduce_motion,
        )
    }
}

pub(super) fn show() {
    unsafe { agent_desktop_cursor_overlay_show() }
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "brass_bitmap_tests.rs"]
mod brass_bitmap_tests;

#[cfg(test)]
#[path = "brass_tooltip_outline_tests.rs"]
mod brass_tooltip_outline_tests;

#[cfg(test)]
#[path = "headless_static_tests.rs"]
mod headless_static_tests;
