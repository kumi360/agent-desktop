//! What still reaches an app once a signal asked the command to stop. The signal cases run in a child process,
//! because a signal that is held back stays on record until its process ends.

use crate::input::keyboard::{synthesize_key, synthesize_text};
use crate::system::process::interrupt::{SignalHold, forward_to_active_group};
use crate::tree::properties::ax_ipc;
use crate::tree::simulated_tree::Node;
use accessibility_sys::kAXErrorSuccess;
use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode, KeyCombo};
use core_foundation::{base::TCFType, boolean::CFBoolean, string::CFString};
use std::process::Command;
use std::time::Duration;

const CASE_ENV: &str = "AD_STOP_SIGNAL_TEST_CASE";
const PAIR: [&str; 2] = ["key down", "key up"];

fn deadline() -> Deadline {
    Deadline::after(20_000).unwrap()
}

fn press(node: Node) -> Result<i32, AdapterError> {
    let action = CFString::new("AXPress");
    ax_ipc::perform_action(&node.element(), action.as_concrete_TypeRef(), deadline())
}

fn write(node: Node) -> Result<i32, AdapterError> {
    let attribute = CFString::new("AXFocused");
    ax_ipc::set_attribute_value(
        &node.element(),
        attribute.as_concrete_TypeRef(),
        CFBoolean::true_value().as_CFTypeRef(),
        deadline(),
    )
}

fn key(node: Node, deadline: Deadline) -> Result<(), AdapterError> {
    let combo = KeyCombo {
        key: "a".into(),
        modifiers: Vec::new(),
    };
    synthesize_key(&combo, Some(node.pid()), deadline)
}

fn text(node: Node) -> Result<(), AdapterError> {
    synthesize_text(&"a".repeat(40), node.pid(), deadline(), |_| Ok(()))
}

fn button() -> Node {
    Node::new("AXButton").offering("AXPress", kAXErrorSuccess)
}

fn stop() {
    assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
}

fn assert_refused<T: std::fmt::Debug>(result: Result<T, AdapterError>) {
    let error = result.unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
}

fn run_child(case: &str) -> std::process::Output {
    let module = module_path!();
    let local = module.split_once("::").map_or(module, |(_, rest)| rest);
    Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact"])
        .arg(format!("{local}::helper_stops_itself"))
        .env(CASE_ENV, case)
        .output()
        .unwrap()
}

#[test]
#[ignore = "re-executed as a child by the tests in this file"]
fn helper_stops_itself() {
    let Ok(case) = std::env::var(CASE_ENV) else {
        return;
    };
    forward_to_active_group();
    std::mem::forget(SignalHold::begin());
    let node = button();
    match case.as_str() {
        "before" => {
            stop();
            assert_refused(press(node));
            assert_refused(write(node));
            assert_refused(key(node, deadline()));
            assert_refused(text(node));
            assert!(node.log().is_empty(), "{:?}", node.log());
        }
        "key" => {
            let _ = node.reacting(stop_on_key_down);
            key(node, deadline()).unwrap();
            assert_eq!(node.log(), PAIR);
            assert_refused(key(node, deadline()));
            assert_eq!(node.log(), PAIR);
        }
        "text" => {
            let _ = node.reacting(stop_on_key_down);
            let error = text(node).unwrap_err();
            assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
            assert_eq!(node.log(), PAIR);
        }
        other => panic!("unknown case {other}"),
    }
}

fn stop_on_key_down(line: &str) {
    if line == "key down" {
        stop();
    }
}

#[test]
fn nothing_is_sent_after_a_stop_signal_and_no_key_stays_down() {
    for case in ["before", "key", "text"] {
        let output = run_child(case);
        let report = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{case}: {report}");
        assert!(report.contains("1 passed"), "{case}: {report}");
    }
}

#[test]
fn a_hold_without_a_signal_changes_nothing() {
    for held in [false, true] {
        let _hold = held.then(SignalHold::begin);
        let node = button();
        assert_eq!(press(node).unwrap(), kAXErrorSuccess);
        assert_eq!(write(node).unwrap(), kAXErrorSuccess);
        key(node, deadline()).unwrap();
        text(node).unwrap();
        let sent = ["AXPress", "set AXFocused"].into_iter();
        let expected: Vec<&str> = sent.chain(PAIR).chain(PAIR).chain(PAIR).collect();
        assert_eq!(node.log(), expected);
    }
}

#[test]
fn a_key_is_released_when_time_runs_out_while_it_is_down() {
    let node = button().reacting(|line| {
        if line == "key down" {
            std::thread::sleep(Duration::from_millis(600));
        }
    });
    let error = key(node, Deadline::after(500).unwrap()).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    assert_eq!(node.log(), PAIR);
}
