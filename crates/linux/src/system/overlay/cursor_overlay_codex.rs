use super::{
    CODEX_FILL_COLOUR, CODEX_RIM, CODEX_RIM_COLOUR, CODEX_ROUND, CODEX_SIDE, Overlay, codex_dart,
    error,
};
use agent_desktop_core::AdapterError;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;

impl Overlay {
    /// Paints the codex look: a purple navigation dart with a white rim, tip up
    /// and to the left at the window origin. Its colours are fixed, so `--accent`,
    /// `--fill` and `--rim` never recolour it. X11 without a compositor cannot
    /// blend alpha, so the soft glow and the heading turn stay macOS only.
    pub(super) fn paint_codex(&self, scale: f64) -> Result<(), AdapterError> {
        let connection = &self.connection;
        let side = (CODEX_SIDE * scale).ceil() as u16;
        let polygon = codex_dart(scale);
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
        connection
            .poly_fill_rectangle(pixmap, gc, &[all])
            .map_err(error)?;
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
        connection
            .shape_mask(SO::SET, SK::BOUNDING, self.window, 0, 0, mask)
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
