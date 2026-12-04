use agent_desktop_core::{
    AdapterError, CursorLook, CursorOverlayControl, CursorOverlayStyle, Point as CursorPoint,
};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

use super::error;

#[path = "cursor_overlay_geometry.rs"]
mod geometry;
#[path = "cursor_overlay_window.rs"]
mod window;
use geometry::{CODEX_RIM, CODEX_ROUND, CODEX_SIDE, silhouette};

pub(super) const CODEX_FILL_COLOUR: u32 = geometry::CODEX_FILL_COLOUR;
pub(super) const CODEX_RIM_COLOUR: u32 = geometry::CODEX_RIM_COLOUR;

pub(super) fn codex_dart(scale: f64) -> Vec<Point> {
    geometry::codex_dart(scale)
}

pub(super) struct Overlay {
    pub(super) connection: RustConnection,
    pub(super) window: Window,
    pub(super) point: CursorPoint,
}

impl Overlay {
    pub(super) fn open(display: &str) -> Result<Self, AdapterError> {
        window::open(display)
    }

    pub(super) fn update(&mut self, control: &CursorOverlayControl) -> Result<(), AdapterError> {
        let connection = &self.connection;
        if control.is_hide() {
            connection
                .unmap_window(self.window)
                .map_err(error)?
                .check()
                .map_err(error)?;
            return Ok(());
        }
        if let Some(instruction) = control.instruction() {
            self.point = instruction.destination().clone();
        }
        if let Some(style) = control.style() {
            self.paint(style)?;
        }
        connection
            .configure_window(
                self.window,
                &ConfigureWindowAux::new()
                    .x(self.point.x.round() as i32)
                    .y(self.point.y.round() as i32)
                    .stack_mode(StackMode::ABOVE),
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .map_window(self.window)
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .get_input_focus()
            .map_err(error)?
            .reply()
            .map_err(error)?;
        Ok(())
    }

    fn paint(&self, style: &CursorOverlayStyle) -> Result<(), AdapterError> {
        if !style.images().is_empty() {
            return Err(AdapterError::not_supported("custom cursor images on X11"));
        }
        if style.look() == CursorLook::Codex {
            return self.paint_codex(style.size());
        }
        let connection = &self.connection;
        let scale = style.size();
        let width = (24.0 * scale).ceil() as u16;
        let height = (32.0 * scale).ceil() as u16;
        let pixmap = connection.generate_id().map_err(error)?;
        connection
            .create_pixmap(32, pixmap, self.window, width, height)
            .map_err(error)?
            .check()
            .map_err(error)?;
        let gc = connection.generate_id().map_err(error)?;
        connection
            .create_gc(gc, pixmap, &CreateGCAux::new().foreground(0))
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .poly_fill_rectangle(
                pixmap,
                gc,
                &[Rectangle {
                    x: 0,
                    y: 0,
                    width,
                    height,
                }],
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        let polygon: Vec<Point> = [
            (0., 0.),
            (0., 24.),
            (6., 18.),
            (11., 29.),
            (16., 26.),
            (11., 16.),
            (21., 16.),
        ]
        .into_iter()
        .map(|(x, y)| Point {
            x: (x * scale) as i16,
            y: (y * scale) as i16,
        })
        .collect();
        let color = |rgb: [f64; 3]| {
            0xff000000
                | ((rgb[0] * 255.0).round() as u32) << 16
                | ((rgb[1] * 255.0).round() as u32) << 8
                | (rgb[2] * 255.0).round() as u32
        };
        connection
            .change_gc(gc, &ChangeGCAux::new().foreground(color(style.fill_rgb())))
            .map_err(error)?;
        connection
            .fill_poly(
                pixmap,
                gc,
                PolyShape::NONCONVEX,
                CoordMode::ORIGIN,
                &polygon,
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        let mut outline = polygon.clone();
        outline.push(polygon[0]);
        connection
            .change_gc(gc, &ChangeGCAux::new().foreground(color(style.rim_rgb())))
            .map_err(error)?;
        connection
            .poly_line(CoordMode::ORIGIN, pixmap, gc, &outline)
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .configure_window(
                self.window,
                &ConfigureWindowAux::new()
                    .width(u32::from(width))
                    .height(u32::from(height)),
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
            .shape_rectangles(
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                self.window,
                0,
                0,
                &silhouette(&polygon, height),
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .clear_area(false, self.window, 0, 0, 0, 0)
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .free_gc(gc)
            .map_err(error)?
            .check()
            .map_err(error)?;
        connection
            .free_pixmap(pixmap)
            .map_err(error)?
            .check()
            .map_err(error)?;
        Ok(())
    }

    /// Paints the codex look: a purple navigation dart with a white rim, tip up
    /// and to the left at the window origin. Its colours are fixed, so `--accent`,
    /// `--fill` and `--rim` never recolour it. X11 without a compositor cannot
    /// blend alpha, so the soft glow and the heading turn stay macOS only.
    fn paint_codex(&self, scale: f64) -> Result<(), AdapterError> {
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

    pub(super) fn retain(self, owner: &[u8]) -> Result<(), AdapterError> {
        window::retain(self, owner)
    }
}
