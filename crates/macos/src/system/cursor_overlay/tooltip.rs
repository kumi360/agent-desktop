use agent_desktop_core::{
    CursorOverlayInstruction, CursorPhase, Deadline, FileLock, Point, Rect,
    cursor_overlay::{CursorTooltip, CursorTooltipState},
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

pub(super) fn strip_agent_prefix<'a>(
    label: &'a str,
    agent_id: Option<&str>,
    agent_name: &str,
) -> &'a str {
    let mut current = label.trim();
    while let Some((head, rest)) = current.split_once(" · ") {
        let is_agent_uuid = head.starts_with("agent-")
            && head.len() > "agent-".len()
            && head
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let matches_id = agent_id.is_some_and(|id| !id.is_empty() && head == id);
        let matches_name = !agent_name.is_empty() && head == agent_name;
        if is_agent_uuid || matches_id || matches_name {
            current = rest.trim_start();
        } else {
            break;
        }
    }
    current
}

pub(super) fn present(
    instruction: &CursorOverlayInstruction,
    screen: &Rect,
) -> Option<TravelPlacement> {
    if let Some(tooltip) = instruction.tooltip() {
        return draw(tooltip, instruction.destination(), screen);
    }
    let env_agent = std::env::var("AGENT_DESKTOP_AGENT_ID")
        .ok()
        .filter(|s| !s.is_empty());
    let agent = env_agent.as_deref().unwrap_or("Agent");
    let raw_label = instruction.label().unwrap_or("");
    let state_preview = strip_agent_prefix(raw_label, env_agent.as_deref(), agent);
    let state = if state_preview.contains("Stopped by you") {
        CursorTooltipState::Stopped
    } else if state_preview == "Done"
        || state_preview.starts_with("Done · ")
        || state_preview.contains("Completed, ending")
    {
        CursorTooltipState::Done
    } else if state_preview.starts_with("Starting") {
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
    let mut tooltip = CursorTooltip::from_env(agent, state);
    let clean_label = strip_agent_prefix(raw_label, env_agent.as_deref(), &tooltip.name);
    if !clean_label.is_empty() && !clean_label.contains('@') {
        tooltip.action = agent_desktop_core::cursor_overlay::truncate_words(clean_label, 64);
    }
    tooltip.target_frame = instruction.target().copied();
    draw(&tooltip, instruction.destination(), screen)
}

pub(super) struct TravelPlacement {
    relative: Rect,
    occupied: Vec<Rect>,
}

impl TravelPlacement {
    pub(super) fn clear_at(&self, point: &Point, screen: &Rect) -> bool {
        super::tooltip_placement::clear(
            Rect {
                x: point.x + self.relative.x,
                y: point.y + self.relative.y,
                ..self.relative
            },
            screen,
            &self.occupied,
        )
    }
}

fn draw(tooltip: &CursorTooltip, tip: &Point, screen: &Rect) -> Option<TravelPlacement> {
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
    let mut occupied = super::tooltip_surfaces::occupied_at(tip, screen)?;
    let placed = slot(
        tip,
        (width, height),
        screen,
        tooltip.target_frame.as_ref(),
        &mut occupied,
    )?;
    let json = serde_json::to_string(tooltip)
        .ok()
        .and_then(|s| CString::new(s).ok())?;
    unsafe {
        agent_desktop_cursor_tooltip(
            json.as_ptr(),
            [placed.x, placed.y, placed.width, placed.height].as_ptr(),
            tip.x,
            tip.y,
        )
    };
    occupied.extend(tooltip.target_frame);
    Some(TravelPlacement {
        relative: Rect {
            x: placed.x - tip.x,
            y: placed.y - tip.y,
            ..placed
        },
        occupied,
    })
}

fn slot(
    tip: &Point,
    size: (f64, f64),
    screen: &Rect,
    target: Option<&Rect>,
    occupied: &mut Vec<Rect>,
) -> Option<Rect> {
    let fallback = || super::tooltip_placement::place(tip, size, screen, target, &[], occupied);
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
    let placed = super::tooltip_placement::place(tip, size, screen, target, &earlier, occupied);
    occupied.extend(earlier);
    if let Some(rect) = placed {
        slots.push((std::process::id(), rect));
    }
    if let Ok(bytes) = serde_json::to_vec(&slots) {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::strip_agent_prefix;

    #[test]
    fn strip_agent_prefix_removes_uuid_and_name_but_preserves_done_steps() {
        assert_eq!(
            strip_agent_prefix(
                "agent-c8a0a37c-7ebb-4c82-97f8-8d18583ccfb8 · Clicking Save",
                None,
                "Kite"
            ),
            "Clicking Save"
        );
        assert_eq!(
            strip_agent_prefix(
                "agent-c8a0a37c-7ebb-4c82-97f8-8d18583ccfb8 · agent-c8a0a37c-7ebb-4c82-97f8-8d18583ccfb8 · Clicking Save",
                Some("agent-c8a0a37c-7ebb-4c82-97f8-8d18583ccfb8"),
                "Kite"
            ),
            "Clicking Save"
        );
        assert_eq!(
            strip_agent_prefix("Kite · Clicking Save in Finder", None, "Kite"),
            "Clicking Save in Finder"
        );
        assert_eq!(
            strip_agent_prefix("Done · 7 steps", None, "Kite"),
            "Done · 7 steps"
        );
        assert_eq!(
            strip_agent_prefix(
                "agent-a40e81eb-f5fd-411f-a485-53c87059ee5f · Done · 4 steps",
                None,
                "Orin"
            ),
            "Done · 4 steps"
        );
    }

    #[test]
    fn strip_agent_prefix_two_thousand_seeds() {
        let mut seed = 0x0821_u64;
        for _ in 0..2000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let id = format!("agent-{:08x}-{:04x}", (seed >> 32) as u32, seed as u16);
            let steps = (seed % 19) + 1;
            let raw_click = format!("{id} · Clicking Save");
            assert_eq!(
                strip_agent_prefix(&raw_click, None, "Kite"),
                "Clicking Save"
            );
            let raw_done = format!("Done · {steps} steps");
            assert_eq!(strip_agent_prefix(&raw_done, Some(&id), "Kite"), raw_done);
        }
    }
}

#[cfg(test)]
mod travel_tests {
    use super::*;

    #[test]
    fn chip_only_follows_through_frames_clear_of_composer_controls() {
        let screen = Rect {
            x: 0.,
            y: 0.,
            width: 1280.,
            height: 800.,
        };
        let mic = Rect {
            x: 922.,
            y: 704.,
            width: 48.,
            height: 48.,
        };
        let placement = TravelPlacement {
            relative: Rect {
                x: 14.,
                y: -70.,
                width: 264.,
                height: 62.,
            },
            occupied: vec![mic],
        };
        assert!(placement.clear_at(&Point { x: 400., y: 750. }, &screen));
        assert!(!placement.clear_at(&Point { x: 700., y: 750. }, &screen));
        assert!(placement.clear_at(&Point { x: 960., y: 750. }, &screen));
    }
}
