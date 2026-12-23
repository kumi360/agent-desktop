//! What the card is allowed to say, bounded where an unvetted sender can
//! reach it.
//!
//! A label arriving over the pipe has passed only the transport's frame cap,
//! which is thousands of bytes. The configuration's own ceilings are applied
//! by the process that builds the control, and any process on this desktop
//! running as this user can build one - so a caption long enough to cover the
//! screen is reachable without touching the configuration at all. The
//! ceilings are therefore applied again on the reading side.
//!
//! The ceilings themselves come from core, so the reading side and the sending
//! side cannot drift to two different numbers: a renderer holding its own copy
//! would keep cutting at the old ceiling after the configuration's moved, and
//! nothing would report the disagreement.
//!
//! They are applied here rather than in the control's own validation because
//! a label reaches that validation from the action path too, on every
//! platform. Refusing an over-long caption there would fail an enable that a
//! renderer could have drawn perfectly well once it was cut down, which is a
//! rendering decision answered with an error.

use agent_desktop_core::{
    CURSOR_ANNOUNCE_LEAD_MS, CURSOR_IDLE_REST_MS, CURSOR_THINK_DELAY_MS, CursorOverlayControl,
    CursorPhase, MAX_CURSOR_LABEL_BYTES, MAX_CURSOR_LABEL_WORDS,
};

/// The label as the card may show it, or nothing when it says nothing.
///
/// The ellipsis marks the cut for the same reason the configuration's does: a
/// caption that simply stops reads as a caption the agent wrote badly.
pub(crate) fn clamp(label: &str) -> Option<String> {
    let words: Vec<&str> = within_byte_ceiling(label.trim())
        .split_whitespace()
        .collect();
    if words.is_empty() {
        return None;
    }
    if words.len() <= MAX_CURSOR_LABEL_WORDS {
        return Some(words.join(" "));
    }
    let mut limited = words[..MAX_CURSOR_LABEL_WORDS].join(" ");
    limited.push('…');
    Some(limited)
}

/// Cuts at the last character boundary at or before the ceiling. Cutting on
/// the byte alone would split a multi-byte character and panic the renderer on
/// a caption it was only ever asked to shorten.
fn within_byte_ceiling(value: &str) -> &str {
    if value.len() <= MAX_CURSOR_LABEL_BYTES {
        return value;
    }
    let mut end = MAX_CURSOR_LABEL_BYTES;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.get(..end).unwrap_or_default()
}

/// Narrated actions have a separate scalar budget from configured agent names.
/// Use it before adding the validated agent prefix.
pub(crate) fn narration(label: &str) -> Option<String> {
    let mut chars = label.trim().chars();
    let mut value: String = chars
        .by_ref()
        .take(agent_desktop_core::MAX_CURSOR_NARRATION_CHARS)
        .collect();
    if chars.next().is_some() {
        value.push('…');
    }
    normalized(&value)
}

pub(crate) fn opening(note: &str) -> Option<String> {
    normalized(within_byte_ceiling(note.trim()))
}

fn normalized(value: &str) -> Option<String> {
    let single = value
        .replace('\0', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!single.is_empty()).then_some(single)
}

/// Every narrated move gets its own lead, even at the same point.
pub(crate) fn lead_ms(control: &CursorOverlayControl, quiet: bool) -> u64 {
    if !quiet
        && control.is_travel()
        && control.instruction().is_some_and(|cue| cue.is_narrated())
        && control
            .label()
            .is_some_and(|value| !value.trim().is_empty())
    {
        CURSOR_ANNOUNCE_LEAD_MS
    } else {
        0
    }
}

pub(crate) fn carries_caption(control: &CursorOverlayControl) -> bool {
    control.instruction().is_some_and(|cue| {
        matches!(cue.phase(), CursorPhase::Caret | CursorPhase::CaretFollow)
            || (cue.phase() == CursorPhase::Effect && !cue.is_narrated())
    })
}

pub(crate) fn rest_ms(session: bool, quiet: bool, settled: bool) -> Option<u64> {
    match (session, quiet, settled) {
        (false, _, _) => Some(CURSOR_IDLE_REST_MS),
        (true, false, _) => None,
        (true, true, true) => Some(CURSOR_THINK_DELAY_MS),
        (true, true, false) => Some(2_500),
    }
}

/// Break at words when possible. For a single long word, the native
/// measurement gives the number of whole Unicode scalars that fit.
pub(crate) fn wrap(label: &str, mut fit: impl FnMut(&str) -> Option<usize>) -> Option<String> {
    let mut remaining = label.trim();
    let mut lines = Vec::new();
    while !remaining.is_empty() {
        let count = fit(remaining)?;
        if count == 0 {
            return None;
        }
        let Some((index, next)) = remaining.char_indices().nth(count) else {
            lines.push(remaining);
            break;
        };
        let (prefix, _) = remaining.split_at(index);
        let split = if next.is_whitespace() {
            index
        } else {
            prefix.rfind(char::is_whitespace).unwrap_or(index)
        };
        lines.push(remaining[..split].trim_end());
        remaining = remaining[split..].trim_start();
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
#[path = "label_tests.rs"]
mod tests;
