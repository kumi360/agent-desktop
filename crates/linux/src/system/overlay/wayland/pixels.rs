use super::super::{
    caption, draw,
    text::{self, Pixels},
};
use agent_desktop_core::{AdapterError, CursorLook, CursorOverlayStyle, Rect};
use x11rb::protocol::xproto::Point;

pub(super) fn caption(
    message: &str,
    scale: f64,
    displays: &[Rect],
) -> Result<Pixels, AdapterError> {
    let w = displays.iter().map(|m| m.width as u16).min().unwrap_or(0);
    let h = displays.iter().map(|m| m.height as u16).min().unwrap_or(0);
    let mut pixels = text::render(
        message,
        scale,
        w.saturating_sub(8),
        (h / 2).saturating_sub(30),
    )?;
    for row in caption::silhouette(pixels.width, pixels.height, pixels.radius) {
        let width = usize::from(pixels.width) * 4;
        let start = row.y as usize * width;
        let inset = row.x as usize * 4;
        pixels.data[start..start + inset].fill(0);
        pixels.data[start + width - inset..start + width].fill(0);
    }
    Ok(pixels)
}

fn distance(poly: &[Point], x: f64, y: f64) -> f64 {
    let mut inside = false;
    let mut nearest = f64::INFINITY;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let (ax, ay) = (f64::from(a.x), f64::from(a.y));
        let (dx, dy) = (f64::from(b.x) - ax, f64::from(b.y) - ay);
        if (ay > y) != (ay + dy > y) && x < ax + dx * (y - ay) / dy {
            inside = !inside;
        }
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
        nearest = nearest.min((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2));
    }
    if inside {
        -nearest.sqrt()
    } else {
        nearest.sqrt()
    }
}

fn blend(pixel: &mut [u8], color: u32, coverage: f64) {
    let alpha = coverage.clamp(0., 1.);
    for (dst, src) in pixel.iter_mut().zip(color.to_ne_bytes()) {
        *dst = (f64::from(src) * alpha + f64::from(*dst) * (1. - alpha)).round() as u8;
    }
}

pub(super) fn dart(style: &CursorOverlayStyle) -> Result<(Pixels, i32), AdapterError> {
    if !style.images().is_empty() {
        return Err(AdapterError::not_supported(
            "custom cursor images on Wayland",
        ));
    }
    let scale = style.size();
    let (polygon, inset, width, height, mut data, fill, rim, round) =
        if style.look() == CursorLook::Codex {
            let mut poly = draw::codex_dart(scale);
            let inset = (f64::from(draw::GLOW_INSET) * scale.max(1.)).ceil() as u16;
            for p in &mut poly {
                p.x += inset as i16;
                p.y += inset as i16;
            }
            let side = inset * 2;
            let bg = draw::glow(side, &poly, scale);
            (
                poly,
                inset,
                side,
                side,
                bg,
                draw::CODEX_FILL_COLOUR,
                draw::CODEX_RIM_COLOUR,
                draw::CODEX_ROUND * scale,
            )
        } else {
            let (w, h) = ((24. * scale).ceil() as u16, (32. * scale).ceil() as u16);
            (
                draw::classic(scale),
                0,
                w,
                h,
                vec![0; usize::from(w) * usize::from(h) * 4],
                draw::color(style.fill_rgb()),
                draw::color(style.rim_rgb()),
                -scale,
            )
        };
    let end = inset + (34. * scale).ceil() as u16;
    for y in inset.saturating_sub(2)..end.min(height) {
        for x in inset.saturating_sub(2)..end.min(width) {
            let index = (usize::from(y) * usize::from(width) + usize::from(x)) * 4;
            let pixel = &mut data[index..index + 4];
            let dist = distance(&polygon, f64::from(x) + 0.5, f64::from(y) + 0.5);
            blend(pixel, rim, round + draw::CODEX_RIM * scale + 0.5 - dist);
            blend(pixel, fill, round + 0.5 - dist);
        }
    }
    Ok((
        Pixels {
            width,
            height,
            data,
            radius: 0.,
        },
        i32::from(inset),
    ))
}
