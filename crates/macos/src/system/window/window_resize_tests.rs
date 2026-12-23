//! Waiting for a simulated window to reach a size or place. One answer is used per read, and reads are at
//! least ten milliseconds apart.

use super::{bounds, wait_for_position, wait_for_size, wait_for_work_area};
use crate::tree::simulated_tree::{Node, Value};
use accessibility_sys::{kAXErrorAPIDisabled, kAXErrorInvalidUIElement};
use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode, Rect};
use std::time::{Duration, Instant};

const BEFORE: (f64, f64) = (800.0, 600.0);
const ASKED: (f64, f64) = (300.0, 200.0);

fn rect((x, y): (f64, f64), (width, height): (f64, f64)) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn size((width, height): (f64, f64)) -> Value {
    Value::Size(width, height)
}

/// Asks for 300 by 200 and gives the window these sizes, one per read.
fn resized(sizes: Vec<Value>, wait: u64) -> Result<(), AdapterError> {
    resized_from(Some(BEFORE), sizes, wait)
}

fn resized_from(
    before: Option<(f64, f64)>,
    sizes: Vec<Value>,
    wait: u64,
) -> Result<(), AdapterError> {
    let window = Node::new("AXWindow")
        .at(10.0, 40.0, 0.0, 0.0)
        .with("AXSize", Value::InTurn(sizes));
    wait_for_size(
        &window.element(),
        before.map(|before| rect((10.0, 40.0), before)),
        rect((0.0, 0.0), ASKED),
        Deadline::after(wait).unwrap(),
    )
}

fn assert_kept(error: &AdapterError, code: ErrorCode, (width, height): (f64, f64)) {
    assert_eq!(error.code, code);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    assert_eq!(
        error.details.as_ref().unwrap(),
        &serde_json::json!({
            "kind": "window_size_not_reached",
            "actual": { "width": width, "height": height },
            "requested": { "width": ASKED.0, "height": ASKED.1 },
        })
    );
}

#[test]
fn a_size_within_two_points_is_accepted() {
    for reached in [ASKED, (302.0, 198.0), (298.0, 202.0)] {
        assert!(
            resized(vec![size(reached)], 5_000).is_ok(),
            "{reached:?} was refused"
        );
    }
    for missed in [(302.5, 200.0), (300.0, 197.5)] {
        let error = resized(vec![size(missed)], 5_000).unwrap_err();
        assert_kept(&error, ErrorCode::ActionFailed, missed);
    }
}

#[test]
fn a_window_that_settles_at_another_size_has_refused_after_a_second() {
    let begun = Instant::now();
    let sizes = vec![size(BEFORE), size((600.0, 500.0)), size((480.0, 200.0))];
    let error = resized(sizes, 60_000).unwrap_err();
    assert_kept(&error, ErrorCode::ActionFailed, (480.0, 200.0));
    assert!(error.message.contains("480x200"), "{}", error.message);
    assert!(error.message.contains("300x200"), "{}", error.message);
    let waited = begun.elapsed();
    assert!(waited >= Duration::from_secs(1), "{waited:?}");
    assert!(waited < Duration::from_secs(30), "{waited:?}");
}

#[test]
fn a_window_that_keeps_changing_may_arrive_late() {
    let begun = Instant::now();
    let mut sizes: Vec<_> = (0..150)
        .map(|step| size((800.0 - 3.0 * f64::from(step), 600.0)))
        .collect();
    sizes.push(size(ASKED));
    let outcome = resized(sizes, 60_000);
    assert!(outcome.is_ok(), "{outcome:?}");
    assert!(begun.elapsed() > Duration::from_secs(1));
}

#[test]
fn a_window_that_changes_slowly_has_not_refused() {
    for step in [0.5, 1.0, 1.9] {
        let begun = Instant::now();
        let mut sizes: Vec<_> = (0..150)
            .map(|read| size((800.0 - step * f64::from(read), 600.0)))
            .collect();
        sizes.push(size(ASKED));
        let outcome = resized(sizes, 60_000);
        assert!(outcome.is_ok(), "{step} points per read: {outcome:?}");
        assert!(begun.elapsed() > Duration::from_secs(1));
    }
}

#[test]
fn a_window_that_changed_slowly_and_then_stopped_has_refused() {
    for step in [0.5, 1.0, 1.9] {
        let sizes: Vec<_> = (0..=150)
            .map(|read| size((800.0 - step * f64::from(read), 600.0)))
            .collect();
        let begun = Instant::now();
        let error = resized(sizes, 60_000).unwrap_err();
        let stopped = (800.0 - step * 150.0, 600.0);
        assert_kept(&error, ErrorCode::ActionFailed, stopped);
        assert!(begun.elapsed() < Duration::from_secs(30));
    }
}

#[test]
fn a_window_that_never_changes_is_waited_for_until_the_end() {
    let begun = Instant::now();
    let nudged = (801.0, 599.0);
    let error = resized(vec![size(BEFORE), size(nudged)], 1_600).unwrap_err();
    assert_kept(&error, ErrorCode::Timeout, nudged);
    assert!(begun.elapsed() >= Duration::from_millis(1_500));

    let unknown_before = resized_from(None, vec![size((480.0, 200.0))], 1_300).unwrap_err();
    assert_kept(&unknown_before, ErrorCode::Timeout, (480.0, 200.0));
}

#[test]
fn a_window_without_a_readable_size_keeps_the_plain_error() {
    let nothing = || Value::InTurn(vec![]);
    let error = resized(vec![nothing()], 100).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    let kind = error
        .details
        .and_then(|details| details.get("kind").cloned());
    assert_ne!(kind, Some("window_size_not_reached".into()));

    let gap = vec![size(BEFORE), nothing(), nothing(), size(ASKED)];
    assert!(resized(gap, 5_000).is_ok());

    let lost = vec![size((480.0, 200.0)), nothing()];
    let error = resized(lost, 200).unwrap_err();
    assert_kept(&error, ErrorCode::Timeout, (480.0, 200.0));
}

#[test]
fn a_failed_read_while_waiting_is_reported_as_itself() {
    for (failure, code) in [
        (kAXErrorInvalidUIElement, ErrorCode::AppUnresponsive),
        (kAXErrorAPIDisabled, ErrorCode::PermDenied),
    ] {
        let sizes = vec![size((480.0, 200.0)), Value::Fails(failure), size(ASKED)];
        let error = resized(sizes, 5_000).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
        assert_ne!(
            error.details.as_ref().unwrap()["kind"],
            "window_size_not_reached"
        );
    }
}

#[test]
fn a_moved_window_is_judged_by_its_place_alone() {
    let window = Node::new("AXWindow").at(51.0, 69.0, 1.0, 1.0);
    let place = |x, y, wait| {
        let deadline = Deadline::after(wait).unwrap();
        wait_for_position(&window.element(), rect((x, y), ASKED), deadline)
    };
    assert!(place(50.0, 70.0, 5_000).is_ok());
    for (x, y) in [(48.0, 70.0), (50.0, 72.0)] {
        let error = place(x, y, 60).unwrap_err();
        assert_eq!(error.code, ErrorCode::Timeout);
        assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    }
}

#[test]
fn a_maximized_window_must_hold_its_place_before_it_counts() {
    let area = rect((0.0, 25.0), (1_000.0, 900.0));
    let (there, away) = (Value::Point(0.0, 30.0), Value::Point(200.0, 200.0));
    let window = Node::new("AXWindow").at(0.0, 30.0, 1_000.0, 895.0);
    let wait = |filled, wait| {
        let deadline = Deadline::after(wait).unwrap();
        wait_for_work_area(&window.element(), area, filled, deadline)
    };
    for filled in [false, true] {
        let mut places = vec![there.clone(); 10];
        places.push(away.clone());
        places.push(there.clone());
        let _ = window.with("AXPosition", Value::InTurn(places));
        let begun = Instant::now();
        assert!(wait(filled, 10_000).is_ok());
        assert!(begun.elapsed() >= Duration::from_millis(350));
    }
    let _ = window.with("AXSize", Value::Size(500.0, 400.0));
    assert!(wait(false, 10_000).is_ok());
    assert_eq!(wait(true, 400).unwrap_err().code, ErrorCode::Timeout);
}

#[test]
fn the_size_before_a_resize_is_read_from_the_window() {
    let window = Node::new("AXWindow").at(10.0, 40.0, BEFORE.0, BEFORE.1);
    let read = || bounds(&window.element(), Deadline::after(1_000).unwrap());
    assert_eq!(read().unwrap(), Some(rect((10.0, 40.0), BEFORE)));
    let _ = window.without("AXSize");
    assert_eq!(read().unwrap(), None);
}
