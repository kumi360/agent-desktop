use super::*;
use crate::tree::simulated_tree::{Node, Value};
use agent_desktop_core::ErrorCode;

#[test]
fn headed_requirements_share_provenance_and_preserve_pointer_checks_for_gestures() {
    use agent_desktop_core::{Action, ActionRequest, HeadedRequirement};
    for action in [
        Action::Click,
        Action::RightClick,
        Action::DoubleClick,
        Action::TripleClick,
    ] {
        let request = ActionRequest::headed(action.clone());
        let native = headed_requirement(&request, || Ok(true)).unwrap();
        assert_eq!(
            native,
            if matches!(action, Action::Click) {
                HeadedRequirement::FocusedApplication
            } else {
                HeadedRequirement::FocusedApplicationAndCursor
            }
        );
        assert_eq!(native.requires_cursor(), !matches!(action, Action::Click));
        assert_eq!(
            headed_requirement(&request, || Ok(false)).unwrap(),
            HeadedRequirement::FocusedWindowAndCursor
        );
        let error = headed_requirement(&request, || {
            Err(AdapterError::stale_ref_because("identity changed"))
        })
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::StaleRef);
        let headless = ActionRequest::headless(action);
        assert_eq!(
            headed_requirement(&headless, || panic!(
                "headless requirement must not resolve"
            ))
            .unwrap(),
            HeadedRequirement::None
        );
    }
}

#[test]
fn non_pointer_headed_actions_do_not_probe_menu_ancestry() {
    let request = agent_desktop_core::ActionRequest::headed(agent_desktop_core::Action::SetFocus);
    assert_eq!(
        headed_requirement(&request, || panic!("not a menu gesture")).unwrap(),
        agent_desktop_core::HeadedRequirement::FocusedWindow
    );
}

#[test]
fn an_unavailable_menu_item_is_refused_as_not_delivered_and_safe_to_retry() {
    let error = stayed_disabled();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.details.unwrap()["kind"], "menu_item_disabled");
    assert_eq!(
        error.disposition,
        agent_desktop_core::DeliverySemantics::not_delivered()
    );
    assert_eq!(
        error.disposition.retry(),
        agent_desktop_core::RetryDisposition::Safe
    );
    assert!(error.suggestion.is_some());
}

#[test]
fn running_out_of_time_before_the_press_is_safe_to_retry() {
    let deadline = agent_desktop_core::Deadline::after(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    let element = crate::tree::element_for_pid(i32::try_from(std::process::id()).unwrap());
    let error = ready_menu_item(&element, deadline)
        .err()
        .expect("an expired deadline is an error");
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(
        error.disposition,
        agent_desktop_core::DeliverySemantics::not_delivered()
    );
}

/// A menu item owned by a windowless process of this test, with `enabled` as its answers.
struct MenuItem {
    node: Node,
    owner: std::process::Child,
}

impl MenuItem {
    fn answering(enabled: Value) -> Self {
        let app = Node::new("AXApplication");
        let bar = Node::new("AXMenuBar").inside(app);
        let _ = app.with("AXMenuBar", Value::One(bar));
        let owner = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let node = Node::new("AXMenuItem")
            .inside(Node::new("AXMenu").inside(bar))
            .owned_by(i32::try_from(owner.id()).unwrap())
            .offering("AXPress", accessibility_sys::kAXErrorSuccess)
            .with("AXEnabled", enabled);
        Self { node, owner }
    }

    fn click(&self) -> Result<agent_desktop_core::ActionResult, AdapterError> {
        crate::actions::dispatch::perform_action(
            &self.node.element(),
            &agent_desktop_core::ActionRequest::headless(agent_desktop_core::Action::Click),
            agent_desktop_core::Deadline::after(20_000).unwrap(),
        )
    }

    fn refusal(&self) -> String {
        let error = self.click().unwrap_err();
        assert!(self.node.log().is_empty(), "{:?}", self.node.log());
        assert_eq!(
            error.disposition,
            agent_desktop_core::DeliverySemantics::not_delivered()
        );
        assert!(!error.is_explicitly_retryable());
        let kind = error.details.unwrap()["kind"].as_str().unwrap().to_owned();
        assert_eq!(
            error.code == ErrorCode::Timeout,
            kind == "menu_item_unanswered"
        );
        kind
    }
}

impl Drop for MenuItem {
    fn drop(&mut self) {
        let _ = self.owner.kill();
        let _ = self.owner.wait();
    }
}

const SILENT: Value = Value::Fails(accessibility_sys::kAXErrorCannotComplete);

#[test]
fn a_menu_item_that_never_answers_is_not_called_disabled() {
    assert_eq!(
        MenuItem::answering(SILENT).refusal(),
        "menu_item_unanswered"
    );
}

#[test]
fn a_menu_item_that_answers_no_is_disabled() {
    let item = MenuItem::answering(Value::Flag(false));
    assert_eq!(item.refusal(), "menu_item_disabled");
}

#[test]
fn a_menu_item_that_answers_no_late_is_disabled() {
    let late = MenuItem::answering(Value::InTurn(vec![SILENT, SILENT, Value::Flag(false)]));
    assert_eq!(late.refusal(), "menu_item_disabled");
}

#[test]
fn a_menu_item_that_stops_answering_is_not_called_disabled() {
    let lost = MenuItem::answering(Value::InTurn(vec![Value::Flag(false), SILENT]));
    assert_eq!(lost.refusal(), "menu_item_unanswered");
}

#[test]
fn a_menu_item_that_becomes_available_is_pressed_once() {
    let item = MenuItem::answering(Value::InTurn(vec![
        Value::Flag(false),
        SILENT,
        Value::Flag(true),
    ]));
    item.click().unwrap();
    assert_eq!(item.node.log(), ["AXPress"]);
}
