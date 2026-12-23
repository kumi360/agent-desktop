//! The macOS navigation dart in top-down pixels. The white rim lands on the
//! hotspot. The body turns around that point and eases back when travel ends.

use super::raster::{self, Paint, Surface, SurfaceMapping};
use agent_desktop_core::{Point, Rect};
use std::time::{Duration, Instant};

const REST: f64 = 45.0;
const WING: f64 = 12.0;
const HALF_APEX: f64 = 26.0;
const NOTCH: f64 = 0.78;
const ROUND: f64 = 0.5;
const RIM: f64 = 1.5;
const SIGMA: f64 = 11.6;
const REACH: f64 = 36.0;

pub(super) struct Heading {
    angle: f64,
    moved: Option<Instant>,
}

impl Default for Heading {
    fn default() -> Self {
        Self {
            angle: REST,
            moved: None,
        }
    }
}

impl Heading {
    pub(super) fn degrees(&self) -> f64 {
        self.angle
    }

    pub(super) fn follow(&mut self, from: &Point, to: &Point) {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let distance = dx.hypot(dy);
        if (0.6..=420.0).contains(&distance) {
            self.turn(dy.atan2(dx).to_degrees() + 180.0, 0.38);
            self.moved = Some(Instant::now());
        }
    }

    pub(super) fn turning(&self) -> bool {
        self.moved.is_some()
    }

    pub(super) fn settle(&mut self) -> bool {
        if self
            .moved
            .is_none_or(|at| at.elapsed() < Duration::from_millis(90))
        {
            return false;
        }
        self.turn(REST, 0.2);
        if self.angle == REST {
            self.moved = None;
        }
        true
    }

    fn turn(&mut self, target: f64, follow: f64) {
        let gap = (target - self.angle + 180.0).rem_euclid(360.0) - 180.0;
        self.angle = if gap.abs() < 0.05 {
            target
        } else {
            self.angle + gap * follow
        }
        .rem_euclid(360.0);
    }
}

pub(super) fn draw(
    surface: &mut Surface,
    mapping: &SurfaceMapping,
    tip: &Point,
    degrees: f64,
    phase: f64,
) {
    let press = (std::f64::consts::PI * (phase * 300.0 / 160.0).clamp(0.0, 1.0)).sin();
    let scale = mapping.scale * (1.0 - 0.1 * press);
    let (sine, cosine) = degrees.to_radians().sin_cos();
    let origin_x = tip.x - mapping.origin.x;
    let origin_y = tip.y - mapping.origin.y;
    let local = |x: f64, y: f64| {
        (
            origin_x + scale * (cosine * x - sine * y),
            origin_y + scale * (sine * x + cosine * y),
        )
    };
    let (spread, depth) = HALF_APEX.to_radians().sin_cos();
    let (spread, depth) = (spread * WING, depth * WING);
    let shift = RIM + ROUND;
    let points = [
        local(shift, 0.0),
        local(shift + depth, spread),
        local(shift + depth * NOTCH, 0.0),
        local(shift + depth, -spread),
    ];
    let center = local(shift + depth * (2.0 + NOTCH) / 4.0, 0.0);
    glow(surface, center, mapping.scale * (1.0 + 0.18 * press));
    let radius = (WING + shift + shift) * scale;
    let bounds = Rect {
        x: origin_x - radius,
        y: origin_y - radius,
        width: 2.0 * radius,
        height: 2.0 * radius,
    };
    for (stroke, rgb) in [
        (shift, [1.0; 3]),
        (ROUND, [101.0 / 255.0, 12.0 / 255.0, 235.0 / 255.0]),
    ] {
        raster::fill_region(surface, &bounds, &Paint { rgb, alpha: 1.0 }, |x, y| {
            raster::point_in_polygon(&points, x, y)
                || raster::distance_to_polygon(&points, x, y) <= stroke * scale
        });
    }
}

fn glow(surface: &mut Surface, (cx, cy): (f64, f64), scale: f64) {
    let r = REACH * scale;
    let factor = -0.5 / (SIGMA * scale).powi(2);
    let paint = Paint {
        rgb: [155.0 / 255.0, 92.0 / 255.0, 1.0],
        alpha: 0.86,
    };
    let x0 = ((cx - r).floor() as i32).max(0);
    let x1 = ((cx + r).ceil() as i32).min(surface.width);
    let y0 = ((cy - r).floor() as i32).max(0);
    let y1 = ((cy + r).ceil() as i32).min(surface.height);
    for y in y0..y1 {
        let dy2 = (f64::from(y) + 0.5 - cy).powi(2);
        for x in x0..x1 {
            let d2 = (f64::from(x) + 0.5 - cx).powi(2) + dy2;
            if d2 < r * r {
                surface.blend(x, y, &paint, (d2 * factor).exp());
            }
        }
    }
}
