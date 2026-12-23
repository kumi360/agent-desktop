//! Each caption owns a separate, short-lived connection. The server releases
//! its pixmap and window together when the hold expires, even if the CLI exits.

use super::{CAPTION, draw::Overlay, error, linger, text};
use agent_desktop_core::{AdapterError, Point, Rect, place_label};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt, CreateGCAux, ImageFormat,
    ImageOrder, PropMode, Rectangle, Screen, StackMode,
};
use x11rb::wrapper::ConnectionExt as _;

pub(super) struct Caption {
    surface: Overlay,
    monitors: Vec<Rect>,
    size: (f64, f64),
    offset: (f64, f64),
}

impl Caption {
    pub(super) fn new(
        display: &str,
        owner: &[u8],
        message: &str,
        scale: f64,
        route: (&Point, &Point),
    ) -> Result<Self, AdapterError> {
        let (surface, index) = Overlay::surface(display)?;
        let connection = &surface.connection;
        let screen = &connection.setup().roots[index];
        let monitors = screens(&surface, screen);
        let width = monitors.iter().map(|m| m.width as u16).min().unwrap_or(0);
        let height = monitors.iter().map(|m| m.height as u16).min().unwrap_or(0);
        let pixels = text::render(
            message,
            scale,
            width.saturating_sub(8),
            (height / 2).saturating_sub(30),
        )?;
        let size = (f64::from(pixels.width), f64::from(pixels.height));
        paint(&surface, pixels)?;
        let atom = connection
            .intern_atom(false, CAPTION)
            .map_err(error)?
            .reply()
            .map_err(error)?
            .atom;
        connection
            .change_property8(
                PropMode::REPLACE,
                surface.window,
                atom,
                AtomEnum::STRING,
                owner,
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
        let landing = monitor(&monitors, route.1);
        let preferred = place_label(route.1, size, landing);
        let offset = (preferred.x - route.1.x, preferred.y - route.1.y);
        let caption = Self {
            surface,
            monitors,
            size,
            offset,
        };
        caption.move_to(route.0)?;

        Ok(caption)
    }

    pub(super) fn move_to(&self, point: &Point) -> Result<(), AdapterError> {
        let screen = monitor(&self.monitors, point);
        let (w, h) = self.size;
        let x = (point.x + self.offset.0).clamp(screen.x, screen.x + screen.width - w);
        let proposed = point.y + self.offset.1;
        let y = if proposed >= screen.y && proposed + h <= screen.y + screen.height {
            proposed
        } else {
            place_label(point, self.size, screen).y
        };
        self.surface.move_to(&Point { x, y })
    }

    pub(super) fn linger(self) -> Result<(), AdapterError> {
        linger::hold(self.surface)
    }

    pub(super) fn surface(&self) -> &Overlay {
        &self.surface
    }
}

fn screens(surface: &Overlay, root: &Screen) -> Vec<Rect> {
    let monitors = surface
        .connection
        .randr_get_monitors(root.root, true)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| {
            reply
                .monitors
                .into_iter()
                .filter(|m| m.width > 0 && m.height > 0)
                .map(|m| Rect {
                    x: f64::from(m.x),
                    y: f64::from(m.y),
                    width: f64::from(m.width),
                    height: f64::from(m.height),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if monitors.is_empty() {
        vec![Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(root.width_in_pixels),
            height: f64::from(root.height_in_pixels),
        }]
    } else {
        monitors
    }
}

fn monitor<'a>(monitors: &'a [Rect], point: &Point) -> &'a Rect {
    monitors
        .iter()
        .find(|m| {
            point.x >= m.x && point.x < m.x + m.width && point.y >= m.y && point.y < m.y + m.height
        })
        .unwrap_or(&monitors[0])
}

fn silhouette(width: u16, height: u16, radius: f64) -> Vec<Rectangle> {
    let radius = radius.min(f64::from(width) / 2.0);
    (0..height)
        .map(|y| {
            let distance = (radius - f64::from(y.min(height - y - 1)) - 0.5).max(0.0);
            let inset = (radius - (radius * radius - distance * distance).sqrt()).round() as u16;
            Rectangle {
                x: inset as i16,
                y: y as i16,
                width: width.saturating_sub(2 * inset),
                height: 1,
            }
        })
        .collect()
}

fn paint(surface: &Overlay, pixels: text::Pixels) -> Result<(), AdapterError> {
    let connection = &surface.connection;
    let text::Pixels {
        width,
        height,
        radius,
        mut data,
    } = pixels;
    if (connection.setup().image_byte_order == ImageOrder::LSB_FIRST)
        != cfg!(target_endian = "little")
    {
        data.chunks_exact_mut(4).for_each(|pixel| pixel.reverse());
    }
    let pixmap = connection.generate_id().map_err(error)?;
    let gc = connection.generate_id().map_err(error)?;
    connection
        .create_pixmap(32, pixmap, surface.window, width, height)
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection
        .create_gc(gc, pixmap, &CreateGCAux::new())
        .map_err(error)?
        .check()
        .map_err(error)?;
    let stride = usize::from(width) * 4;
    let budget = usize::from(connection.setup().maximum_request_length) * 4;
    let rows = (budget.saturating_sub(32) / stride).max(1);
    for (i, chunk) in data.chunks(stride * rows).enumerate() {
        connection
            .put_image(
                ImageFormat::Z_PIXMAP,
                pixmap,
                gc,
                width,
                (chunk.len() / stride) as u16,
                0,
                (i * rows) as i16,
                0,
                32,
                chunk,
            )
            .map_err(error)?
            .check()
            .map_err(error)?;
    }
    connection
        .configure_window(
            surface.window,
            &ConfigureWindowAux::new()
                .width(u32::from(width))
                .height(u32::from(height))
                .stack_mode(StackMode::ABOVE),
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection
        .change_window_attributes(
            surface.window,
            &x11rb::protocol::xproto::ChangeWindowAttributesAux::new().background_pixmap(pixmap),
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection
        .shape_rectangles(
            SO::SET,
            SK::BOUNDING,
            ClipOrdering::UNSORTED,
            surface.window,
            0,
            0,
            &silhouette(width, height, radius),
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection.free_gc(gc).map_err(error)?;
    connection.free_pixmap(pixmap).map_err(error)?;
    Ok(())
}
