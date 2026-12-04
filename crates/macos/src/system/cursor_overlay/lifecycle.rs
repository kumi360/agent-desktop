//! Overlay lifetime, ownership checks and cleanup.

use agent_desktop_core::session::{self, SessionManifest};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FAREWELL_RETIRE_GRACE_MS: u64 = agent_desktop_core::CURSOR_FAREWELL_HOLD_MS + 1_200;

/// Which file this process was started from, so it can tell when a new
/// build has been installed over it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BuildIdentity {
    path: PathBuf,
    device: u64,
    inode: u64,
    modified: i64,
}

impl BuildIdentity {
    pub(super) fn current() -> Option<Self> {
        Self::of(&std::env::current_exe().ok()?)
    }

    pub(super) fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_path_buf(),
            device: metadata.dev(),
            inode: metadata.ino(),
            modified: metadata.mtime(),
        })
    }

    /// True when the file at the start path is no longer the one this
    /// process was started from (replaced, or removed).
    pub(super) fn replaced(&self) -> bool {
        Self::of(&self.path).is_none_or(|now| now != *self)
    }
}

/// Whether an overlay should leave now: its build was replaced, or it has
/// had nothing to show for `idle_exit` (never in the middle of a drag).
pub(super) fn should_retire(
    build: Option<&BuildIdentity>,
    quiet_for: Duration,
    idle_exit: Duration,
    dragging: bool,
) -> bool {
    if build.is_some_and(BuildIdentity::replaced) {
        return true;
    }
    !dragging && quiet_for >= idle_exit
}

/// The shared short-socket directory contains endpoints from multiple profiles.
/// Only a manifest from this root (or its salted ambient endpoint) can establish
/// ownership of a live socket. Unknown peers are left to their own cleanup.
pub(super) fn retire_other_overlays(session_id: &str) {
    let (Ok(root), Ok(directories), Ok(manifests)) = (
        session::agent_desktop_dir(),
        super::endpoint::socket_directories(),
        session::list_sessions(),
    ) else {
        return;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed).ok())
        .unwrap_or(0);
    for socket in overlay_sockets(&directories) {
        let Some(name) = socket.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let current = super::endpoint::belongs_to_session(&root, name, session_id);
        let mut matches = manifests
            .iter()
            .filter(|manifest| super::endpoint::belongs_to_session(&root, name, &manifest.id));
        let known = matches.next();
        let ambient =
            super::endpoint::belongs_to_session(&root, name, agent_desktop_core::AMBIENT_CURSOR_ID);
        let expired = |manifest: &SessionManifest| retirable_session(manifest, now);
        let may_retire = (ambient || known.is_some_and(expired))
            && matches.all(expired)
            && known.is_none_or(|manifest| {
                session::read_manifest(&manifest.id)
                    .ok()
                    .flatten()
                    .as_ref()
                    .is_some_and(expired)
            });
        match overlay_owner(&socket) {
            Owner::Live(pid) if !current && may_retire => {
                if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
                    tracing::info!(pid, socket = %name, "retired another cursor overlay from this profile");
                }
            }
            Owner::Dead
                if (ambient
                    || known.is_some()
                    || super::endpoint::is_profile_local(&root, &socket))
                    && left_behind(&socket) =>
            {
                let _ = std::fs::remove_file(&socket);
            }
            _ => {}
        }
    }
}

fn retirable_session(manifest: &SessionManifest, now: u64) -> bool {
    if !manifest.cursor_overlay.is_enabled() {
        return true;
    }
    manifest.ended_at.map_or_else(
        || !manifest.cursor_overlay.is_multi_agent(),
        |ended| now.saturating_sub(ended) >= FAREWELL_RETIRE_GRACE_MS,
    )
}

pub(super) fn is_overlay_socket_name(name: &str) -> bool {
    name.strip_prefix(".cursor-overlay-")
        .and_then(|rest| rest.strip_suffix(".sock"))
        .is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .split('-')
                    .all(|part| part.len() == 16 && part.bytes().all(|b| b.is_ascii_hexdigit()))
        })
}

fn overlay_sockets(directories: &[PathBuf]) -> Vec<PathBuf> {
    let mut sockets = Vec::new();
    for directory in directories {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if is_overlay_socket_name(&name.to_string_lossy())
                && super::endpoint::is_private_socket(&path)
            {
                sockets.push(path);
            }
        }
    }
    sockets.sort();
    sockets
}

/// Who is behind an overlay socket file.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Owner {
    /// A live agent-desktop overlay process of this user other than this one.
    Live(i32),
    /// Nobody listens: the file was left behind by an overlay that is gone.
    Dead,
    /// Anything else, which the sweep leaves alone.
    Other,
}

pub(super) fn overlay_owner(socket: &Path) -> Owner {
    let stream = match UnixStream::connect(socket) {
        Ok(stream) => stream,
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
            return Owner::Dead;
        }
        Err(_) => return Owner::Other,
    };
    let Some(pid) = peer_pid(&stream) else {
        return Owner::Other;
    };
    drop(stream);
    if pid <= 1 || pid == std::process::id() as i32 || !is_agent_desktop(pid) {
        return Owner::Other;
    }
    Owner::Live(pid)
}

/// A dead socket is removed only once it is a few seconds old, so a socket
/// another overlay has just bound and is about to listen on is never taken.
fn left_behind(socket: &Path) -> bool {
    std::fs::symlink_metadata(socket)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age >= Duration::from_secs(10))
}

fn peer_pid(stream: &UnixStream) -> Option<i32> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    let status = unsafe {
        libc::getsockopt(
            std::os::fd::AsRawFd::as_raw_fd(stream),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut len,
        )
    };
    (status == 0 && pid > 0).then_some(pid)
}

fn is_agent_desktop(pid: i32) -> bool {
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let written =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if written <= 0 {
        return false;
    }
    buffer.truncate(written as usize);
    let path = PathBuf::from(String::from_utf8_lossy(&buffer).into_owned());
    path.file_stem().and_then(|stem| stem.to_str()) == Some("agent-desktop")
}

/// An ambient overlay (commands run without a session) leaves the screen
/// after this long with nothing to show; the next action brings it back.
const AMBIENT_IDLE_EXIT: Duration = Duration::from_secs(120);
/// A session overlay whose agent has gone quiet this long (a harness that
/// was killed or never ran `session end`) leaves instead of lingering.
const SESSION_IDLE_EXIT: Duration = Duration::from_secs(900);

pub(super) fn idle_exit_for(session_id: &str) -> Duration {
    if session_id == agent_desktop_core::AMBIENT_CURSOR_ID {
        AMBIENT_IDLE_EXIT
    } else {
        SESSION_IDLE_EXIT
    }
}

pub(super) fn session_active(session_id: &str, agent_id: Option<&str>) -> bool {
    if session_id == agent_desktop_core::AMBIENT_CURSOR_ID {
        return agent_id.is_none() && agent_desktop_core::ambient_active();
    }
    agent_desktop_core::session::read_manifest(session_id)
        .ok()
        .flatten()
        .is_some_and(|manifest| {
            manifest.ended_at.is_none()
                && manifest.cursor_overlay.is_enabled()
                && !(manifest.cursor_overlay.is_multi_agent() && agent_id.is_none())
        })
}

/// Whether the session was ended on purpose (`session end` records when),
/// rather than expired, deleted underneath or switched off. Only a completed
/// session says so on screen; any other leaves with a quiet fade.
pub(super) fn session_completed(session_id: &str) -> bool {
    session_id != agent_desktop_core::AMBIENT_CURSOR_ID
        && agent_desktop_core::session::read_manifest(session_id)
            .ok()
            .flatten()
            .is_some_and(|manifest| manifest.ended_at.is_some())
}

/// Waits up to `timeout` for the next control, waking as soon as one
/// connects, so a control is drawn within the frame it was sent in rather
/// than after a fixed sleep.
pub(super) fn wait_for_connection(listener: &std::os::unix::net::UnixListener, timeout: Duration) {
    let mut ready = libc::pollfd {
        fd: std::os::fd::AsRawFd::as_raw_fd(listener),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    unsafe { libc::poll(&mut ready, 1, millis) };
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "parent_watch_tests.rs"]
mod parent_watch_tests;

pub(super) fn parent_disconnected(fd: i32, parent: i32) -> bool {
    if parent <= 1 {
        return true;
    }
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN | libc::POLLHUP,
        revents: 0,
    };
    unsafe { libc::poll(&mut poll, 1, 0) };
    poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
        || (poll.revents & libc::POLLIN != 0 && {
            let mut byte = 0_u8;
            (unsafe {
                libc::recv(
                    fd,
                    (&raw mut byte).cast(),
                    1,
                    libc::MSG_PEEK | libc::MSG_DONTWAIT,
                )
            }) == 0
        })
}

pub(super) fn owner_gone() -> bool {
    let Ok(owner) = std::env::var("AGENT_DESKTOP_CURSOR_OWNER_PID") else {
        return false;
    };
    let Ok(pid) = owner.parse::<i32>() else {
        return true;
    };
    let fd = std::env::var("AGENT_DESKTOP_CURSOR_OWNER_FD")
        .ok()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    (unsafe { libc::kill(pid, 0) }) != 0 || parent_disconnected(fd, pid)
}

pub(super) fn initial_control()
-> Result<agent_desktop_core::CursorOverlayControl, agent_desktop_core::AdapterError> {
    if let Ok(payload) = std::env::var("AGENT_DESKTOP_CURSOR_INITIAL") {
        let control: agent_desktop_core::CursorOverlayControl = serde_json::from_str(&payload)
            .map_err(|e| agent_desktop_core::AdapterError::internal(e.to_string()))?;
        control.validate()?;
        Ok(control)
    } else {
        super::child::read_control(std::io::stdin())
    }
}

pub(super) fn external_stop_requested() -> bool {
    std::env::var_os("AGENT_DESKTOP_CURSOR_STOP_FILE")
        .is_some_and(|path| std::path::Path::new(&path).exists())
}

fn external_done_message() -> Option<String> {
    let path = std::env::var_os("AGENT_DESKTOP_CURSOR_DONE_FILE")?;
    std::fs::read_to_string(path).ok()
}

pub(super) fn check_forced_exit(at: Option<&agent_desktop_core::Point>) -> bool {
    if super::tooltip::stopped() || external_stop_requested() {
        super::session_flow::stopped(at);
        return true;
    }
    if let Some(message) = external_done_message() {
        super::session_flow::farewell_with_message(at, Some(&message));
        return true;
    }
    owner_gone()
}
