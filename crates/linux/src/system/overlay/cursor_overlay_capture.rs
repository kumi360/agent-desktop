use agent_desktop_core::{AdapterError, Deadline, FileLock};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, MapState, Window};
use x11rb::rust_connection::RustConnection;

use super::{connect, error, is_overlay};

/// A timed caption can expire while a capture is in progress. Its XID can
/// later belong to an unrelated window, so check ownership again on restore.
pub(super) fn present<T>(
    reply: Result<T, x11rb::errors::ReplyError>,
) -> Result<Option<T>, AdapterError> {
    use x11rb::{errors::ReplyError, protocol::ErrorKind};
    match reply {
        Ok(value) => Ok(Some(value)),
        Err(ReplyError::X11Error(wire))
            if matches!(wire.error_kind, ErrorKind::Window | ErrorKind::Drawable) =>
        {
            Ok(None)
        }
        Err(issue) => Err(error(issue)),
    }
}

fn visible_overlay(
    c: &RustConnection,
    window: Window,
    visible: bool,
) -> Result<bool, AdapterError> {
    let Some(attrs) = present(c.get_window_attributes(window).map_err(error)?.reply())? else {
        return Ok(false);
    };
    if !attrs.override_redirect || (attrs.map_state == MapState::VIEWABLE) != visible {
        return Ok(false);
    }
    let Some(geometry) = present(c.get_geometry(window).map_err(error)?.reply())? else {
        return Ok(false);
    };
    is_overlay(c, window, &attrs, &geometry)
}

struct Hidden {
    connection: RustConnection,
    windows: Vec<Window>,
}

impl Hidden {
    fn hide(display: String) -> Result<Self, AdapterError> {
        let (connection, index) = connect(&display)?;
        let root = connection.setup().roots[index].root;
        let mut hidden = Self {
            connection,
            windows: Vec::new(),
        };
        let connection = &hidden.connection;
        for window in connection
            .query_tree(root)
            .map_err(error)?
            .reply()
            .map_err(error)?
            .children
        {
            if visible_overlay(connection, window, true)?
                && present(connection.unmap_window(window).map_err(error)?.check())?.is_some()
            {
                hidden.windows.push(window);
            }
        }
        Ok(hidden)
    }

    fn restore(&mut self) -> Result<(), AdapterError> {
        while let Some(&window) = self.windows.last() {
            if visible_overlay(&self.connection, window, false)? {
                present(self.connection.map_window(window).map_err(error)?.check())?;
            }
            self.windows.pop();
        }
        Ok(())
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for window in &self.windows {
            if visible_overlay(&self.connection, *window, false).unwrap_or(false) {
                let _ = self.connection.map_window(*window);
            }
        }
        let _ = self.connection.flush();
    }
}

pub(crate) fn with_hidden<T>(
    display: &str,
    deadline: Deadline,
    capture: impl FnOnce() -> Result<T, AdapterError>,
) -> Result<T, AdapterError> {
    let root = agent_desktop_core::session::agent_desktop_dir().map_err(error)?;
    let _lock = FileLock::acquire(
        &root.join(".x11-cursor.lock"),
        deadline,
        "cursor overlay capture",
    )?;
    let display = display.to_owned();
    let (ready, readiness) = std::sync::mpsc::channel();
    let (resume, resumed) = std::sync::mpsc::channel::<()>();
    let worker = crate::system::x11::start(move || {
        let mut hidden = match Hidden::hide(display) {
            Ok(hidden) => hidden,
            Err(error) => {
                let _ = ready.send(Err(error));
                return Ok(());
            }
        };
        let _ = ready.send(Ok(()));
        let _ = resumed.recv();
        hidden.restore()
    });
    match readiness.recv_timeout(deadline.remaining()) {
        Ok(Ok(())) => {}
        refused => {
            drop(resume);
            let _ = worker.finish(deadline);
            return Err(match refused {
                Ok(Err(error)) => error,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    AdapterError::internal("The X11 cursor capture worker is unavailable")
                }
                _ => deadline.timeout_error(),
            });
        }
    }
    let result = capture();
    drop(resume);
    let cleanup = Deadline::detached_after(1_500)?;
    worker.finish(cleanup).ok_or_else(|| {
        AdapterError::timeout("The cursor overlay could not be restored after capture")
    })??;
    result
}
