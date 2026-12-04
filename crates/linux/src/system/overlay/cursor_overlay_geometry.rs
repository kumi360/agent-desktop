use x11rb::protocol::xproto::{Point, Rectangle};

pub(super) fn silhouette(polygon: &[Point], height: u16) -> Vec<Rectangle> {
    (0..height as i16)
        .filter_map(|y| {
            let mut crossings: Vec<i16> = polygon
                .iter()
                .zip(polygon.iter().cycle().skip(1))
                .filter_map(|(a, b)| {
                    if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
                        Some(
                            (f64::from(a.x)
                                + f64::from(y - a.y) * f64::from(b.x - a.x) / f64::from(b.y - a.y))
                            .round() as i16,
                        )
                    } else {
                        None
                    }
                })
                .collect();
            crossings.sort_unstable();
            Some(Rectangle {
                x: *crossings.first()?,
                y,
                width: (crossings.last()? - crossings.first()? + 1) as u16,
                height: 1,
            })
        })
        .collect()
}

/// Matches the macOS dart at its up-left rest heading.
pub(super) const CODEX_WING: f64 = 12.0;
pub(super) const CODEX_HALF_APEX: f64 = 26.0;
pub(super) const CODEX_NOTCH: f64 = 0.78;
pub(super) const CODEX_RIM: f64 = 1.5;
pub(super) const CODEX_ROUND: f64 = 0.5;
pub(super) const CODEX_SIDE: f64 = 17.0;
/// #650CEB, the fill of the purple codex arrow.
pub(super) const CODEX_FILL_COLOUR: u32 = 0xff65_0ceb;
pub(super) const CODEX_RIM_COLOUR: u32 = 0xffff_ffff;

/// The dart's vertices in window pixels. The outer edge of the rim lands on the
/// window origin, which is the agent's point, like the macOS tip.
pub(super) fn codex_dart(scale: f64) -> Vec<Point> {
    let half = CODEX_HALF_APEX.to_radians();
    let depth = CODEX_WING * half.cos();
    let spread = CODEX_WING * half.sin();
    let shift = CODEX_RIM + CODEX_ROUND;
    let turn = std::f64::consts::FRAC_PI_4;
    [
        (0.0, 0.0),
        (depth, spread),
        (depth * CODEX_NOTCH, 0.0),
        (depth, -spread),
    ]
    .into_iter()
    .map(|(x, y): (f64, f64)| {
        let x = x + shift;
        let (rx, ry) = (
            x * turn.cos() - y * turn.sin(),
            x * turn.sin() + y * turn.cos(),
        );
        Point {
            x: (rx * scale).round() as i16,
            y: (ry * scale).round() as i16,
        }
    })
    .collect()
}
