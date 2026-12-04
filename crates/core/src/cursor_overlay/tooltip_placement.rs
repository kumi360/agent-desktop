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
    let mut rect = flip_tooltip_rect(tip, &default, visible, target);
    for prior in earlier {
        if overlaps(&rect, prior) {
            rect.y = prior.y + prior.height + 6.0;
        }
    }
    let valid = |r: &Rect| {
        r.x >= visible.x
            && r.y >= visible.y
            && r.x + r.width <= visible.x + visible.width
            && r.y + r.height <= visible.y + visible.height
            && !target.is_some_and(|t| overlaps(r, t))
            && !(tip.x >= r.x && tip.x <= r.x + r.width && tip.y >= r.y && tip.y <= r.y + r.height)
            && earlier.iter().all(|p| !overlaps(r, p))
    };
    if valid(&rect) {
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
    for obstacle in target.into_iter().chain(earlier) {
        xs.extend([obstacle.x - size.0 - 8.0, obstacle.x + obstacle.width + 8.0]);
        ys.extend([
            obstacle.y - size.1 - 8.0,
            obstacle.y + obstacle.height + 6.0,
            obstacle.y + obstacle.height + 8.0,
        ]);
    }
    for y in ys {
        for x in &xs {
            let r = Rect {
                x: *x,
                y,
                width: size.0,
                height: size.1,
            };
            if valid(&r) {
                return r;
            }
        }
    }
    flip_tooltip_rect(tip, &default, visible, target)
}
