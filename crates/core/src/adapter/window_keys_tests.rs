use crate::actions::action_result::ActionResult;
use crate::adapter::SystemOps;
use crate::{
    AdapterError, Deadline, DeliverySemantics, ErrorCode, InteractionLease, InteractionPolicy,
    KeyCombo, ProcessId, ProcessIdentity, WindowInfo, WindowState,
};
use std::sync::Mutex;

type Answer = fn(&WindowInfo) -> Result<bool, AdapterError>;

/// An adapter whose apps keep a focused window of their own while the desktop
/// has none, as a background app does.
struct BackgroundApp {
    receives: Answer,
    pressed: Mutex<Vec<ProcessIdentity>>,
}

impl SystemOps for BackgroundApp {
    crate::adapter::guarded_interaction_lease!();

    fn focused_window(&self, _deadline: Deadline) -> Result<Option<WindowInfo>, AdapterError> {
        panic!("the app's own answer replaces the desktop focus")
    }

    fn window_receives_app_keys(
        &self,
        window: &WindowInfo,
        _deadline: Deadline,
    ) -> Result<bool, AdapterError> {
        (self.receives)(window)
    }

    fn press_key_for_app(
        &self,
        process: ProcessIdentity,
        _combo: &KeyCombo,
        _policy: InteractionPolicy,
        _lease: &InteractionLease,
    ) -> Result<ActionResult, AdapterError> {
        self.pressed.lock().unwrap().push(process);
        Ok(ActionResult::delivered_unverified("press_key"))
    }
}

struct DesktopFocus(Option<WindowInfo>);

impl SystemOps for DesktopFocus {
    fn focused_window(&self, _deadline: Deadline) -> Result<Option<WindowInfo>, AdapterError> {
        Ok(self.0.clone())
    }
}

fn window(id: &str, pid: u32, instance: &str) -> WindowInfo {
    WindowInfo {
        id: id.into(),
        title: "Document".into(),
        app: "Fixture".into(),
        pid: ProcessId::new(pid),
        process_instance: Some(instance.into()),
        bounds: None,
        state: WindowState::default(),
    }
}

fn press(
    receives: Answer,
    window: &WindowInfo,
) -> (Result<ActionResult, AdapterError>, Vec<ProcessIdentity>) {
    let adapter = BackgroundApp {
        receives,
        pressed: Mutex::default(),
    };
    let deadline = Deadline::standard().unwrap();
    let lease = InteractionLease::guarded(deadline, ()).unwrap();
    let combo = KeyCombo {
        key: "k".into(),
        modifiers: Vec::new(),
    };
    let result =
        adapter.press_key_for_window(window, &combo, InteractionPolicy::headless(), &lease);
    (result, adapter.pressed.into_inner().unwrap())
}

#[test]
fn the_window_its_own_app_gives_keys_to_is_pressed_while_another_app_is_in_front() {
    let (result, pressed) = press(|_| Ok(true), &window("w-1", 41, "first"));
    result.unwrap();
    assert_eq!(pressed, [ProcessIdentity::new(ProcessId::new(41), "first")]);
}

#[test]
fn a_window_its_app_would_not_give_keys_to_is_refused_unsent() {
    let (result, pressed) = press(|window| Ok(window.id == "w-1"), &window("w-2", 41, "first"));
    let error = result.unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleRef);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let details = error.details.unwrap();
    assert_eq!(details["check"], "window_active");
    assert_eq!(details["window_id"], "w-2");
    assert!(pressed.is_empty());
}

#[test]
fn an_app_that_cannot_say_where_its_keys_go_gets_none() {
    let (result, pressed) = press(
        |_| Err(AdapterError::timeout("no answer")),
        &window("w-1", 41, "first"),
    );
    let error = result.unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert!(pressed.is_empty());
}

#[test]
fn a_window_without_a_process_instance_is_refused_even_when_the_app_agrees() {
    for instance in [None, Some(String::new())] {
        let mut window = window("w-1", 41, "first");
        window.process_instance = instance;
        let (result, pressed) = press(|_| Ok(true), &window);
        assert_eq!(result.unwrap_err().code, ErrorCode::StaleRef);
        assert!(pressed.is_empty());
    }
}

#[test]
fn other_platforms_still_need_exactly_the_window_the_desktop_has_focused() {
    let named = window("w-1", 41, "first");
    let deadline = Deadline::standard().unwrap();
    let receives = |focused| {
        DesktopFocus(focused)
            .window_receives_app_keys(&named, deadline)
            .unwrap()
    };
    assert!(receives(Some(named.clone())));
    assert!(!receives(None));
    assert!(!receives(Some(window("w-2", 41, "first"))));
    assert!(!receives(Some(window("w-1", 42, "first"))));
    assert!(!receives(Some(window("w-1", 41, "restarted"))));
}
