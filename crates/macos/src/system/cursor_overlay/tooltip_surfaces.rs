//! Geometry for one tooltip presentation. The parked cursor still has a screen
//! position when the session ends, even though the farewell has no action target.
use crate::{
    system::window::{
        cg_window::{SurfaceFrame, overlay_surfaces},
        window_resolve,
    },
    tree::{
        element_bounds::{intersect_rects, read_bounds_with_deadline},
        surface_read,
    },
};
use agent_desktop_core::{Point, Rect};
use std::time::{Duration, Instant};

/// An incomplete tree protects the whole window, including custom controls that
/// cannot report their bounds. Other visible windows also remain protected.
pub(super) fn occupied_at(tip: &Point, screen: &Rect) -> Option<Vec<Rect>> {
    let surfaces = overlay_surfaces(*screen)?;
    Some(occupied_in(&surfaces, tip, control_frames))
}

fn occupied_in(
    surfaces: &[SurfaceFrame],
    tip: &Point,
    controls: impl FnOnce(&SurfaceFrame) -> Option<Vec<Rect>>,
) -> Vec<Rect> {
    let active = surfaces.iter().position(|s| {
        let r = s.bounds;
        tip.x >= r.x && tip.x < r.x + r.width && tip.y >= r.y && tip.y < r.y + r.height
    });
    let mut active_controls = active.and_then(|index| controls(&surfaces[index]));
    let mut occupied = Vec::new();
    for (index, surface) in surfaces.iter().enumerate() {
        if Some(index) == active {
            if let Some(controls) = active_controls.take() {
                occupied.extend(controls);
            } else {
                occupied.push(surface.bounds);
            }
        } else if let Some(front) = active.filter(|&front| front < index) {
            visible_behind(surface.bounds, surfaces[front].bounds, &mut occupied);
        } else {
            occupied.push(surface.bounds);
        }
    }
    for rect in &mut occupied {
        rect.x -= 8.;
        rect.y -= 8.;
        rect.width += 16.;
        rect.height += 16.;
    }
    occupied
}

/// Subtract the window under the pointer from surfaces behind it.
fn visible_behind(back: Rect, front: Rect, occupied: &mut Vec<Rect>) {
    let Some(i) = intersect_rects(back, front) else {
        occupied.push(back);
        return;
    };
    let right = i.x + i.width;
    let bottom = i.y + i.height;
    let strips = [
        Rect {
            height: i.y - back.y,
            ..back
        },
        Rect {
            y: bottom,
            height: back.y + back.height - bottom,
            ..back
        },
        Rect {
            x: back.x,
            width: i.x - back.x,
            ..i
        },
        Rect {
            x: right,
            width: back.x + back.width - right,
            ..i
        },
    ];
    occupied.extend(strips.into_iter().filter(|r| r.width > 0. && r.height > 0.));
}

fn control_frames(surface: &SurfaceFrame) -> Option<Vec<Rect>> {
    let deadline = Instant::now() + Duration::from_millis(32);
    let window =
        window_resolve::ax_window_element_for_number(surface.pid, surface.number, None, deadline)
            .ok()??;
    if read_bounds_with_deadline(&window, deadline).ok()?? != surface.bounds {
        return None;
    }
    let mut pending = surface_read::elements(&window, "AXChildren", deadline).ok()?;
    if pending.is_empty() {
        return None;
    }
    let mut usage = crate::tree::observation_usage::ObservationUsage::with_defaults();
    let mut frames = Vec::new();
    let mut visited = 0;
    while let Some(node) = pending.pop() {
        visited += 1;
        if visited + pending.len() > 256 || Instant::now() >= deadline {
            return None;
        }
        let children = surface_read::elements(&node, "AXChildren", deadline).ok()?;
        if !children.is_empty() {
            pending.extend(children);
            let role = surface_read::string(&node, "AXRole", deadline).ok()??;
            let interactive = agent_desktop_core::tree::roles::is_interactive_role(
                crate::tree::roles::ax_role_to_str(&role),
            );
            if !interactive
                && crate::tree::properties::capabilities::copy_action_names_with_status(
                    &node, deadline, &mut usage,
                )
                .value?
                .is_empty()
            {
                continue;
            }
        }
        let rect = read_bounds_with_deadline(&node, deadline).ok()??;
        if let Some(visible) = intersect_rects(rect, surface.bounds) {
            frames.push(visible);
        }
    }
    if frames.is_empty() {
        None
    } else {
        Some(frames)
    }
}

#[cfg(test)]
#[path = "tooltip_surfaces_tests.rs"]
mod tests;
