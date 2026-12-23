use super::{Result, unavailable};
use agent_desktop_core::Rect;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap,
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_output, wl_region, wl_registry, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1 as manager, zxdg_output_v1 as logical,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

pub(super) struct Desktop {
    pub conn: Connection,
    queue: EventQueue<State>,
    pub qh: QueueHandle<State>,
    pub state: State,
}
#[derive(Default)]
pub(super) struct State {
    pub compositor: Option<wl_compositor::WlCompositor>,
    pub shm: Option<wl_shm::WlShm>,
    pub shell: Option<shell::ZwlrLayerShellV1>,
    manager: Option<manager::ZxdgOutputManagerV1>,
    outputs: BTreeMap<u32, Output>,
    synced: bool,
    closed: bool,
    pub pending: Option<layer::ZwlrLayerSurfaceV1>,
}

struct Output {
    handle: wl_output::WlOutput,
    logical: Option<logical::ZxdgOutputV1>,
    origin: Option<(i32, i32)>,
    size: Option<(i32, i32)>,
}
impl Desktop {
    pub fn connect(stream: UnixStream) -> Result<Self> {
        let conn = Connection::from_socket(stream).map_err(|_| unavailable())?;
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        conn.display().get_registry(&qh, ());
        let mut desktop = Self {
            conn,
            queue,
            qh,
            state: State::default(),
        };
        desktop.sync()?;
        let s = &desktop.state;
        if s.compositor.is_none() || s.shm.is_none() || s.shell.is_none() || s.manager.is_none() {
            return Err(unavailable());
        }
        desktop.sync()?;
        desktop.displays()?;
        Ok(desktop)
    }

    pub fn displays(&self) -> Result<Vec<(wl_output::WlOutput, Rect)>> {
        let screens: Vec<_> = self
            .state
            .outputs
            .values()
            .filter_map(|out| {
                let ((x, y), (w, h)) = (out.origin?, out.size?);
                (w > 0 && h > 0).then(|| {
                    (
                        out.handle.clone(),
                        Rect {
                            x: x.into(),
                            y: y.into(),
                            width: w.into(),
                            height: h.into(),
                        },
                    )
                })
            })
            .collect();
        if screens.is_empty() {
            return Err(unavailable());
        }
        Ok(screens)
    }

    pub fn flush(&self) -> Result<()> {
        self.conn.flush().map_err(|_| unavailable())
    }

    pub fn receive(&mut self) -> Result<()> {
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return Err(unavailable()),
            }
        }
        self.dispatch()
    }

    fn dispatch(&mut self) -> Result<()> {
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(|_| unavailable())?;
        if self.state.closed {
            return Err(unavailable());
        }
        self.flush()
    }

    pub fn sync(&mut self) -> Result<()> {
        self.state.synced = false;
        self.conn.display().sync(&self.qh, ());
        self.dispatch()?;
        let end = Instant::now() + Duration::from_millis(650);
        while !self.state.synced || self.state.pending.is_some() {
            let left = end.saturating_duration_since(Instant::now());
            let mut fds = [PollFd::new(&self.conn, PollFlags::IN)];
            if left.is_zero()
                || poll(
                    &mut fds,
                    Some(&Timespec::try_from(left).map_err(|_| unavailable())?),
                )
                .unwrap_or(0)
                    == 0
            {
                return Err(unavailable());
            }
            self.receive()?;
        }
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                match interface.as_str() {
                    "wl_compositor" => {
                        s.compositor = Some(registry.bind(name, version.min(4), q, ()))
                    }
                    "wl_shm" => s.shm = Some(registry.bind(name, 1, q, ())),
                    "zwlr_layer_shell_v1" => {
                        s.shell = Some(registry.bind(name, version.min(4), q, ()))
                    }
                    "zxdg_output_manager_v1" => {
                        s.manager = Some(registry.bind(name, version.min(3), q, ()))
                    }
                    "wl_output" => {
                        s.outputs.insert(
                            name,
                            Output {
                                handle: registry.bind(name, version.min(3), q, ()),
                                logical: None,
                                origin: None,
                                size: None,
                            },
                        );
                    }
                    _ => return,
                }
                if let Some(manager) = &s.manager {
                    for (&id, out) in &mut s.outputs {
                        out.logical
                            .get_or_insert_with(|| manager.get_xdg_output(&out.handle, q, id));
                    }
                }
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(output) = s.outputs.remove(&name) {
                    if let Some(logical) = output.logical {
                        logical.destroy();
                    }
                    if output.handle.version() >= 3 {
                        output.handle.release();
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<logical::ZxdgOutputV1, u32> for State {
    fn event(
        s: &mut Self,
        _: &logical::ZxdgOutputV1,
        event: logical::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(out) = s.outputs.get_mut(id) else {
            return;
        };
        match event {
            logical::Event::LogicalPosition { x, y } => out.origin = Some((x, y)),
            logical::Event::LogicalSize { width, height } => out.size = Some((width, height)),
            _ => {}
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        s: &mut Self,
        layer: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            layer::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                if s.pending.as_ref() == Some(layer) {
                    s.pending = None;
                }
            }
            layer::Event::Closed => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.synced = true;
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_output::WlOutput);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore shell::ZwlrLayerShellV1);
delegate_noop!(State: ignore manager::ZxdgOutputManagerV1);

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
