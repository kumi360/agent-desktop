//! Pango shapes and wraps the desktop font, including fallback glyphs and
//! right-to-left text. Load it only when an X11 caption is actually needed.
//! This keeps the CLI and the other adapters usable on a minimal installation.

use agent_desktop_core::{
    AdapterError, LABEL_FONT_POINTS, LABEL_PILL_HEIGHT, LABEL_PILL_MAX_WIDTH, LABEL_PILL_PADDING,
};
use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

type Handle = *mut c_void;
type Release = unsafe extern "C" fn(Handle);

struct Owned(Handle, Release);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) };
    }
}

fn owned(pointer: Handle, release: Release) -> Result<Owned, AdapterError> {
    if pointer.is_null() {
        return Err(super::error("Could not allocate the X11 caption surface"));
    }
    Ok(Owned(pointer, release))
}

fn unavailable() -> AdapterError {
    AdapterError::not_supported("X11 cursor labels require PangoCairo")
}

/// Keep one reference for the process. Pango caches font objects and GObject
/// type registrations even after a layout is released.
fn library() -> Result<Handle, AdapterError> {
    static LIBRARY: OnceLock<usize> = OnceLock::new();
    let ptr = *LIBRARY.get_or_init(|| unsafe {
        libc::dlopen(
            c"libpangocairo-1.0.so.0".as_ptr(),
            libc::RTLD_LOCAL | libc::RTLD_NOW,
        ) as usize
    });
    if ptr == 0 {
        return Err(unavailable());
    }
    Ok(ptr as Handle)
}

macro_rules! symbols {
    ($lib:ident, $($name:ident($($arg:ty),*) $(-> $out:ty)?;)+) => {
        $(
            let address = unsafe {
                libc::dlsym($lib, concat!(stringify!($name), "\0").as_ptr().cast())
            };
            if address.is_null() {
                return Err(unavailable());
            }
            let $name = unsafe {
                std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) $(-> $out)?>(address)
            };
        )+
    };
}

pub(super) struct Pixels {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) radius: f64,
    pub(super) data: Vec<u8>,
}

pub(super) fn render(
    text: &str,
    scale: f64,
    width: u16,
    height: u16,
) -> Result<Pixels, AdapterError> {
    let lib = library()?;
    symbols!(lib,
        cairo_image_surface_create(c_int,c_int,c_int) -> Handle;
        cairo_surface_destroy(Handle);
        cairo_surface_status(Handle) -> c_int;
        cairo_create(Handle) -> Handle;
        cairo_destroy(Handle);
        cairo_status(Handle) -> c_int;
        cairo_set_source_rgb(Handle,f64,f64,f64);
        cairo_paint(Handle);
        cairo_move_to(Handle,f64,f64);
        cairo_surface_flush(Handle);
        cairo_image_surface_get_data(Handle) -> *const u8;
        pango_cairo_create_layout(Handle) -> Handle;
        pango_cairo_show_layout(Handle,Handle);
        pango_font_description_from_string(*const c_char) -> Handle;
        pango_font_description_set_absolute_size(Handle,f64);
        pango_font_description_free(Handle);
        pango_layout_set_font_description(Handle,Handle);
        pango_layout_set_text(Handle,*const c_char,c_int);
        pango_layout_set_width(Handle,c_int);
        pango_layout_set_wrap(Handle,c_int);
        pango_layout_set_alignment(Handle,c_int);
        pango_layout_get_pixel_size(Handle,*mut c_int,*mut c_int);
        g_object_unref(Handle);
    );
    const PANGO_SCALE: i32 = 1024;
    const ARGB32: i32 = 0;
    const WRAP_WORD_CHAR: i32 = 2;
    const CENTER: i32 = 1;
    let max_width = i32::from(width).min((LABEL_PILL_MAX_WIDTH * scale).round() as i32);
    let padding = (LABEL_PILL_PADDING * scale).ceil() as i32;
    let max_text = max_width - 2 * padding;
    if max_text <= 0 || text.is_empty() || text.len() > 4096 || text.contains('\0') {
        return Err(super::error("Invalid X11 cursor label"));
    }
    unsafe {
        let scratch = owned(
            cairo_image_surface_create(ARGB32, 1, 1),
            cairo_surface_destroy,
        )?;
        let measure = owned(cairo_create(scratch.0), cairo_destroy)?;
        let layout = owned(pango_cairo_create_layout(measure.0), g_object_unref)?;
        let font = owned(
            pango_font_description_from_string(c"Sans Medium".as_ptr()),
            pango_font_description_free,
        )?;
        pango_font_description_set_absolute_size(
            font.0,
            LABEL_FONT_POINTS * scale * f64::from(PANGO_SCALE),
        );
        pango_layout_set_font_description(layout.0, font.0);
        pango_layout_set_text(layout.0, text.as_ptr().cast(), text.len() as i32);
        pango_layout_set_wrap(layout.0, WRAP_WORD_CHAR);
        let (mut w, mut h) = (0, 0);
        pango_layout_get_pixel_size(layout.0, &mut w, &mut h);
        let body = w.clamp(1, max_text);
        pango_layout_set_width(layout.0, body * PANGO_SCALE);
        pango_layout_set_alignment(layout.0, CENTER);
        pango_layout_get_pixel_size(layout.0, &mut w, &mut h);
        let min_height = (LABEL_PILL_HEIGHT * scale).ceil() as i32;
        let total_height = min_height.max(h + (8.0 * scale).round() as i32);
        if w > body || h < 1 || total_height > i32::from(height) {
            return Err(super::error("The cursor label does not fit the display"));
        }
        let total_width = body + 2 * padding;
        let image = owned(
            cairo_image_surface_create(ARGB32, total_width, total_height),
            cairo_surface_destroy,
        )?;
        let ctx = owned(cairo_create(image.0), cairo_destroy)?;
        cairo_set_source_rgb(ctx.0, 0.0, 0.0, 0.0);
        cairo_paint(ctx.0);
        cairo_set_source_rgb(ctx.0, 1.0, 1.0, 1.0);
        cairo_move_to(ctx.0, f64::from(padding), f64::from(total_height - h) / 2.0);
        pango_cairo_show_layout(ctx.0, layout.0);
        cairo_surface_flush(image.0);
        let bytes = cairo_image_surface_get_data(image.0);
        if bytes.is_null() || cairo_surface_status(image.0) != 0 || cairo_status(ctx.0) != 0 {
            return Err(super::error("Could not render the X11 cursor label"));
        }
        let len = total_width as usize * total_height as usize * 4;
        Ok(Pixels {
            width: total_width as u16,
            height: total_height as u16,
            radius: f64::from(min_height) / 2.0,
            data: std::slice::from_raw_parts(bytes, len).to_vec(),
        })
    }
}
