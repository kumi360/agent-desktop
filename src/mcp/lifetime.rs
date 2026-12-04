use std::sync::atomic::{AtomicBool, Ordering};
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

pub(super) fn publish_stop() {
    if let Some(path) = std::env::var_os("AGENT_DESKTOP_CURSOR_STOP_FILE") {
        let path = std::path::PathBuf::from(path);
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, b"stopped_by_user\n").is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

#[cfg(unix)]
pub(super) fn start() -> Option<std::os::unix::net::UnixStream> {
    use std::os::fd::AsRawFd;
    let (read, write) = std::os::unix::net::UnixStream::pair().ok()?;
    let fd = read.as_raw_fd();
    if let Ok(root) = agent_desktop_core::session::agent_desktop_dir() {
        unsafe {
            std::env::set_var(
                "AGENT_DESKTOP_CURSOR_STOP_FILE",
                root.join(format!("mcp-stop-{}", std::process::id())),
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
