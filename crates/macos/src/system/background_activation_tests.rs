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

fn busy() -> Result<bool, AdapterError> {
    Err(AdapterError::timeout("no answer yet"))
}

#[test]
fn a_busy_app_is_waited_out_until_it_reports_itself_active() {
    let started = Instant::now();
    let mut answered_active = 0;
    let active = settle(deadline(60_000), || {
        if started.elapsed() < ACTIVATION_LIMIT * 2 {
            return busy();
        }
        answered_active += 1;
        Ok(true)
    });
    assert!(active.unwrap());
    assert_eq!(answered_active, 1);
    assert!(started.elapsed() >= ACTIVATION_LIMIT * 2);
    assert!(started.elapsed() < BUSY_LIMIT);
}

#[test]
fn an_active_answer_ends_the_wait_at_once() {
    let mut reads = 0;
    let active = settle(deadline(60_000), || {
        reads += 1;
        Ok(reads == 3)
    });
    assert!(active.unwrap());
    assert_eq!(reads, 3);
}

/// The short patience starts at the first answer, not at the activation, so an
/// app that was busy first still gets all of it.
#[test]
fn an_app_that_answers_but_never_as_active_is_left_shortly_after_its_first_answer() {
    for busy_for in [Duration::ZERO, ACTIVATION_LIMIT * 2] {
        let started = Instant::now();
        let mut first_answer = None;
        settle(deadline(60_000), || {
            if started.elapsed() < busy_for {
                return busy();
            }
            first_answer.get_or_insert_with(Instant::now);
            Ok(false)
        })
        .unwrap();
        let patience = first_answer.unwrap().elapsed();
        assert!(patience >= ACTIVATION_LIMIT, "{patience:?}");
        assert!(patience < BUSY_LIMIT, "{patience:?}");
    }
}

#[test]
fn silence_after_an_answer_does_not_restart_the_short_patience() {
    let started = Instant::now();
    let mut reads = 0;
    settle(deadline(60_000), || {
        reads += 1;
        if reads % 2 == 0 { busy() } else { Ok(false) }
    })
    .unwrap();
    assert!(started.elapsed() >= ACTIVATION_LIMIT);
    assert!(started.elapsed() < BUSY_LIMIT);
}

#[test]
fn an_app_that_never_answers_is_given_up_after_the_busy_limit() {
    let started = Instant::now();
    let active = settle(deadline(60_000), busy);
    assert!(!active.unwrap());
    assert!(started.elapsed() >= BUSY_LIMIT);
    assert!(started.elapsed() < BUSY_LIMIT * 2);
}

#[test]
fn the_deadline_ends_the_wait_for_a_silent_app_before_the_busy_limit() {
    let deadline = deadline(300);
    let started = Instant::now();
    let outcome = settle(deadline, busy);
    assert!(started.elapsed() < Duration::from_millis(1_500));
    match outcome {
        Ok(active) => assert!(!active),
        Err(error) => assert_eq!(error.code, ErrorCode::Timeout),
    }
}

#[test]
fn an_error_other_than_silence_ends_both_waits_on_the_first_read() {
    for code in [
        ErrorCode::PermDenied,
        ErrorCode::AppUnresponsive,
        ErrorCode::ActionFailed,
    ] {
        let mut reads = 0;
        let mut fail = || {
            reads += 1;
            Err(AdapterError::new(code.clone(), "refused"))
        };
        assert_eq!(settle(deadline(60_000), &mut fail).unwrap_err().code, code);
        assert_eq!(
            menus_refreshed(deadline(60_000), &mut fail)
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(reads, 2, "{code:?}");
    }
}

#[test]
fn silence_counts_as_busy_only_while_the_command_has_time_left() {
    assert_eq!(unless_busy(busy(), deadline(60_000)).unwrap(), None);
    assert_eq!(
        unless_busy(busy(), expired()).unwrap_err().code,
        ErrorCode::Timeout
    );
    for value in [true, false] {
        assert_eq!(
            unless_busy(Ok(value), deadline(60_000)).unwrap(),
            Some(value)
        );
    }
}

#[test]
fn a_menu_that_is_busy_and_then_ready_is_pressed_after_the_wait() {
    let mut reads = 0;
    let ready = menus_refreshed(deadline(60_000), || {
        reads += 1;
        match reads {
            1 | 3 => busy(),
            2 => Ok(false),
            _ => Ok(true),
        }
    });
    assert!(ready.unwrap());
    assert_eq!(reads, 4);
}

#[test]
fn a_menu_that_stays_disabled_or_silent_is_never_reported_ready() {
    for silent in [false, true] {
        let started = Instant::now();
        let ready = menus_refreshed(deadline(60_000), || if silent { busy() } else { Ok(false) });
        assert!(!ready.unwrap());
        assert!(started.elapsed() >= REFRESH_LIMIT);
        assert!(started.elapsed() < REFRESH_LIMIT * 3);
    }
}

#[test]
fn a_command_nobody_stopped_may_press() {
    assert!(ensure_not_interrupted().is_ok());
}

const HELPER_ENV: &str = "AD_ACTIVATION_TEST_HELPER";
const STOPPED: i32 = 7;

/// Ends the child with a code that says whether the wait was refused as an
/// interrupted command that pressed nothing.
fn exit_with(outcome: Result<bool, AdapterError>) -> ! {
    let stopped = outcome.is_err_and(|error| {
        error.code == ErrorCode::ActionFailed
            && error.disposition == DeliverySemantics::not_delivered()
    });
    std::process::exit(if stopped { STOPPED } else { 4 })
}

#[test]
#[ignore = "re-executed as a child by the stop signal tests"]
fn helper_waits_while_a_signal_arrives() {
    let Ok(moment) = std::env::var(HELPER_ENV) else {
        return;
    };
    crate::system::process::interrupt::forward_to_active_group();
    let _hold = SignalHold::begin();
    let stop = || unsafe { libc::raise(libc::SIGTERM) };
    let answer_during_stop = |answer: Result<bool, AdapterError>| {
        stop();
        answer
    };
    let time = deadline(60_000);
    exit_with(match moment.as_str() {
        "before" => {
            stop();
            poll_until(time, Duration::from_secs(30), PAUSE, || {
                std::process::exit(3)
            })
        }
        "active" => settle(time, || answer_during_stop(Ok(true))),
        "busy" => settle(time, || answer_during_stop(busy())),
        "ready" => menus_refreshed(time, || answer_during_stop(Ok(true))),
        "after" => settle(time, || Ok(true)).and_then(|active| {
            stop();
            ensure_not_interrupted().map(|()| active)
        }),
        _ => std::process::exit(5),
    })
}

fn stopped_when_the_signal_arrives(moment: &str) {
    let module = module_path!();
    let local = module.split_once("::").map_or(module, |(_, rest)| rest);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact"])
        .arg(format!("{local}::helper_waits_while_a_signal_arrives"))
        .env(HELPER_ENV, moment)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(STOPPED), "{moment}: {status}");
}

#[test]
fn a_waiting_signal_stops_the_wait_before_anything_is_read() {
    stopped_when_the_signal_arrives("before");
}

/// The read that says "go on" can be the one the signal arrived in.
#[test]
fn a_signal_during_the_last_read_still_stops_the_command() {
    for moment in ["active", "busy", "ready"] {
        stopped_when_the_signal_arrives(moment);
    }
}

#[test]
fn a_signal_after_the_wait_is_seen_by_the_check_before_the_press() {
    stopped_when_the_signal_arrives("after");
}
