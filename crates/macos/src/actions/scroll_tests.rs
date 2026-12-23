use std::cell::Cell;

use agent_desktop_core::{AdapterError, Direction, ErrorCode};

use super::{offer_headed, repeat_action};

#[test]
fn horizontal_wheel_delta_matches_direction() {
    assert_eq!(super::scroll_wheel_delta(&Direction::Right, 2), (0, 2));
    assert_eq!(super::scroll_wheel_delta(&Direction::Left, 2), (0, -2));
}

#[test]
fn wheel_delta_saturates_without_integer_wraparound() {
    assert_eq!(
        super::scroll_wheel_delta(&Direction::Down, u32::MAX),
        (-i32::MAX, 0)
    );
}

#[test]
fn semantic_scroll_actions_and_value_fallback_preserve_direction() {
    assert_eq!(
        super::scroll_bar_action(&Direction::Down),
        ("AXVerticalScrollBar", "AXIncrement")
    );
    assert_eq!(
        super::scroll_bar_action(&Direction::Up),
        ("AXVerticalScrollBar", "AXDecrement")
    );
    assert_eq!(super::page_action(&Direction::Down), "AXScrollDownByPage");
    assert_eq!(super::page_action(&Direction::Up), "AXScrollUpByPage");
    assert!((super::shifted_value(0.0, &Direction::Down, 1) - 0.1).abs() < f64::EPSILON);
    assert!(super::shifted_value(0.1, &Direction::Up, 1).abs() < f64::EPSILON);
    assert!(super::value_shift_verified(0.2, 0.3, &Direction::Down));
    assert!(super::value_shift_verified(0.3, 0.2, &Direction::Up));
    assert!(super::value_shift_verified(0.2, 0.3, &Direction::Right));
    assert!(super::value_shift_verified(0.3, 0.2, &Direction::Left));
    assert!(!super::value_shift_verified(0.2, 0.2, &Direction::Down));
    assert!(!super::value_shift_verified(0.2, 0.1, &Direction::Down));
}

#[test]
fn repeated_scroll_stops_after_partial_definite_failure() {
    let calls = Cell::new(0);
    let error = repeat_action("AXIncrement", 3, || {
        calls.set(calls.get() + 1);
        Ok(calls.get() == 1)
    })
    .unwrap_err();

    assert_eq!(calls.get(), 2);
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(
        error.details.as_ref().unwrap()["action_may_have_completed"],
        true
    );
    assert_eq!(error.details.as_ref().unwrap()["completed_steps"], 1);
    assert_eq!(error.details.as_ref().unwrap()["requested_steps"], 3);
}

#[test]
fn repeated_scroll_allows_fallback_only_before_any_delivery() {
    let calls = Cell::new(0);
    let delivered = repeat_action("AXIncrement", 3, || {
        calls.set(calls.get() + 1);
        Ok(false)
    })
    .unwrap();

    assert!(!delivered);
    assert_eq!(calls.get(), 1);
}

#[test]
fn repeated_scroll_propagates_uncertain_mutation_without_another_attempt() {
    let calls = Cell::new(0);
    let error = repeat_action("AXIncrement", 3, || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            return Err(AdapterError::new(ErrorCode::AppUnresponsive, "uncertain")
                .with_details(serde_json::json!({ "action_may_have_completed": true })));
        }
        Ok(true)
    })
    .unwrap_err();

    assert_eq!(calls.get(), 2);
    assert_eq!(error.code, ErrorCode::AppUnresponsive);
    assert_eq!(
        error.details.as_ref().unwrap()["action_may_have_completed"],
        true
    );
}

#[test]
fn an_inert_page_scroll_names_the_headed_wheel_and_keeps_its_uncertain_outcome() {
    let inert = crate::actions::ax_mutation::settle_uninformative_perform(
        "AXScrollDownByPage",
        accessibility_sys::kAXErrorCannotComplete,
        false,
    )
    .unwrap_err();
    let disposition = inert.disposition;
    let offered = offer_headed(inert);
    assert!(offered.suggestion.unwrap().contains("--headed"));
    assert_eq!(offered.disposition, disposition);
    let other = offer_headed(AdapterError::timeout("slow"));
    assert!(
        other
            .suggestion
            .is_none_or(|text| !text.contains("--headed"))
    );
}

/// A process that is gone answers nothing. That must surface as an error, never
/// as an empty list or as "nothing to scroll". Pids above 99998 do not exist.
#[test]
fn an_unreachable_app_is_an_error_not_an_empty_answer() {
    let gone = crate::tree::element_for_pid(999_983);
    let deadline = agent_desktop_core::Deadline::after(1_000).unwrap();

    assert!(crate::actions::scroll_read::boolean(&gone, "AXEnabled", deadline).is_err());
    let scrolled = super::ax_scroll(
        &gone,
        &Direction::Down,
        1,
        agent_desktop_core::InteractionPolicy::headless(),
        deadline,
    );
    assert!(scrolled.is_err());
    let children = crate::tree::properties::attributes::copy_ax_array_prefix_result(
        &gone,
        "AXChildren",
        8,
        crate::tree::locator_deadline::from_operation(deadline).unwrap(),
    );
    assert!(children.is_err());
}
