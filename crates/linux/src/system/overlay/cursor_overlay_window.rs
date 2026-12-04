use super::error;
use agent_desktop_core::{AdapterError, Point as CursorPoint};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

pub(super) fn open(display: &str) -> Result<super::Overlay, AdapterError> {
    let (connection, index) = super::super::connect(display)?;
    let screen = &connection.setup().roots[index];
    let argb_visual = super::super::visual::argb_visual(&connection, index)?;
    let visual = screen
        .allowed_depths
        .iter()
        .filter(|depth| depth.depth == 32)
        .flat_map(|depth| &depth.visuals)
        .find(|visual| {
            visual.class == VisualClass::TRUE_COLOR
                && visual.visual_id == argb_visual
                && visual.red_mask == 0xff0000
                && visual.green_mask == 0xff00
                && visual.blue_mask == 0xff
        })
        .ok_or_else(|| AdapterError::not_supported("X11 cursor overlay needs an ARGB visual"))?;
    let colormap = connection.generate_id().map_err(error)?;
    connection
        .create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual.visual_id)
        .map_err(error)?
        .check()
        .map_err(error)?;
    let window = connection.generate_id().map_err(error)?;
    connection
        .create_window(
            32,
            window,
            screen.root,
            0,
            0,
            32,
            40,
            0,
            WindowClass::INPUT_OUTPUT,
            visual.visual_id,
            &CreateWindowAux::new()
                .colormap(colormap)
                .border_pixel(0)
                .background_pixel(0)
                .override_redirect(1),
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection
        .change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"agent-desktop cursor overlay",
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    connection
        .shape_rectangles(
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    let pointer = connection
        .query_pointer(screen.root)
        .map_err(error)?
        .reply()
        .map_err(error)?;
    Ok(super::Overlay {
        connection,
        window,
        point: CursorPoint {
            x: f64::from(pointer.root_x),
            y: f64::from(pointer.root_y),
        },
    })
}

pub(super) fn retain(overlay: super::Overlay, owner: &[u8]) -> Result<(), AdapterError> {
    let atom = overlay
        .connection
        .intern_atom(false, super::super::OWNER)
        .map_err(error)?
        .reply()
        .map_err(error)?
        .atom;
    overlay
        .connection
        .change_property8(
            PropMode::REPLACE,
            overlay.window,
            atom,
            AtomEnum::STRING,
            owner,
        )
        .map_err(error)?
        .check()
        .map_err(error)?;
    overlay
        .connection
        .set_close_down_mode(CloseDown::RETAIN_PERMANENT)
        .map_err(error)?
        .check()
        .map_err(error)?;
    Ok(())
}
