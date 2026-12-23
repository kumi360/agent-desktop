use crate::system::process::run_with_timeout;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PID_FILE_ENV: &str = "AD_INTERRUPT_TEST_PID_FILE";
const SCRIPT_ENV: &str = "AD_INTERRUPT_TEST_SCRIPT";
const OBEYS_TERM: &str = "echo $$ > \"$0\"; sleep 30; :";
const IGNORES_TERM: &str = "trap '' TERM; echo $$ > \"$0\"; sleep 30; :";

fn helper_name() -> String {
    let module = module_path!();
    let local = module.split_once("::").map_or(module, |(_, rest)| rest);
    format!("{local}::helper_runs_a_slow_subprocess")
}

fn group_is_alive(process_group: i32) -> bool {
    unsafe { libc::kill(-process_group, 0) == 0 }
}

#[test]
#[ignore = "re-executed as a child by a_terminated_host_takes_its_subprocess_group_with_it"]
fn helper_runs_a_slow_subprocess() {
    let Some(pid_file) = std::env::var_os(PID_FILE_ENV) else {
        return;
    };
    let script = std::env::var(SCRIPT_ENV).unwrap_or_default();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &script]).arg(pid_file);
    super::forward_to_active_group();
    let _ = run_with_timeout(&mut command, "helper", Duration::from_secs(30));
}

#[test]
fn a_terminated_host_takes_its_subprocess_group_with_it() {
    assert_group_dies_with_host("obeys", OBEYS_TERM);
}

#[test]
fn a_terminated_host_kills_a_subprocess_group_that_ignores_sigterm() {
    assert_group_dies_with_host("ignores", IGNORES_TERM);
}

fn assert_group_dies_with_host(label: &str, script: &str) {
    let pid_file =
        std::env::temp_dir().join(format!("ad-interrupt-{label}-{}", std::process::id()));
    let _ = std::fs::remove_file(&pid_file);
    let mut host = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", &helper_name()])
        .env(PID_FILE_ENV, &pid_file)
        .env(SCRIPT_ENV, script)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let process_group = loop {
        let recorded = std::fs::read_to_string(&pid_file).unwrap_or_default();
        if let Ok(pid) = recorded.trim().parse::<i32>() {
            break pid;
        }
        assert!(Instant::now() < deadline, "the helper never started");
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = std::fs::remove_file(&pid_file);
    assert!(group_is_alive(process_group), "the subprocess is running");

    unsafe { libc::kill(host.id() as i32, libc::SIGTERM) };
    host.wait().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while group_is_alive(process_group) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let survived = group_is_alive(process_group);
    if survived {
        unsafe { libc::kill(-process_group, libc::SIGKILL) };
    }
    assert!(
        !survived,
        "the subprocess group outlived its terminated host"
    );
}

const MODE_ENV: &str = "AD_INTERRUPT_TEST_MODE";
const DIRECTORY_ENV: &str = "AD_INTERRUPT_TEST_DIRECTORY";
const SIGNALS: [i32; 3] = [libc::SIGHUP, libc::SIGINT, libc::SIGTERM];
const HELPER_LIMIT: Duration = Duration::from_secs(20);

fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + HELPER_LIMIT;
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

#[test]
#[ignore = "re-executed as a child by the signal tests of this module"]
fn helper_behaves_as_told() {
    let Some(directory) = std::env::var_os(DIRECTORY_ENV).map(std::path::PathBuf::from) else {
        return;
    };
    let mode = std::env::var(MODE_ENV).unwrap_or_default();
    let mark = |name: &str| std::fs::write(directory.join(name), "1").unwrap();
    if mode != "library" {
        super::forward_to_active_group();
    }
    match mode.as_str() {
        "hold" => {
            let hold = super::SignalHold::begin();
            mark("ready");
            wait_until(super::SignalHold::interrupted);
            std::thread::sleep(Duration::from_millis(100));
            mark("undone");
            drop(hold);
        }
        "nested" => {
            let outer = super::SignalHold::begin();
            let inner = super::SignalHold::begin();
            mark("ready");
            wait_until(super::SignalHold::interrupted);
            drop(inner);
            mark("undone");
            drop(outer);
        }
        "group" => {
            let hold = super::SignalHold::begin();
            let mut command = Command::new("/bin/sh");
            command
                .args(["-c", OBEYS_TERM])
                .arg(directory.join("ready"));
            let _ = run_with_timeout(&mut command, "helper", Duration::from_secs(30));
            mark("undone");
            drop(hold);
        }
        "ignored" => {
            let hold = super::SignalHold::begin();
            mark("ready");
            wait_until(|| directory.join("sent").exists());
            std::thread::sleep(Duration::from_millis(50));
            if !super::SignalHold::interrupted() {
                mark("undone");
            }
            drop(hold);
        }
        "released" => {
            drop(super::SignalHold::begin());
            mark("ready");
            std::thread::sleep(HELPER_LIMIT);
        }
        "churn" => {
            mark("ready");
            let end = Instant::now() + HELPER_LIMIT;
            while Instant::now() < end {
                drop(super::SignalHold::begin());
            }
        }
        "idle" => {
            mark("ready");
            std::thread::sleep(HELPER_LIMIT);
        }
        _ => {
            let _hold = super::SignalHold::begin();
            mark("ready");
            std::thread::sleep(HELPER_LIMIT);
        }
    }
    mark("survived");
}

struct Helper {
    process: std::process::Child,
    directory: std::path::PathBuf,
}

impl Helper {
    /// Signals the test run itself was started with as ignored, as a shell's
    /// background job is, go back to their default first.
    fn start(mode: &str, prelude: &str) -> Self {
        use std::os::unix::process::CommandExt;
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let directory =
            std::env::temp_dir().join(format!("ad-hold-{}-{number}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let name = helper_name().replace("helper_runs_a_slow_subprocess", "helper_behaves_as_told");
        let mut command = Command::new("/bin/sh");
        unsafe {
            command.pre_exec(|| {
                for signal in SIGNALS {
                    libc::signal(signal, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        let process = command
            .args(["-c", &format!("{prelude} exec \"$0\" \"$@\"")])
            .arg(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", &name])
            .env(MODE_ENV, mode)
            .env(DIRECTORY_ENV, &directory)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let helper = Self { process, directory };
        assert!(
            wait_until(|| helper.marked("ready")),
            "{mode} never started"
        );
        helper
    }

    fn marked(&self, name: &str) -> bool {
        std::fs::read(self.directory.join(name)).is_ok_and(|content| !content.is_empty())
    }

    fn send(&self, signal: i32) {
        assert_eq!(unsafe { libc::kill(self.process.id() as i32, signal) }, 0);
    }

    /// The signal that ended the helper, or `None` when it exited on its own
    /// or had to be stopped.
    fn ended_by(&mut self) -> Option<i32> {
        use std::os::unix::process::ExitStatusExt;
        let mut status = None;
        wait_until(|| {
            status = self.process.try_wait().unwrap();
            status.is_some()
        });
        status.and_then(|status| status.signal())
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn a_signal_waits_for_the_undo_and_then_ends_the_process_as_that_signal() {
    for mode in ["hold", "nested"] {
        for signal in SIGNALS {
            let mut helper = Helper::start(mode, "");
            helper.send(signal);
            assert_eq!(helper.ended_by(), Some(signal), "{mode}");
            assert!(helper.marked("undone"), "{mode}: ended before the undo");
            assert!(!helper.marked("survived"), "{mode}: the signal was lost");
        }
    }
}

#[test]
fn a_second_signal_ends_a_holder_that_never_lets_go() {
    for (first, second) in [
        (libc::SIGTERM, libc::SIGTERM),
        (libc::SIGINT, libc::SIGTERM),
    ] {
        let mut helper = Helper::start("stuck", "");
        helper.send(first);
        std::thread::sleep(Duration::from_millis(150));
        assert!(
            helper.process.try_wait().unwrap().is_none(),
            "the first signal is held"
        );
        let sent = Instant::now();
        helper.send(second);
        assert_eq!(helper.ended_by(), Some(second));
        assert!(
            sent.elapsed() < HELPER_LIMIT / 2,
            "the second signal was held"
        );
    }
}

#[test]
fn a_process_that_holds_nothing_ends_at_once() {
    for mode in ["idle", "released"] {
        for signal in SIGNALS {
            let mut helper = Helper::start(mode, "");
            let sent = Instant::now();
            helper.send(signal);
            assert_eq!(helper.ended_by(), Some(signal), "{mode}");
            assert!(sent.elapsed() < Duration::from_secs(5), "{mode}");
        }
    }
}

#[test]
fn a_library_host_gets_no_handler_so_nothing_is_held() {
    let mut helper = Helper::start("library", "");
    let sent = Instant::now();
    helper.send(libc::SIGTERM);
    assert_eq!(helper.ended_by(), Some(libc::SIGTERM));
    assert!(sent.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_signal_ignored_at_the_start_stays_ignored_and_the_others_still_work() {
    let mut helper = Helper::start("ignored", "trap '' HUP INT TERM;");
    for signal in SIGNALS {
        helper.send(signal);
    }
    std::fs::write(helper.directory.join("sent"), "1").unwrap();
    assert_eq!(helper.ended_by(), None);
    assert!(helper.marked("undone"), "an ignored signal was held");
    assert!(helper.marked("survived"));

    let mut helper = Helper::start("hold", "trap '' HUP;");
    helper.send(libc::SIGHUP);
    std::thread::sleep(Duration::from_millis(150));
    assert!(helper.process.try_wait().unwrap().is_none());
    helper.send(libc::SIGTERM);
    assert_eq!(helper.ended_by(), Some(libc::SIGTERM));
    assert!(helper.marked("undone"));
}

#[test]
fn a_held_signal_still_stops_the_subprocess_group() {
    let mut helper = Helper::start("group", "");
    let recorded = std::fs::read_to_string(helper.directory.join("ready")).unwrap();
    let process_group = recorded.trim().parse::<i32>().unwrap();
    helper.send(libc::SIGTERM);
    assert_eq!(helper.ended_by(), Some(libc::SIGTERM));
    let survived = group_is_alive(process_group);
    if survived {
        unsafe { libc::kill(-process_group, libc::SIGKILL) };
    }
    assert!(!survived, "the subprocess group outlived its host");
    assert!(helper.marked("undone"));
}

#[test]
fn a_signal_is_never_lost_while_holds_begin_and_end() {
    for round in 0..15 {
        let mut helper = Helper::start("churn", "");
        std::thread::sleep(Duration::from_micros(round * 137));
        helper.send(libc::SIGTERM);
        assert_eq!(helper.ended_by(), Some(libc::SIGTERM), "round {round}");
    }
}
