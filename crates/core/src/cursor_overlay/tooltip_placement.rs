use crate::{Point, Rect};

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

pub fn flip_tooltip_rect(tip: &Point, rect: &Rect, visible: &Rect, target: Option<&Rect>) -> Rect {
    let mut r = *rect;
    if r.x + r.width > visible.x + visible.width - 8.0 {
        r.x = tip.x - 8.0 - r.width;
    }
    if r.y + r.height > visible.y + visible.height - 8.0 {
        r.y = target.map_or(tip.y, |t| t.y) - 8.0 - r.height;
    }
    r.x = r.x.clamp(
        visible.x,
        (visible.x + visible.width - r.width).max(visible.x),
    );
    r.y = r.y.clamp(
        visible.y,
        (visible.y + visible.height - r.height).max(visible.y),
    );
    r
}

/// The row above the control. A new message sits there, and a bottom-edge flip
/// used to land the chip on that row. The band is one chip tall and wide enough
/// that a chip beside a narrow control still cannot cover the row.
fn row_above(target: &Rect, size: (f64, f64)) -> Rect {
    Rect {
        x: target.x - size.0,
        y: target.y - size.1,
        width: target.width + size.0 * 2.0,
        height: size.1,
    }
}

fn on_screen(r: &Rect, visible: &Rect) -> bool {
    r.x >= visible.x
        && r.y >= visible.y
        && r.x + r.width <= visible.x + visible.width
        && r.y + r.height <= visible.y + visible.height
}

fn covers_tip(r: &Rect, tip: &Point) -> bool {
    tip.x >= r.x && tip.x <= r.x + r.width && tip.y >= r.y && tip.y <= r.y + r.height
}

/// The controls sitting directly under the cursor's target. The default slot
/// is just below that target, which is how a search field's chip covered the
/// Done header and a picker's chip covered the next picker.
pub fn control_row_under(target: &Rect, tip: &Point, chip: (f64, f64)) -> Rect {
    let left = target.x.min(tip.x + 14.0);
    let right = (target.x + target.width).max(tip.x + 14.0 + chip.0);
    Rect {
        x: left,
        y: target.y + target.height,
        width: (right - left).max(chip.0),
        height: chip.1,
    }
}

/// The row under the caret, plus the slot a chip drops into after clearing
/// that row. A title caret's chip used to land there and cover the Priority
/// value and the Release picker.
fn form_stack_under(target: &Rect, tip: &Point, chip: (f64, f64)) -> Rect {
    let below = control_row_under(target, tip, chip);
    let left = below.x.min(tip.x - chip.0 - 8.0);
    let right = below.x + below.width;
    Rect {
        x: left,
        y: below.y,
        width: (right - left).max(chip.0),
        height: below.height + chip.1 + 6.0,
    }
}

/// Places the chip off `target` and off the form rows under it. `controls`
/// are any further fields, pickers, or buttons the chip must not cover.
pub fn place_tooltip_clear_of_controls(
    tip: &Point,
    size: (f64, f64),
    visible: &Rect,
    target: Option<&Rect>,
    controls: &[Rect],
) -> Rect {
    let mut obstacles = Vec::with_capacity(controls.len() + 1);
    if let Some(target) = target {
        obstacles.push(form_stack_under(target, tip, size));
    }
    obstacles.extend(controls.iter().copied());
    compute_tooltip_placement(tip, size, visible, target, &obstacles)
}

pub fn compute_tooltip_placement(
    tip: &Point,
    size: (f64, f64),
    visible: &Rect,
    target: Option<&Rect>,
    earlier: &[Rect],
) -> Rect {
    let mut default = Rect {
        x: tip.x + 14.0,
        y: tip.y + 22.0,
        width: size.0,
        height: size.1,
    };
    if target.is_some_and(|t| overlaps(&default, t)) {
        default.y = target.map_or(default.y, |t| t.y + t.height + 8.0);
    }
    let band = target.map(|t| row_above(t, size));
    let mut rect = flip_tooltip_rect(tip, &default, visible, target);
    let mut pushed = false;
    for prior in earlier {
        if overlaps(&rect, prior) {
            rect.y = prior.y + prior.height + 6.0;
            pushed = true;
        }
    }
    let clear = |r: &Rect, avoid_row: bool| {
        if !on_screen(r, visible) {
            return false;
        }
        if target.is_some_and(|t| overlaps(r, t)) {
            return false;
        }
        if avoid_row && band.as_ref().is_some_and(|b| overlaps(r, b)) {
            return false;
        }
        if covers_tip(r, tip) {
            return false;
        }
        earlier.iter().all(|p| !overlaps(r, p))
    };
    // A chip that only had to move down is the one that covered the next
    // picker row. Look for a nearer slot that stays off that stack first.
    if !pushed && clear(&rect, true) {
        return rect;
    }
    let mut xs = vec![
        default.x,
        tip.x - size.0 - 8.0,
        visible.x,
        visible.x + visible.width - size.0,
    ];
    let mut ys = vec![
        default.y,
        tip.y - size.1 - 8.0,
        visible.y,
        visible.y + visible.height - size.1,
    ];
    if let Some(t) = target {
        ys.insert(0, t.y - size.1 - size.1);
        ys.insert(1, t.y + t.height + 8.0);
    }
    for obstacle in target.into_iter().chain(earlier) {
        xs.extend([obstacle.x - size.0 - 8.0, obstacle.x + obstacle.width + 8.0]);
        ys.extend([
            obstacle.y - size.1 - 8.0,
            obstacle.y + obstacle.height + 6.0,
            obstacle.y + obstacle.height + 8.0,
        ]);
    }
    let mut best: Option<(bool, f64, Rect)> = None;
    for avoid_row in [true, false] {
        for y in &ys {
            for x in &xs {
                let r = Rect {
                    x: *x,
                    y: *y,
                    width: size.0,
                    height: size.1,
                };
                if !clear(&r, avoid_row) {
                    continue;
                }
                let dx = r.x + r.width / 2.0 - tip.x;
                let dy = r.y + r.height / 2.0 - tip.y;
                let score = dx * dx + dy * dy;
                let replace = match best {
                    None => true,
                    Some((kept_clear_of_row, kept, _)) => {
                        (avoid_row && !kept_clear_of_row)
                            || (avoid_row == kept_clear_of_row && score < kept)
                    }
                };
                if replace {
                    best = Some((avoid_row, score, r));
                }
            }
        }
    }
    if let Some((_, _, chosen)) = best {
        return chosen;
    }
    if clear(&rect, true) {
        return rect;
    }
    let flipped = flip_tooltip_rect(tip, &default, visible, target);
    if let Some(t) = target {
        if overlaps(&flipped, t) {
            let above = Rect {
                x: flipped.x.clamp(
                    visible.x,
                    (visible.x + visible.width - size.0).max(visible.x),
                ),
                y: (t.y - 8.0 - size.1).max(visible.y),
                width: size.0,
                height: size.1,
            };
            if on_screen(&above, visible) && !overlaps(&above, t) {
                return above;
            }
        }
    }
    flipped
}
