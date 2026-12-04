use agent_desktop_core::{
    CursorOverlayInstruction, CursorPhase, Deadline, FileLock, Point, Rect,
    cursor_overlay::{CursorTooltip, CursorTooltipState, compute_tooltip_placement},
};
use std::ffi::{CString, c_char};

unsafe extern "C" {
    fn agent_desktop_cursor_tooltip_capsule_width(name: *const c_char) -> f64;
    fn agent_desktop_cursor_tooltip(json: *const c_char, rect: *const f64, x: f64, y: f64);
    fn agent_desktop_cursor_tooltip_stopped() -> bool;
}

pub(super) fn stopped() -> bool {
    unsafe { agent_desktop_cursor_tooltip_stopped() }
}

pub(super) fn present(instruction: &CursorOverlayInstruction, screen: &Rect) {
    if let Some(tooltip) = instruction.tooltip() {
        draw(tooltip, instruction.destination(), screen);
        return;
    }
    let agent = std::env::var("AGENT_DESKTOP_AGENT_ID").unwrap_or_else(|_| "Agent".into());
    let label = instruction.label().unwrap_or("");
    let state = if label.contains("Stopped by you") {
        CursorTooltipState::Stopped
    } else if label == "Done" || label.contains("Completed, ending") {
        CursorTooltipState::Done
    } else if label.starts_with("Starting") {
        CursorTooltipState::Starting
    } else if instruction.is_click() {
        CursorTooltipState::Clicking
    } else if matches!(
        instruction.phase(),
        CursorPhase::Caret | CursorPhase::CaretFollow
    ) {
        CursorTooltipState::Typing
    } else {
        CursorTooltipState::Moving
    };
    let mut tooltip = CursorTooltip::from_env(&agent, state);
    if !label.is_empty() && !label.contains('@') {
        tooltip.action = agent_desktop_core::cursor_overlay::truncate_words(
            label.strip_prefix(&format!("{agent} · ")).unwrap_or(label),
            64,
        );
    }
    tooltip.target_frame = instruction.target().copied();
    draw(&tooltip, instruction.destination(), screen);
}

fn draw(tooltip: &CursorTooltip, tip: &Point, screen: &Rect) {
    let height = if tooltip.collapsed {
        28.0
    } else {
        62.0 + if tooltip.detail.is_some() { 17.0 } else { 0.0 }
            + if tooltip.card_title.is_some() {
                18.0
            } else {
                0.0
            }
    };
    let width = if tooltip.collapsed {
        CString::new(tooltip.name.as_str()).map_or(264.0, |name| unsafe {
            agent_desktop_cursor_tooltip_capsule_width(name.as_ptr())
        })
    } else {
        264.0
    };
    let placed = slot(tip, (width, height), screen, tooltip.target_frame.as_ref());
    let Some(json) = serde_json::to_string(tooltip)
        .ok()
        .and_then(|s| CString::new(s).ok())
    else {
        return;
    };
    unsafe {
        agent_desktop_cursor_tooltip(
            json.as_ptr(),
            [placed.x, placed.y, placed.width, placed.height].as_ptr(),
            tip.x,
            tip.y,
        )
    };
}

fn slot(tip: &Point, size: (f64, f64), screen: &Rect, target: Option<&Rect>) -> Rect {
    let fallback = || compute_tooltip_placement(tip, size, screen, target, &[]);
    let Ok(root) = agent_desktop_core::session::agent_desktop_dir() else {
        return fallback();
    };
    let Ok(deadline) = Deadline::detached_after(50) else {
        return fallback();
    };
    let Ok(_lock) = FileLock::acquire(
        &root.join("tooltip-slots.lock"),
        deadline,
        "tooltip placement",
    ) else {
        return fallback();
    };
    let path = root.join("tooltip-slots.json");
    let mut slots: Vec<(u32, Rect)> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    slots.retain(|(pid, _)| {
        *pid != std::process::id() && unsafe { libc::kill(*pid as i32, 0) } == 0
    });
    let earlier = slots.iter().map(|(_, r)| *r).collect::<Vec<_>>();
    let placed = compute_tooltip_placement(tip, size, screen, target, &earlier);
    slots.push((std::process::id(), placed));
    if let Ok(bytes) = serde_json::to_vec(&slots) {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
    placed
}
