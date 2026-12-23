use super::{
    CODEX_FILL_COLOUR, CODEX_RIM, CODEX_RIM_COLOUR, CODEX_ROUND, CODEX_SIDE, Overlay, codex_dart,
    error,
};
use agent_desktop_core::AdapterError;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;

/// Uncomposited darts are at most 68 px square at 4x. A composited dart
/// always occupies a larger square with the hotspot at its exact centre.
/// This preserves the landing between CLI calls, even across scale changes.
pub(in super::super) const GLOW_INSET: u16 = 46;

pub(in super::super) fn retained_point(geometry: &GetGeometryReply) -> agent_desktop_core::Point {
    let inset = if geometry.width == geometry.height && geometry.width >= 2 * GLOW_INSET {
        f64::from(geometry.width / 2)
    } else {
        0.0
    };
    agent_desktop_core::Point {
        x: f64::from(geometry.x) + inset,
        y: f64::from(geometry.y) + inset,
    }
}

/// Premultiplied ARGB using the same radial falloff as the Windows renderer.
pub(in super::super) fn glow(side: u16, polygon: &[Point], scale: f64) -> Vec<u8> {
    let n = usize::from(side);
    let mut data = vec![0u8; n * n * 4];
    let cx = polygon.iter().map(|p| f64::from(p.x)).sum::<f64>() / 4.0;
    let cy = polygon.iter().map(|p| f64::from(p.y)).sum::<f64>() / 4.0;
    let factor = -0.5 / (11.6 * scale).powi(2);
    let limit = (36.0 * scale).powi(2);
    for (i, pixel) in data.chunks_exact_mut(4).enumerate() {
        let dx = (i % n) as f64 + 0.5 - cx;
        let dy = (i / n) as f64 + 0.5 - cy;
        let d2 = dx * dx + dy * dy;
        if d2 < limit {
            let alpha = 0.86 * (d2 * factor).exp();
            let channel = |value: f64| (value * alpha).round() as u32;
            let argb = (channel(255.0) << 24)
                | (channel(155.0) << 16)
                | (channel(92.0) << 8)
                | channel(255.0);
            pixel.copy_from_slice(&argb.to_ne_bytes());
        }
    }
    data
}

impl Overlay {
    /// Keep the original shaped dart when there is no compositor to blend alpha.
    pub(super) fn paint_codex(&mut self, scale: f64) -> Result<(), AdapterError> {
        let connection = &self.connection;
        let composited = crate::system::x11::capture::compositing::read(connection, self.screen)
            .unwrap_or(false);
        let mut polygon = codex_dart(scale);
        let side = if composited {
            self.inset = (f64::from(GLOW_INSET) * scale.max(1.0)).ceil() as u16;
            for p in &mut polygon {
                p.x += self.inset as i16;
                p.y += self.inset as i16;
            }
            self.inset * 2
        } else {
            (CODEX_SIDE * scale).ceil() as u16
        };
        let rim = ((CODEX_RIM + CODEX_ROUND) * 2.0 * scale).round().max(1.0) as u32;
        let round = ((CODEX_ROUND * 2.0 * scale).round().max(1.0)) as u32;
        let mut outline = polygon.clone();
        outline.push(polygon[0]);
        let pixmap = connection.generate_id().map_err(error)?;
        connection
            .create_pixmap(32, pixmap, self.window, side, side)
            .map_err(error)?
            .check()
            .map_err(error)?;
        let mask = connection.generate_id().map_err(error)?;
        connection
            .create_pixmap(1, mask, self.window, side, side)
            .map_err(error)?
            .check()
            .map_err(error)?;
        let gc = connection.generate_id().map_err(error)?;
        connection
            .create_gc(gc, pixmap, &CreateGCAux::new().foreground(0))
            .map_err(error)?
            .check()
            .map_err(error)?;
        let mask_gc = connection.generate_id().map_err(error)?;
        connection
            .create_gc(mask_gc, mask, &CreateGCAux::new().foreground(0))
            .map_err(error)?
            .check()
            .map_err(error)?;
        let all = Rectangle {
            x: 0,
            y: 0,
            width: side,
            height: side,
        };
        if composited {
            let mut pixels = glow(side, &polygon, scale);
            super::super::visual::upload(connection, pixmap, gc, side, &mut pixels)?;
        } else {
            connection
                .poly_fill_rectangle(pixmap, gc, &[all])
                .map_err(error)?;
        }
        connection
            .poly_fill_rectangle(mask, mask_gc, &[all])
            .map_err(error)?;
        let stroke = |drawable: Drawable, gc: Gcontext, colour: u32, width: u32| {
            connection
                .change_gc(
                    gc,
                    &ChangeGCAux::new()
                        .foreground(colour)
                        .line_width(width)
                        .join_style(JoinStyle::ROUND)
                        .cap_style(CapStyle::ROUND),
                )
                .map_err(error)?;
            connection
                .poly_line(CoordMode::ORIGIN, drawable, gc, &outline)
                .map_err(error)?;
            connection
                .fill_poly(
                    drawable,
                    gc,
                    PolyShape::NONCONVEX,
                    CoordMode::ORIGIN,
                    &polygon,
                )
                .map_err(error)?;
            Ok::<(), AdapterError>(())
        };
        stroke(mask, mask_gc, 1, rim)?;
        stroke(pixmap, gc, CODEX_RIM_COLOUR, rim)?;
        stroke(pixmap, gc, CODEX_FILL_COLOUR, round)?;
        connection
            .configure_window(
                self.window,
                &ConfigureWindowAux::new()
                    .width(u32::from(side))
                    .height(u32::from(side)),
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .change_window_attributes(
                self.window,
                &ChangeWindowAttributesAux::new().background_pixmap(pixmap),
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        let shape = if composited { x11rb::NONE } else { mask };
        connection
            .shape_mask(SO::SET, SK::BOUNDING, self.window, 0, 0, shape)
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .clear_area(false, self.window, 0, 0, 0, 0)
            .map_err(error)?
            .check()
            .map_err(error)?;
        for gc in [gc, mask_gc] {
            connection
                .free_gc(gc)
                .map_err(error)?
                .check()
                .map_err(error)?;
        }
        for pixmap in [pixmap, mask] {
            connection
                .free_pixmap(pixmap)
                .map_err(error)?
                .check()
                .map_err(error)?;
        }
        Ok(())
    }
}
