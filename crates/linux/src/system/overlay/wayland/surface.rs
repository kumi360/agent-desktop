use super::super::text::Pixels;
use super::{Result, protocol::Desktop, unavailable};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{fs::File, io::Write, os::fd::AsFd};
use wayland_client::protocol::{wl_output::WlOutput, wl_shm, wl_surface::WlSurface};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer,
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

struct LayerWindow {
    output: WlOutput,
    surface: WlSurface,
    layer: ZwlrLayerSurfaceV1,
}
impl Drop for LayerWindow {
    fn drop(&mut self) {
        self.layer.destroy();
        self.surface.destroy();
    }
}
impl LayerWindow {
    fn create(d: &mut Desktop, output: &WlOutput, pixels: &Pixels, x: i32, y: i32) -> Result<Self> {
        let compositor = d.state.compositor.as_ref().ok_or_else(unavailable)?;
        let shell = d.state.shell.as_ref().ok_or_else(unavailable)?;
        let surface = compositor.create_surface(&d.qh, ());
        let empty = compositor.create_region(&d.qh, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();
        let layer = shell.get_layer_surface(
            &surface,
            Some(output),
            Layer::Overlay,
            "agent-desktop".into(),
            &d.qh,
            (),
        );
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_anchor(Anchor::Top | Anchor::Left);
        layer.set_exclusive_zone(-1);
        layer.set_size(pixels.width.into(), pixels.height.into());
        layer.set_margin(y, 0, 0, x);
        d.state.pending = Some(layer.clone());
        surface.commit();
        d.sync()?;
        Ok(Self {
            surface,
            layer,
            output: output.clone(),
        })
    }

    fn paint(&self, d: &Desktop, pixels: &Pixels, alpha: f64) -> Result<()> {
        let shm = d.state.shm.as_ref().ok_or_else(unavailable)?;
        let fd = memfd_create(c"agent-desktop", MemfdFlags::CLOEXEC).map_err(|_| unavailable())?;
        let mut file = File::from(fd);
        let faded;
        let bytes = if alpha < 1. {
            faded = pixels
                .data
                .iter()
                .map(|&v| (f64::from(v) * alpha).round() as u8)
                .collect::<Vec<_>>();
            &faded
        } else {
            &pixels.data
        };
        file.write_all(bytes).map_err(|_| unavailable())?;
        let pool = shm.create_pool(file.as_fd(), bytes.len() as i32, &d.qh, ());
        let (w, h) = (i32::from(pixels.width), i32::from(pixels.height));
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, &d.qh, ());
        pool.destroy();
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage(0, 0, w, h);
        self.surface.commit();
        buffer.destroy();
        Ok(())
    }
}

pub(super) struct Sprite {
    pub pixels: Pixels,
    window: Option<LayerWindow>,
    alpha: f64,
}
impl Sprite {
    pub fn new(pixels: Pixels) -> Self {
        Self {
            pixels,
            window: None,
            alpha: 1.,
        }
    }
    pub fn hide(&mut self) {
        self.window = None;
    }
    pub fn opacity(&mut self, d: &Desktop, alpha: f64) -> Result<()> {
        if let Some(window) = &self.window {
            window.paint(d, &self.pixels, alpha)?;
        }
        self.alpha = alpha;
        Ok(())
    }
    pub fn place(&mut self, d: &mut Desktop, output: &WlOutput, x: i32, y: i32) -> Result<()> {
        if let Some(window) = self.window.as_ref().filter(|w| w.output == *output) {
            window.layer.set_margin(y, 0, 0, x);
            window.surface.commit();
        } else {
            let window = LayerWindow::create(d, output, &self.pixels, x, y)?;
            window.paint(d, &self.pixels, self.alpha)?;
            self.window = Some(window);
        }
        Ok(())
    }
}
