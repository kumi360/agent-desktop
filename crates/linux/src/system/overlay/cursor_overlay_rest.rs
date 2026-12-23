//! A quiet cursor rests without losing its last landing. A fresh request
//! replaces the deadline on the window. Only the matching timer may hide it.

use super::{OWNER, draw::Overlay, error, is_overlay, motion, tag};
use agent_desktop_core::{
    AMBIENT_CURSOR_ID, AdapterError, CURSOR_IDLE_REST_MS, CURSOR_THINK_DELAY_MS,
    CursorOverlayControl, Deadline, FileLock, Point, cursor_quiet_requested,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, MapState, PropMode, Window};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const REST: &[u8] = b"_AGENT_DESKTOP_CURSOR_REST";
const POLL_MS: u64 = CURSOR_THINK_DELAY_MS;

fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn atom(c: &RustConnection, name: &[u8]) -> Result<Atom, AdapterError> {
    Ok(c.intern_atom(false, name)
        .map_err(error)?
        .reply()
        .map_err(error)?
        .atom)
}

fn read(c: &RustConnection, window: Window, key: Atom) -> Option<(u64, u64)> {
    let state = c
        .get_property(false, window, key, AtomEnum::STRING, 0, 32)
        .ok()?
        .reply()
        .ok()?;
    serde_json::from_slice(&state.value).ok()
}

pub(super) fn resting(c: &RustConnection, window: Window) -> Result<bool, AdapterError> {
    Ok(read(c, window, atom(c, REST)?) == Some((0, 0)))
}

pub(super) fn arm(
    display: &str,
    overlay: &Overlay,
    control: &CursorOverlayControl,
) -> Result<(), AdapterError> {
    let c = &overlay.connection;
    let window = overlay.window;
    let key = atom(c, REST)?;
    let delay = if control.session_id() == AMBIENT_CURSOR_ID {
        CURSOR_IDLE_REST_MS
    } else if !cursor_quiet_requested() {
        c.delete_property(window, key).map_err(error)?;
        return Ok(());
    } else if control.is_travel() {
        2500
    } else {
        CURSOR_THINK_DELAY_MS
    };
    let now = clock();
    let prior = read(c, window, key).filter(|(token, until)| *token > 0 && *until > now);
    let token = prior.map_or(now, |(token, _)| token);
    let state = serde_json::to_vec(&(token, now + delay)).map_err(error)?;
    c.change_property8(PropMode::REPLACE, window, key, AtomEnum::STRING, &state)
        .map_err(error)?
        .check()
        .map_err(error)?;
    if prior.is_none() {
        super::linger::watch(display, window, token)?;
    }
    Ok(())
}

pub(super) fn watch(display: String, window: Window, token: u64) -> Result<(), AdapterError> {
    let start = clock();
    let mut wait = POLL_MS;
    loop {
        std::thread::sleep(Duration::from_millis(wait));
        let deadline = Deadline::detached_after(4_000)?;
        let root = agent_desktop_core::session::agent_desktop_dir().map_err(error)?;
        let _lock = FileLock::acquire(
            &root.join(".x11-cursor.lock"),
            deadline,
            "cursor overlay rest",
        )?;
        let target = display.clone();
        let result = crate::system::x11::start(move || retire(&target, window, token))
            .finish(deadline)
            .ok_or_else(|| deadline.timeout_error())??;
        let Some(remaining) = result else {
            return Ok(());
        };
        if clock() < start || remaining > CURSOR_IDLE_REST_MS {
            return Ok(());
        }
        wait = POLL_MS.min(remaining);
    }
}

fn retire(display: &str, window: Window, token: u64) -> Result<Option<u64>, AdapterError> {
    let (connection, _) = super::connect(display)?;
    let key = atom(&connection, REST)?;
    let Some((current, until)) = read(&connection, window, key) else {
        return Ok(None);
    };
    if current != token || token == 0 {
        return Ok(None);
    }
    let remaining = until.saturating_sub(clock());
    if remaining > 0 {
        return Ok(Some(remaining));
    }
    let attrs = connection
        .get_window_attributes(window)
        .map_err(error)?
        .reply()
        .map_err(error)?;
    let geometry = connection
        .get_geometry(window)
        .map_err(error)?
        .reply()
        .map_err(error)?;
    if tag(&connection, window, atom(&connection, OWNER)?)?.is_none()
        || !is_overlay(&connection, window, &attrs, &geometry)?
    {
        return Ok(None);
    }
    let overlay = Overlay {
        connection,
        window,
        point: Point {
            x: f64::from(geometry.x),
            y: f64::from(geometry.y),
        },
    };
    if attrs.map_state == MapState::VIEWABLE {
        motion::fade(Some(&overlay), None, false)?;
    }
    let c = &overlay.connection;
    c.unmap_window(window)
        .map_err(error)?
        .check()
        .map_err(error)?;
    c.delete_property(window, atom(c, b"_NET_WM_WINDOW_OPACITY")?)
        .map_err(error)?;
    c.change_property8(PropMode::REPLACE, window, key, AtomEnum::STRING, b"[0,0]")
        .map_err(error)?
        .check()
        .map_err(error)?;
    Ok(None)
}
