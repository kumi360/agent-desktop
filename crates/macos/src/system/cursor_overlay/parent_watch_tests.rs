use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

#[test]
fn parent_pipe_eof_is_detected_without_gui() {
    let (parent, child) = UnixStream::pair().unwrap();
    assert!(!super::parent_disconnected(child.as_raw_fd(), unsafe {
        libc::getppid()
    }));
    drop(parent);
    let start = std::time::Instant::now();
    let deadline = start + std::time::Duration::from_millis(500);
    while !super::parent_disconnected(child.as_raw_fd(), unsafe { libc::getppid() })
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(super::parent_disconnected(child.as_raw_fd(), unsafe {
        libc::getppid()
    }));
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    assert!(super::parent_disconnected(child.as_raw_fd(), 1));
}

#[test]
fn overlay_worker_exits_after_parent_pipe_closes() {
    let (parent, child) = UnixStream::pair().unwrap();
    let fd = child.as_raw_fd();
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, 0);
    }
    let mut worker = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "system::cursor_overlay::lifecycle::parent_watch_tests::overlay_lifetime_worker",
        ])
        .env("BRASS_TEST_OWNER_FD", fd.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    drop(child);
    drop(parent);
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = worker.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(2) {
            let _ = worker.kill();
            panic!("orphan worker survived EOF");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn overlay_lifetime_worker() {
    let Ok(fd) = std::env::var("BRASS_TEST_OWNER_FD") else {
        return;
    };
    let fd = fd.parse::<i32>().unwrap();
    while !super::parent_disconnected(fd, unsafe { libc::getppid() }) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn overlay_worker_exits_within_two_seconds_after_parent_sigkill() {
    let path = std::env::temp_dir().join(format!("brass-owner-{}.pid", std::process::id()));
    let mut owner = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "system::cursor_overlay::lifecycle::parent_watch_tests::overlay_owner_worker",
        ])
        .env("BRASS_TEST_OWNER_PATH", &path)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let pid: i32 = loop {
        if let Ok(contents) = std::fs::read_to_string(&path) {
            if let Ok(pid) = contents.parse() {
                break pid;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "owner did not spawn worker"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    owner.kill().unwrap();
    owner.wait().unwrap();
    let start = std::time::Instant::now();
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "orphan survived SIGKILL"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn overlay_owner_worker() {
    let Ok(path) = std::env::var("BRASS_TEST_OWNER_PATH") else {
        return;
    };
    let (_parent, child) = UnixStream::pair().unwrap();
    let fd = child.as_raw_fd();
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, 0);
    }
    let mut worker = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "system::cursor_overlay::lifecycle::parent_watch_tests::overlay_lifetime_worker",
        ])
        .env("BRASS_TEST_OWNER_FD", fd.to_string())
        .env_remove("BRASS_TEST_OWNER_PATH")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::fs::write(path, worker.id().to_string()).unwrap();
    worker.wait().unwrap();
}
