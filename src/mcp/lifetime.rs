use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use agent_desktop_core::{
    CursorOverlayConfig,
    session::{
        ArtifactsMode, SessionManifest, SessionTraceMode, agent_desktop_dir, read_manifest,
        write_manifest,
    },
};

static STOPPED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn stop_signal(_: i32) {
    STOPPED.store(true, Ordering::Relaxed);
}

pub(super) fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
        || std::env::var_os("AGENT_DESKTOP_STOP_SIGNAL_FILE")
            .is_some_and(|p| std::path::Path::new(&p).exists())
}

#[cfg(unix)]
pub(super) fn initial_parent_pid() -> i32 {
    unsafe { libc::getppid() }
}

#[cfg(not(unix))]
pub(super) fn initial_parent_pid() -> i32 {
    0
}

#[cfg(unix)]
pub(super) fn parent_exited(initial_ppid: i32) -> bool {
    if initial_ppid <= 1 {
        return false;
    }
    let current = unsafe { libc::getppid() };
    current != initial_ppid || current <= 1 || unsafe { libc::kill(initial_ppid, 0) } != 0
}

#[cfg(not(unix))]
pub(super) fn parent_exited(_initial_ppid: i32) -> bool {
    false
}

fn write_marker(env_key: &str, payload: &[u8]) {
    if let Some(path) = std::env::var_os(env_key) {
        let path = std::path::PathBuf::from(path);
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, payload).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

pub(super) fn publish_stop() {
    if std::env::var_os("AGENT_DESKTOP_STOP_SIGNAL_FILE")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|signal| signal.trim() == "abort")
    {
        return;
    }
    write_marker("AGENT_DESKTOP_CURSOR_STOP_FILE", b"stopped_by_user\n");
}

pub(super) fn publish_done(steps: Option<u64>) {
    let message = steps
        .filter(|steps| *steps > 0)
        .map_or_else(|| "Done".into(), |steps| format!("Done · {steps} steps"));
    write_marker("AGENT_DESKTOP_CURSOR_DONE_FILE", message.as_bytes());
}

fn now_millis() -> u64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    u64::try_from(millis).unwrap_or(u64::MAX)
}

/// Ensures `--session <id> mcp` has an active on-disk manifest with the brass
/// cursor overlay enabled so session overlays and Tooltip v2 always render.
pub(super) fn ensure_session_manifest(session_id: &str, multi_agent: bool) {
    if read_manifest(session_id).ok().flatten().is_some() {
        return;
    }
    let Ok(config) = CursorOverlayConfig::enabled(None, 6) else {
        return;
    };
    let manifest = SessionManifest {
        id: session_id.to_owned(),
        name: std::env::var("AGENT_DESKTOP_AGENT_NAME")
            .ok()
            .filter(|name| !name.trim().is_empty()),
        created_at: now_millis(),
        ended_at: None,
        trace: SessionTraceMode::Off,
        artifacts: ArtifactsMode::Events,
        cursor_overlay: config.with_multi_agent(multi_agent),
    };
    let _ = write_manifest(&manifest);
}

/// Marks an auto-bootstrapped or active session ended on natural turn completion
/// so the overlay shows `"Done"` (`2 s`) instead of vanishing silently.
pub(super) fn end_session_manifest(session_id: &str) {
    let Ok(Some(mut manifest)) = read_manifest(session_id) else {
        return;
    };
    if manifest.ended_at.is_none() {
        manifest.ended_at = Some(now_millis());
        let _ = write_manifest(&manifest);
    }
}

#[cfg(unix)]
pub(super) fn start() -> Option<std::os::unix::net::UnixStream> {
    use std::os::fd::AsRawFd;
    let (read, write) = std::os::unix::net::UnixStream::pair().ok()?;
    let fd = read.as_raw_fd();
    if let Ok(root) = agent_desktop_dir() {
        unsafe {
            std::env::set_var(
                "AGENT_DESKTOP_CURSOR_STOP_FILE",
                root.join(format!("mcp-stop-{}", std::process::id())),
            );
            std::env::set_var(
                "AGENT_DESKTOP_CURSOR_DONE_FILE",
                root.join(format!("mcp-done-{}", std::process::id())),
            );
        }
    }
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, 0);
        libc::signal(libc::SIGTERM, stop_signal as libc::sighandler_t);
        std::env::set_var("AGENT_DESKTOP_CURSOR_OWNER_FD", fd.to_string());
        std::env::set_var(
            "AGENT_DESKTOP_CURSOR_OWNER_PID",
            std::process::id().to_string(),
        );
    }
    std::mem::forget(read);
    Some(write)
}

#[cfg(not(unix))]
pub(super) fn start() -> Option<()> {
    None
}
