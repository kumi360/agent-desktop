use super::*;
use agent_desktop_core::ErrorCode;

const PAUSE: Duration = Duration::from_millis(1);

fn deadline(milliseconds: u64) -> Deadline {
    Deadline::after(milliseconds).unwrap()
}

fn expired() -> Deadline {
    let deadline = deadline(1);
    std::thread::sleep(Duration::from_millis(3));
    deadline
}

fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap()
}

#[test]
fn a_state_that_already_holds_is_read_once_without_waiting() {
    let mut reads = 0;
    let started = Instant::now();
    let ready = poll_until(
        deadline(60_000),
        Duration::from_secs(30),
        Duration::from_secs(30),
        || {
            reads += 1;
            Ok(true)
        },
    );
    assert!(ready.unwrap());
    assert_eq!(reads, 1);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_state_that_arrives_late_is_picked_up() {
    let mut reads = 0;
    let ready = poll_until(deadline(60_000), Duration::from_secs(30), PAUSE, || {
        reads += 1;
        Ok(reads == 4)
    });
    assert!(ready.unwrap());
    assert_eq!(reads, 4);
}

#[test]
fn a_state_that_never_arrives_gives_up_at_the_limit_not_at_the_deadline() {
    let started = Instant::now();
    let ready = poll_until(deadline(60_000), Duration::from_millis(40), PAUSE, || {
        Ok(false)
    });
    assert!(!ready.unwrap());
    assert!(started.elapsed() >= Duration::from_millis(40));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_short_deadline_cuts_the_wait_below_the_limit() {
    let started = Instant::now();
    let ready = poll_until(deadline(40), Duration::from_secs(30), PAUSE, || Ok(false));
    assert!(!ready.unwrap());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn an_expired_deadline_fails_before_anything_is_read() {
    let error = poll_until(expired(), Duration::from_secs(30), PAUSE, || {
        panic!("nothing may be read after the deadline")
    })
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
}

#[test]
fn a_failed_read_ends_the_wait_with_its_own_error() {
    let mut reads = 0;
    let error = poll_until(deadline(60_000), Duration::from_secs(30), PAUSE, || {
        reads += 1;
        Err(AdapterError::app_unresponsive("no answer"))
    })
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::AppUnresponsive);
    assert_eq!(reads, 1);
}

#[test]
fn a_process_that_ended_is_never_told_it_changed_state() {
    let mut child = std::process::Command::new("/bin/sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let ended = ProcessIdentity::capture(i32::try_from(child.id()).unwrap()).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let ended = ended.unwrap();
    assert!(!post(ended, true));
    assert!(!post(ended, false));
}

#[test]
fn an_event_is_never_addressed_to_a_process_group_or_to_nobody() {
    for pid in [0, -1, i32::MIN] {
        assert!(!crate::system::appkit_bridge::post_activation_event(
            pid, true
        ));
        assert!(!crate::system::appkit_bridge::post_activation_event(
            pid, false
        ));
    }
}

#[test]
fn an_expired_deadline_never_starts_an_activation() {
    let current = ProcessIdentity::capture(own_pid()).unwrap().unwrap();
    let error = BackgroundActivation::begin(current, expired())
        .err()
        .expect("an expired deadline is an error");
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert_eq!(
        error.disposition.retry(),
        agent_desktop_core::RetryDisposition::Safe
    );
}

const HELPER_ENV: &str = "AD_ACTIVATION_TEST_HELPER";

#[test]
#[ignore = "re-executed as a child by a_waiting_signal_stops_the_wait_before_anything_is_read"]
fn helper_waits_with_a_signal_pending() {
    if std::env::var_os(HELPER_ENV).is_none() {
        return;
    }
    crate::system::process::interrupt::forward_to_active_group();
    let _hold = SignalHold::begin();
    unsafe { libc::raise(libc::SIGTERM) };
    let error = poll_until(deadline(60_000), Duration::from_secs(30), PAUSE, || {
        std::process::exit(3)
    })
    .err();
    let stopped = error.is_some_and(|error| error.code == ErrorCode::ActionFailed);
    std::process::exit(if stopped { 7 } else { 4 });
}

#[test]
fn a_waiting_signal_stops_the_wait_before_anything_is_read() {
    let module = module_path!();
    let local = module.split_once("::").map_or(module, |(_, rest)| rest);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact"])
        .arg(format!("{local}::helper_waits_with_a_signal_pending"))
        .env(HELPER_ENV, "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(7), "{status}");
}
