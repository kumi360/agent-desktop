//! A native layer-shell client owns the surfaces across CLI calls. The abstract
//! socket is scoped to the display, state root, user and cursor session.
mod pixels;
mod protocol;
mod scene;
mod surface;

use crate::system::display::{display_env::DisplayEnv, display_server::wayland_socket};
use agent_desktop_core::{AMBIENT_CURSOR_ID, AdapterError, CursorOverlayControl};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::sockopt::socket_peercred,
    process::geteuid,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::{
            fs::MetadataExt,
            net::{SocketAddr, UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, AdapterError>;
const MARKER: &str = "AGENT_DESKTOP_CURSOR_OVERLAY_CHILD";
const CHILD: &str = "wayland-v1";
static CLI: AtomicBool = AtomicBool::new(false);
const MAX_PACKET: u64 = 131072;

fn unavailable() -> AdapterError {
    AdapterError::not_supported("cursor overlay on Wayland")
        .with_details(serde_json::json!({"rendered":false,"cause":"wayland_session"}))
}

fn display() -> Result<PathBuf> {
    let env = DisplayEnv::from_process();
    wayland_socket(&env, env.wayland.as_deref().ok_or_else(unavailable)?).ok_or_else(unavailable)
}

fn address(session: &str) -> Result<SocketAddr> {
    let path = display()?;
    let meta = path.metadata().map_err(|_| unavailable())?;
    let root = agent_desktop_core::session::agent_desktop_dir().map_err(|_| unavailable())?;
    let mut hash = DefaultHasher::new();
    (path, meta.dev(), meta.ino(), root, session).hash(&mut hash);
    let name = format!(
        "agent-desktop-wl-v1-{}-{:016x}",
        geteuid().as_raw(),
        hash.finish()
    );
    SocketAddr::from_abstract_name(name.as_bytes()).map_err(|_| unavailable())
}

fn launch(listener: UnixListener) -> Result<()> {
    if !CLI.load(Ordering::Relaxed) {
        std::thread::Builder::new()
            .spawn(move || {
                let _ = serve(listener);
            })
            .map_err(|_| unavailable())?;
        return Ok(());
    }
    let mut command = Command::new(std::env::current_exe().map_err(|_| unavailable())?);
    command.env_clear().env(MARKER, CHILD);
    for key in [
        "HOME",
        "AGENT_DESKTOP_HOME",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "FONTCONFIG_PATH",
        "FONTCONFIG_FILE",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command
        .process_group(0)
        .current_dir("/")
        .stdin(Stdio::from(OwnedFd::from(listener)))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable())?;
    std::thread::Builder::new()
        .spawn(move || {
            let _ = child.wait();
        })
        .map_err(|_| unavailable())?;
    Ok(())
}

pub(super) fn entry() -> Option<Result<()>> {
    if std::env::var(MARKER).as_deref() != Ok(CHILD) {
        CLI.store(true, Ordering::Relaxed);
        return None;
    }
    Some(
        std::io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| unavailable())
            .and_then(|fd| serve(UnixListener::from(fd))),
    )
}

fn configure(stream: &UnixStream, ms: u64) -> Result<()> {
    if socket_peercred(stream).map_err(|_| unavailable())?.uid != geteuid() {
        return Err(unavailable());
    }
    stream
        .set_read_timeout(Some(Duration::from_millis(ms)))
        .map_err(|_| unavailable())?;
    stream
        .set_write_timeout(Some(Duration::from_millis(500)))
        .map_err(|_| unavailable())
}

pub(super) fn update(control: &CursorOverlayControl) -> Result<()> {
    let target = address(control.session_id())?;
    let mut stream = match UnixStream::connect_addr(&target) {
        Ok(stream) => stream,
        Err(_) if control.is_disable() || control.is_transient() => return Ok(()),
        Err(_) => {
            match UnixListener::bind_addr(&target) {
                Ok(listener) => launch(listener)?,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {}
                Err(_) => return Err(unavailable()),
            }
            UnixStream::connect_addr(&target).map_err(|_| unavailable())?
        }
    };
    configure(&stream, 4000)?;
    let packet = serde_json::to_vec(&(
        control,
        agent_desktop_core::cursor_quiet_requested(),
        agent_desktop_core::cursor_reduce_motion_requested(),
    ))
    .map_err(|_| unavailable())?;
    if packet.len() as u64 > MAX_PACKET {
        return Err(unavailable());
    }
    stream.write_all(&packet).map_err(|_| unavailable())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|_| unavailable())?;
    let mut ack = [0];
    stream.read_exact(&mut ack).map_err(|_| unavailable())?;
    if ack != [1] {
        return Err(unavailable());
    }
    Ok(())
}

fn request(stream: &UnixStream, local: &SocketAddr) -> Result<(CursorOverlayControl, bool, bool)> {
    configure(stream, 500)?;
    let mut data = Vec::new();
    stream
        .take(MAX_PACKET + 1)
        .read_to_end(&mut data)
        .map_err(|_| unavailable())?;
    if data.len() as u64 > MAX_PACKET {
        return Err(unavailable());
    }
    let (control, quiet, reduced): (CursorOverlayControl, bool, bool) =
        serde_json::from_slice(&data).map_err(|_| unavailable())?;
    control.validate()?;
    if address(control.session_id())?.as_abstract_name() != local.as_abstract_name() {
        return Err(unavailable());
    }
    Ok((control, quiet, reduced))
}

fn still_active(session: &str) -> bool {
    if session == AMBIENT_CURSOR_ID {
        return agent_desktop_core::ambient_active();
    }
    agent_desktop_core::session::read_manifest(session)
        .ok()
        .flatten()
        .is_some_and(|m| m.ended_at.is_none() && m.cursor_overlay.is_enabled())
}

fn serve(listener: UnixListener) -> Result<()> {
    let local = listener.local_addr().map_err(|_| unavailable())?;
    let prefix = format!("agent-desktop-wl-v1-{}-", geteuid().as_raw());
    if !local
        .as_abstract_name()
        .is_some_and(|name| name.starts_with(prefix.as_bytes()))
    {
        return Err(unavailable());
    }
    let socket = UnixStream::connect(display()?).map_err(|_| unavailable())?;
    let mut desktop = protocol::Desktop::connect(socket)?;
    let mut scene = scene::Scene::default();
    let mut expiry = Instant::now() + Duration::from_secs(4);
    let mut owner: Option<String> = None;
    let mut check = expiry;
    loop {
        if let Some(session) = owner.as_deref()
            && Instant::now() >= check
        {
            if !still_active(session) {
                return Ok(());
            }
            check = Instant::now() + Duration::from_secs(1);
        }
        let wake = if owner.is_some() {
            check.min(expiry)
        } else {
            expiry
        };
        let end = scene.expire(&mut desktop, wake)?;
        let timeout = end.saturating_duration_since(Instant::now());
        let mut fds = [
            PollFd::new(&listener, PollFlags::IN),
            PollFd::new(&desktop.conn, PollFlags::IN),
        ];
        let ready = poll(
            &mut fds,
            Some(&Timespec::try_from(timeout).map_err(|_| unavailable())?),
        )
        .map_err(|_| unavailable())?;
        if ready == 0 {
            if Instant::now() >= expiry {
                return Ok(());
            }
            continue;
        }
        let incoming = !fds[0].revents().is_empty();
        if !fds[1].revents().is_empty() {
            desktop.receive()?;
        }
        if !incoming {
            continue;
        }
        let (mut stream, _) = listener.accept().map_err(|_| unavailable())?;
        let Ok((control, quiet, reduced)) = request(&stream, &local) else {
            continue;
        };
        scene.apply(&mut desktop, &control, quiet, reduced)?;
        desktop.sync()?;
        let _ = stream.write_all(&[1]);
        if control.is_disable() {
            return Ok(());
        }
        let session = control.session_id();
        let idle = if session == AMBIENT_CURSOR_ID {
            120
        } else {
            900
        };
        expiry = Instant::now() + Duration::from_secs(idle);
        if owner.is_none() && (CLI.load(Ordering::Relaxed) || still_active(session)) {
            owner = Some(session.to_owned());
            check = Instant::now() + Duration::from_secs(1);
        }
    }
}

#[cfg(test)]
#[path = "wayland_tests.rs"]
mod tests;
