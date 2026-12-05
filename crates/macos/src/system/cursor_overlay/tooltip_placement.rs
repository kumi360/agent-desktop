//! Retain the preferred cursor offset when it is clear. Otherwise choose the
//! nearest clear rectangle, or leave the chip hidden if the display is full.
use crate::tree::element_bounds::intersect_rects;
use agent_desktop_core::{Point, Rect, cursor_overlay::place_tooltip_clear_of_controls};

pub(super) fn clear(rect: Rect, screen: &Rect, occupied: &[Rect]) -> bool {
    rect.x >= screen.x
        && rect.y >= screen.y
        && rect.x + rect.width <= screen.x + screen.width
        && rect.y + rect.height <= screen.y + screen.height
        && occupied.iter().all(|r| intersect_rects(rect, *r).is_none())
}

pub(super) fn place(
    tip: &Point,
    size: (f64, f64),
    screen: &Rect,
    target: Option<&Rect>,
    peers: &[Rect],
    occupied: &[Rect],
) -> Option<Rect> {
    let preferred = place_tooltip_clear_of_controls(tip, size, screen, target, peers);
    let pointer = Rect {
        x: tip.x - 0.5,
        y: tip.y - 0.5,
        width: 1.,
        height: 1.,
    };
    let mut blocked = occupied.to_vec();
    blocked.extend(peers.iter().copied());
    blocked.extend(target.copied());
    blocked.push(pointer);
    if target.is_none() && !occupied.is_empty() {
        blocked.extend(parked_clearance(tip, size, occupied));
    }
    if clear(preferred, screen, &blocked) {
        return Some(preferred);
    }
    nearest_clear(preferred, screen, &mut blocked)
}

/// Space the parked cursor still has to leave empty: the chat row above each
/// known control, one button-width on either side of it, and the same reach
/// around the cursor itself when those rects are in the wrong place.
fn parked_clearance(tip: &Point, chip: (f64, f64), controls: &[Rect]) -> Vec<Rect> {
    let (width, height) = chip;
    let mut extra = Vec::with_capacity(controls.len() * 2 + 1);
    for control in controls {
        extra.push(Rect {
            x: control.x - width,
            y: control.y - (height + 8.),
            width: control.width + width * 2.,
            height: height + 8.,
        });
        let side = 64.;
        extra.push(Rect {
            x: control.x - side,
            y: control.y - 16.,
            width: control.width + side * 2.,
            height: control.height + 32.,
        });
    }
    let above = height + 48. + 8.;
    extra.push(Rect {
        x: tip.x - 88.,
        y: tip.y - above,
        width: 176.,
        height: above + 32.,
    });
    extra
}

/// At each horizontal obstacle edge, find free vertical intervals. The nearest
/// legal position is at such an edge, a display edge, or the preferred x.
fn nearest_clear(preferred: Rect, screen: &Rect, blocked: &mut [Rect]) -> Option<Rect> {
    let max_x = screen.x + screen.width - preferred.width;
    let max_y = screen.y + screen.height - preferred.height;
    if max_x < screen.x || max_y < screen.y {
        return None;
    }
    let mut xs = vec![screen.x, max_x, preferred.x.clamp(screen.x, max_x)];
    for r in blocked.iter() {
        xs.extend(
            [r.x - preferred.width, r.x + r.width]
                .into_iter()
                .filter(|x| (screen.x..=max_x).contains(x)),
        );
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    blocked.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut best: Option<(f64, Rect)> = None;
    for x in xs {
        let mut consider = |min_y: f64, end_y: f64| {
            let end_y = end_y.min(max_y);
            if min_y > end_y {
                return;
            }
            let y = preferred.y.clamp(min_y, end_y);
            let score = (x - preferred.x).powi(2) + (y - preferred.y).powi(2);
            if best.as_ref().is_none_or(|(current, _)| score < *current) {
                best = Some((score, Rect { x, y, ..preferred }));
            }
        };
        let mut y = screen.y;
        for r in blocked
            .iter()
            .filter(|r| x < r.x + r.width && r.x < x + preferred.width)
        {
            consider(y, r.y - preferred.height);
            y = y.max(r.y + r.height);
        }
        consider(y, max_y);
    }
    best.map(|(_, r)| r).filter(|&r| clear(r, screen, blocked))
}

#[cfg(test)]
#[path = "tooltip_placement_tests.rs"]
mod tests;
