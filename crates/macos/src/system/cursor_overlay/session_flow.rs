//! How a driven session opens and closes, and where its cursor comes back.
//! A session opens with its cursor fading in at the centre of the main
//! screen under a note of what it is about to do, and holds a moment before
//! the first step. It closes with "Done" beside the
//! cursor, held long enough to read, before the cursor fades out. The last
//! point the cursor landed on is remembered, so a cursor brought back for a
//! later step continues from there instead of starting somewhere new.

use agent_desktop_core::{
    AMBIENT_CURSOR_ID, AdapterError, CURSOR_FAREWELL, CURSOR_INTRO_HOLD_MS, CursorOverlayConfig,
    CursorOverlayInstruction, CursorPose, Point, farewell_chip_hold_ms,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::bridge::{self, RenderPace};

/// How long the farewell fade takes once the note has been read.
const FAREWELL_FADE_SECONDS: f64 = 0.2;
const LANDING_FILE: &str = "cursor-at.json";

pub(super) fn is_session(session_id: &str) -> bool {
    session_id != AMBIENT_CURSOR_ID
}

/// A cursor at `point` with `label` beside it, standing still.
pub(super) fn still(
    point: &Point,
    label: Option<&str>,
) -> Result<CursorOverlayInstruction, AdapterError> {
    let config = CursorOverlayConfig::enabled(None, 12)?;
    Ok(CursorOverlayInstruction::new(point.clone(), &config, false)?.with_note(label))
}

/// Draws the opening: the cursor fades in where it is (or at the centre of
/// the main screen when it is new) with the session's note, and a session
/// holds it there so the note can be read before the first step.
pub(super) fn open(
    instruction: &CursorOverlayInstruction,
    fresh: bool,
    session: bool,
) -> Result<(), AdapterError> {
    let point = instruction.destination();
    let (screen, fps, reduce_motion) = bridge::screen_at(point)?;
    let pace = RenderPace {
        fps,
        reduce_motion,
        announce: false,
        fade_in: fresh,
    };
    bridge::run(
        &[CursorPose::still(point.clone())],
        pace,
        instruction,
        &screen,
    )?;
    if session && instruction.label().is_some() {
        bridge::hold(Duration::from_millis(CURSOR_INTRO_HOLD_MS));
    }
    Ok(())
}

/// The closing note, held, then a calm fade, for a session that completed.
/// A session that expired or was switched off fades without the note, so the
/// screen never claims a task finished when it did not. Nothing is drawn when
/// the cursor was never placed.
pub(super) fn farewell(at: Option<&Point>, completed: bool) {
    farewell_with_message(at, completed.then_some(CURSOR_FAREWELL));
}

pub(super) fn farewell_with_message(at: Option<&Point>, message: Option<&str>) {
    let started = Instant::now();
    let Some(at) = at else {
        return;
    };
    let Ok((screen, fps, reduce_motion)) = bridge::screen_at(at) else {
        return;
    };
    let fade = if reduce_motion {
        0.2
    } else {
        FAREWELL_FADE_SECONDS
    };
    let Some(message) = message else {
        bridge::fade_out(fade);
        return;
    };
    let Ok(note) = still(at, Some(message)) else {
        return;
    };
    let pace = RenderPace {
        fps,
        reduce_motion,
        announce: false,
        fade_in: false,
    };
    if bridge::run(&[CursorPose::still(at.clone())], pace, &note, &screen).is_err() {
        return;
    }
    let visible_ms = farewell_chip_hold_ms(message);
    let fade_ms = (FAREWELL_FADE_SECONDS * 1_000.0).round() as u64;
    let hold = Duration::from_millis(visible_ms.saturating_sub(fade_ms));
    bridge::hold(hold.saturating_sub(started.elapsed()));
    bridge::fade_out(fade);
}

fn landing_file() -> Option<PathBuf> {
    Some(
        agent_desktop_core::session::agent_desktop_dir()
            .ok()?
            .join(LANDING_FILE),
    )
}

/// Remembers where the cursor last landed. Best effort: a cursor that cannot
/// remember starts the next time from beside its target, as before.
pub(super) fn remember(at: Option<&Point>) {
    let (Some(at), Some(path)) = (at, landing_file()) else {
        return;
    };
    let Ok(text) = serde_json::to_vec(at) else {
        return;
    };
    let staged = path.with_extension("json.tmp");
    if std::fs::write(&staged, text).is_ok() {
        let _ = std::fs::rename(&staged, &path);
    }
}

/// Whether a new cursor continues from the remembered landing point. One
/// named helper's cursor in a multi-agent session never does: that point is
/// where another helper's cursor stands, and starting there would stack the
/// two cursors and their labels. It starts beside its own first target.
pub(super) fn resumes_shared_landing(enabling: bool, agent_id: Option<&str>) -> bool {
    !enabling && agent_id.is_none()
}

/// Where the cursor last landed, when that point is still on a screen.
pub(super) fn recall() -> Option<Point> {
    let text = std::fs::read(landing_file()?).ok()?;
    let point: Point = serde_json::from_slice(&text).ok()?;
    bridge::screen_at(&point).ok().map(|_| point)
}

#[cfg(test)]
#[path = "session_flow_tests.rs"]
mod tests;

pub(super) fn stopped(at: Option<&Point>) {
    if let Some(at) = at {
        if let Ok(note) = still(at, Some("Stopped by you")) {
            let _ = open(&note, false, false);
        }
        bridge::hold(Duration::from_secs(4));
        bridge::fade_out(0.2);
    }
}
