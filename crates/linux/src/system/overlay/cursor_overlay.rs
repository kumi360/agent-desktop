//! A session-scoped X11 overlay retained by the server between adapter calls.
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK};
use x11rb::protocol::xproto::*;

use agent_desktop_core::{AdapterError, CursorOverlayControl, Deadline, FileLock};

#[path = "cursor_overlay_caption.rs"]
mod caption;
#[path = "cursor_overlay_capture.rs"]
mod capture;
#[path = "cursor_overlay_draw.rs"]
mod draw;
#[path = "cursor_overlay_linger.rs"]
mod linger;
#[path = "cursor_overlay_motion.rs"]
mod motion;
#[path = "cursor_overlay_rest.rs"]
mod rest;
#[path = "cursor_overlay_text.rs"]
mod text;
#[path = "cursor_overlay_visual.rs"]
mod visual;

pub(crate) use capture::with_hidden;

fn error(detail: impl std::fmt::Display) -> AdapterError {
    AdapterError::internal("The X11 cursor overlay could not be updated")
        .with_platform_detail(detail.to_string())
}

fn connect(display: &str) -> Result<(x11rb::rust_connection::RustConnection, usize), AdapterError> {
    let (connection, root) = crate::system::x11::control_display::open(display)
        .ok_or_else(|| error("The display did not answer the cursor connection"))?;
    let index = connection
        .setup()
        .roots
        .iter()
        .position(|screen| screen.root == root)
        .ok_or_else(|| error("The cursor display has no root screen"))?;
    Ok((connection, index))
}

pub(crate) fn update(control: &CursorOverlayControl) -> Result<(), AdapterError> {
    control.validate()?;
    let deadline = Deadline::after(4_000)?;
    let display = match crate::system::display::display_server::require(deadline)? {
        crate::system::display::route::Route::X11(display) => display,
        crate::system::display::route::Route::Wayland => {
            return Err(AdapterError::not_supported("cursor overlay on Wayland")
                .with_details(serde_json::json!({"rendered": false, "cause": "wayland_session"})));
        }
    };
    let root = agent_desktop_core::session::agent_desktop_dir().map_err(error)?;
    let _lock = FileLock::acquire(
        &root.join(".x11-cursor.lock"),
        deadline,
        "cursor overlay update",
    )?;
    let control = control.clone();
    crate::system::x11::start(move || apply(&display, &control))
        .finish(deadline)
        .ok_or_else(|| AdapterError::timeout("The X11 cursor overlay did not answer in time"))?
}

#[cfg(test)]
#[path = "cursor_overlay_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cursor_overlay_cli_tests.rs"]
mod cli_tests;

const OWNER: &[u8] = b"_AGENT_DESKTOP_CURSOR_OWNER";
const CAPTION: &[u8] = b"_AGENT_DESKTOP_CURSOR_CAPTION";

pub(crate) fn entry() -> Option<Result<(), AdapterError>> {
    linger::entry()
}

fn tag(
    connection: &x11rb::rust_connection::RustConnection,
    window: Window,
    atom: Atom,
) -> Result<Option<(String, Option<String>)>, AdapterError> {
    let property = connection
        .get_property(false, window, atom, AtomEnum::STRING, 0, 1024)
        .map_err(error)?
        .reply();
    let Ok(property) = property else {
        return Ok(None);
    };
    if property.format != 8 || property.bytes_after != 0 {
        return Ok(None);
    }
    Ok(
        serde_json::from_slice::<(String, Option<String>)>(&property.value)
            .ok()
            .filter(|(session, _)| !session.is_empty()),
    )
}

fn matches(control: &CursorOverlayControl, identity: &(String, Option<String>)) -> bool {
    identity.0 == control.session_id()
        && (control.is_disable()
            || (control.is_transient() && control.agent_id().is_none())
            || identity.1.as_deref() == control.agent_id())
}

pub(in crate::system) fn is_overlay(
    connection: &x11rb::rust_connection::RustConnection,
    window: Window,
    attributes: &GetWindowAttributesReply,
    geometry: &GetGeometryReply,
) -> Result<bool, AdapterError> {
    if !attributes.override_redirect || geometry.depth != 32 {
        return Ok(false);
    }
    let mut tagged = false;
    for name in [OWNER, CAPTION] {
        let atom = connection
            .intern_atom(false, name)
            .map_err(error)?
            .reply()
            .map_err(error)?
            .atom;
        if tag(connection, window, atom)?.is_some() {
            tagged = true;
            break;
        }
    }
    if !tagged {
        return Ok(false);
    }
    Ok(capture::present(
        connection
            .shape_get_rectangles(window, SK::INPUT)
            .map_err(error)?
            .reply(),
    )?
    .is_some_and(|shape| shape.rectangles.is_empty()))
}

fn apply(display: &str, control: &CursorOverlayControl) -> Result<(), AdapterError> {
    let (connection, index) = connect(display)?;
    let root = connection.setup().roots[index].root;
    let atom = connection
        .intern_atom(false, OWNER)
        .map_err(error)?
        .reply()
        .map_err(error)?
        .atom;
    let caption = connection
        .intern_atom(false, CAPTION)
        .map_err(error)?
        .reply()
        .map_err(error)?
        .atom;
    let mut cursors = Vec::new();
    for window in connection
        .query_tree(root)
        .map_err(error)?
        .reply()
        .map_err(error)?
        .children
    {
        if tag(&connection, window, atom)?.is_some_and(|id| matches(control, &id)) {
            cursors.push(window);
        } else if (control.is_enable()
            || control.is_disable()
            || control.is_travel()
            || control.is_transient()
            || control.instruction().is_some_and(|i| i.is_narrated()))
            && tag(&connection, window, caption)?.is_some_and(|id| matches(control, &id))
        {
            let Ok(attrs) = connection
                .get_window_attributes(window)
                .map_err(error)?
                .reply()
            else {
                continue;
            };
            let Ok(geometry) = connection.get_geometry(window).map_err(error)?.reply() else {
                continue;
            };
            if is_overlay(&connection, window, &attrs, &geometry).unwrap_or(false) {
                let request = if control.is_hide() {
                    connection.unmap_window(window)
                } else if control.is_show() {
                    connection.map_window(window)
                } else {
                    connection.destroy_window(window)
                };
                let _ = request.map_err(error)?.check();
            }
        }
    }
    if cursors.is_empty() && !control.is_disable() && !control.is_transient() {
        if control.instruction().is_some_and(|i| {
            matches!(
                i.phase(),
                agent_desktop_core::CursorPhase::Caret
                    | agent_desktop_core::CursorPhase::CaretFollow
            )
        }) {
            return Ok(());
        }
        let (overlay, _) = draw::Overlay::surface(display)?;
        motion::show(display, &overlay, control, true)?;
        overlay.retain(
            &serde_json::to_vec(&(control.session_id(), control.agent_id())).map_err(error)?,
        )?;
    }
    let mut farewell_pending = true;
    for window in cursors {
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
        if !is_overlay(&connection, window, &attrs, &geometry)? {
            return Err(error(
                "The cursor ownership property names an incompatible window",
            ));
        }
        if control.is_hide() {
            connection
                .unmap_window(window)
                .map_err(error)?
                .check()
                .map_err(error)?;
            continue;
        }
        if control.is_show() {
            if rest::resting(&connection, window)? {
                continue;
            }
            connection
                .map_window(window)
                .map_err(error)?
                .check()
                .map_err(error)?;
            continue;
        }
        let (paint, _) = connect(display)?;
        let overlay = draw::Overlay {
            connection: paint,
            window,
            point: agent_desktop_core::Point {
                x: f64::from(geometry.x),
                y: f64::from(geometry.y),
            },
        };
        if control.is_disable() {
            if attrs.map_state == MapState::VIEWABLE && std::mem::take(&mut farewell_pending) {
                let _ = motion::finish(display, &overlay, control);
            }
            connection
                .kill_client(window)
                .map_err(error)?
                .check()
                .map_err(error)?;
        } else {
            motion::show(display, &overlay, control, false)?;
        }
    }
    Ok(())
}
