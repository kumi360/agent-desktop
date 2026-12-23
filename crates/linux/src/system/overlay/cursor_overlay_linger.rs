//! Keep just the popup's temporary X11 connection alive after delivery.
//! Closing the final descriptor expires the window without a persistent
//! server resource, an address to reconnect to, or any text in arguments.

use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{draw::Overlay, error};
use agent_desktop_core::{AdapterError, CURSOR_NARRATION_HOLD_MS};

static CLI: AtomicBool = AtomicBool::new(false);
const MARKER: &str = "AGENT_DESKTOP_CURSOR_OVERLAY_CHILD";
const HOLD: &str = "x11-caption-v1";
const REST: &str = "x11-rest-v1";
const TARGET: &str = "AGENT_DESKTOP_X11_REST";

pub(super) fn hold(surface: Overlay) -> Result<(), AdapterError> {
    if CLI.load(Ordering::Relaxed) {
        let exe = std::env::current_exe().map_err(error)?;
        let fd = surface
            .connection
            .stream()
            .as_fd()
            .try_clone_to_owned()
            .map_err(error)?;
        let mut child = Command::new(exe)
            .env_clear()
            .env(MARKER, HOLD)
            .process_group(0)
            .current_dir("/")
            .stdin(Stdio::from(fd))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(error)?;
        std::thread::Builder::new()
            .spawn(move || {
                let _ = child.wait();
            })
            .map_err(error)?;
    } else {
        std::thread::Builder::new()
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(CURSOR_NARRATION_HOLD_MS));
                drop(surface);
            })
            .map_err(error)?;
    }
    Ok(())
}

pub(super) fn watch(display: &str, window: u32, token: u64) -> Result<(), AdapterError> {
    if CLI.load(Ordering::Relaxed) {
        let mut command = Command::new(std::env::current_exe().map_err(error)?);
        command
            .env_clear()
            .env(MARKER, REST)
            .env("DISPLAY", display)
            .env(
                TARGET,
                serde_json::to_string(&(window, token)).map_err(error)?,
            );
        for key in [
            "HOME",
            "XAUTHORITY",
            "AGENT_DESKTOP_HOME",
            "XDG_RUNTIME_DIR",
            "AGENT_DESKTOP_REDUCE_MOTION",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let mut child = command
            .process_group(0)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(error)?;
        std::thread::Builder::new()
            .spawn(move || {
                let _ = child.wait();
            })
            .map_err(error)?;
    } else {
        let display = display.to_owned();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = super::rest::watch(display, window, token);
            })
            .map_err(error)?;
    }
    Ok(())
}

pub(super) fn entry() -> Option<Result<(), AdapterError>> {
    match std::env::var(MARKER).as_deref() {
        Ok(HOLD) => {
            std::thread::sleep(Duration::from_millis(CURSOR_NARRATION_HOLD_MS));
            Some(Ok(()))
        }
        Ok(REST) => Some(run_timer()),
        _ => {
            CLI.store(true, Ordering::Relaxed);
            None
        }
    }
}

fn run_timer() -> Result<(), AdapterError> {
    let display = std::env::var("DISPLAY").map_err(error)?;
    let (window, token) =
        serde_json::from_str(&std::env::var(TARGET).map_err(error)?).map_err(error)?;
    super::rest::watch(display, window, token)
}
