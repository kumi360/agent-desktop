use super::{caption::Caption, draw::Overlay, error};
use agent_desktop_core::{
    AMBIENT_CURSOR_ID, AdapterError, CURSOR_ANNOUNCE_LEAD_MS, CURSOR_FAREWELL,
    CURSOR_FAREWELL_HOLD_MS, CURSOR_INTRO_HOLD_MS, CURSOR_LABEL_REVEAL_MS, CURSOR_REST_FADE_MS,
    CursorMotion, CursorOverlayControl, CursorPhase, MAX_CURSOR_LABEL_BYTES,
    MAX_CURSOR_NARRATION_CHARS, Point,
};
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
use x11rb::wrapper::ConnectionExt as _;

use agent_desktop_core::{
    cursor_quiet_requested as quiet, cursor_reduce_motion_requested as reduced,
};

fn label(control: &CursorOverlayControl) -> Option<String> {
    if quiet() {
        return None;
    }
    let text = control.label()?.trim();
    let narrated = control.instruction().is_some_and(|i| i.is_narrated());
    let mut label = if narrated {
        let mut chars = text.chars();
        let mut clipped: String = chars.by_ref().take(MAX_CURSOR_NARRATION_CHARS).collect();
        if chars.next().is_some() {
            clipped.push('…');
        }
        clipped
    } else {
        let mut end = text.len().min(MAX_CURSOR_LABEL_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].to_owned()
    };
    if narrated
        && let Some(agent) = control.agent_id()
        && !label.starts_with(agent)
    {
        label = format!("{agent} · {label}");
    }
    Some(label.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
}

fn frames(
    duration: u64,
    mut draw: impl FnMut(u64) -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    let start = Instant::now();
    let mut frame = 0u32;
    loop {
        let elapsed = (start.elapsed().as_millis() as u64).min(duration);
        draw(elapsed)?;
        if elapsed >= duration {
            return Ok(());
        }
        frame = (frame + 1).max((start.elapsed().as_micros() * 60 / 1_000_000) as u32 + 1);
        let next = Duration::from_micros(u64::from(frame) * 1_000_000 / 60);
        std::thread::sleep(
            next.min(Duration::from_millis(duration))
                .saturating_sub(start.elapsed()),
        );
    }
}

/// Compositors honor the opacity hint. X11 without a compositor still shows
/// the shaped, click-through windows for the same hold interval.
pub(super) fn fade(
    cursor: Option<&Overlay>,
    caption: Option<&Caption>,
    show: bool,
) -> Result<(), AdapterError> {
    let windows = cursor.into_iter().chain(caption.map(Caption::surface));
    let Some(first) = windows.clone().next() else {
        return Ok(());
    };
    let atom = first
        .connection
        .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")
        .map_err(error)?
        .reply()
        .map_err(error)?
        .atom;
    let ms = if show {
        CURSOR_LABEL_REVEAL_MS
    } else {
        CURSOR_REST_FADE_MS
    };
    let ms = if reduced() { 0 } else { ms };
    let mut first_frame = true;
    frames(ms, |elapsed| {
        let t = if ms == 0 {
            1.0
        } else {
            elapsed as f64 / ms as f64
        };
        let value = t * t * (3.0 - 2.0 * t);
        let alpha = if show { value } else { 1.0 - value };
        for surface in windows.clone() {
            surface
                .connection
                .change_property32(
                    PropMode::REPLACE,
                    surface.window,
                    atom,
                    AtomEnum::CARDINAL,
                    &[(alpha * f64::from(u32::MAX)) as u32],
                )
                .map_err(error)?;
            if first_frame && show {
                surface.show()?;
            }
            x11rb::connection::Connection::flush(&surface.connection).map_err(error)?;
        }
        first_frame = false;
        Ok(())
    })
}

fn place(cursor: &Overlay, caption: Option<&Caption>, point: &Point) -> Result<(), AdapterError> {
    cursor.move_to(point)?;
    if let Some(caption) = caption {
        caption.move_to(point)?;
    }
    Ok(())
}

fn slide(
    cursor: &Overlay,
    caption: Option<&Caption>,
    to: &Point,
    control: &CursorOverlayControl,
) -> Result<(), AdapterError> {
    let Some(profile) = control
        .motion()
        .filter(|_| control.is_travel() && !reduced())
    else {
        return place(cursor, caption, to);
    };
    use x11rb::connection::Connection;
    let screen = &cursor.connection.setup().roots[cursor.screen];
    let shape = |p| CursorMotion::shaped(cursor.point.clone(), to.clone(), p, 0);
    let mut motion = shape(profile);
    let outside = |p: Point| {
        p.x.round() < 0.0
            || p.y.round() < 0.0
            || p.x.round() >= f64::from(screen.width_in_pixels)
            || p.y.round() >= f64::from(screen.height_in_pixels)
    };
    if (0..motion.duration_ms()).any(|ms| outside(motion.sample(ms))) {
        let mut direct = profile.clone();
        direct.set_overshoot(0.0);
        direct.set_tremor(0.0);
        direct.set_bow(0.0);
        motion = shape(&direct);
    }
    frames(motion.duration_ms(), |elapsed| {
        place(cursor, caption, &motion.sample(elapsed))
    })?;
    std::thread::sleep(Duration::from_millis(motion.dwell_ms()));
    Ok(())
}

pub(super) fn show(
    display: &str,
    cursor: &mut Overlay,
    control: &CursorOverlayControl,
    fresh: bool,
) -> Result<(), AdapterError> {
    let Some(style) = control.style() else {
        return Ok(());
    };
    let instruction = control.instruction();
    if instruction
        .is_some_and(|i| matches!(i.phase(), CursorPhase::Caret | CursorPhase::CaretFollow))
    {
        return Ok(());
    }
    cursor.paint(style)?;
    let to = instruction
        .map(|i| {
            i.drag_from()
                .filter(|_| i.phase() == CursorPhase::Drag)
                .unwrap_or_else(|| i.destination())
        })
        .unwrap_or(&cursor.point);
    cursor.move_to(&cursor.point)?;
    let opening = control.is_enable() && control.session_id() != AMBIENT_CURSOR_ID;
    let message = if control.is_travel() || opening || instruction.is_some_and(|i| i.is_narrated())
    {
        label(control)
    } else {
        None
    };
    let caption = message
        .map(|message| {
            let owner =
                serde_json::to_vec(&(control.session_id(), control.agent_id())).map_err(error)?;
            Caption::new(display, &owner, &message, style.size(), (&cursor.point, to))
        })
        .transpose()?;
    let lead = if opening {
        CURSOR_INTRO_HOLD_MS
    } else if control.is_travel() && instruction.is_some_and(|i| i.is_narrated()) {
        CURSOR_ANNOUNCE_LEAD_MS
    } else {
        0
    };
    if !fresh || caption.is_none() {
        cursor.show()?;
    }
    if let Some(popup) = caption.as_ref() {
        let started = Instant::now();
        fade(fresh.then_some(cursor), Some(popup), true)?;
        std::thread::sleep(Duration::from_millis(lead).saturating_sub(started.elapsed()));
    }
    slide(cursor, caption.as_ref(), to, control)?;
    super::rest::arm(display, cursor, control)?;
    cursor.sync()?;
    if let Some(caption) = caption {
        caption.linger()?;
    }
    Ok(())
}

pub(super) fn finish(
    display: &str,
    cursor: &Overlay,
    control: &CursorOverlayControl,
) -> Result<(), AdapterError> {
    let session = control.session_id();
    let completed = session != AMBIENT_CURSOR_ID
        && !quiet()
        && agent_desktop_core::session::read_manifest(session)
            .ok()
            .flatten()
            .is_some_and(|m| m.ended_at.is_some());
    let caption = if completed {
        let owner = serde_json::to_vec(&(session, control.agent_id())).map_err(error)?;
        Caption::new(
            display,
            &owner,
            CURSOR_FAREWELL,
            1.0,
            (&cursor.point, &cursor.point),
        )
        .ok()
    } else {
        None
    };
    if let Some(popup) = caption.as_ref() {
        fade(None, Some(popup), true)?;
        std::thread::sleep(Duration::from_millis(CURSOR_FAREWELL_HOLD_MS));
    }
    fade(Some(cursor), caption.as_ref(), false)
}
