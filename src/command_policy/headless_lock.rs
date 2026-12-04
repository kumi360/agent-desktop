use agent_desktop_core::{AdapterError, AppError, ErrorCode, InteractionPolicy};

pub(crate) fn denied_name(name: &str) -> bool {
    matches!(
        name,
        "press"
            | "focus"
            | "focus-window"
            | "double-click"
            | "triple-click"
            | "hover"
            | "drag"
            | "mouse-move"
            | "mouse-click"
            | "mouse-down"
            | "mouse-up"
            | "mouse-wheel"
            | "key-down"
            | "key-up"
    )
}

pub(crate) fn check(name: &str, headed: bool) -> Result<(), AppError> {
    if std::env::var_os("AGENT_DESKTOP_STOP_SIGNAL_FILE")
        .is_some_and(|p| std::path::Path::new(&p).exists())
    {
        return Err(AdapterError::new(ErrorCode::PolicyDenied, "Stopped by you").into());
    }
    if InteractionPolicy::headless_locked() && (headed || denied_name(name)) {
        return Err(AdapterError::new(ErrorCode::PolicyDenied, "Headless policy lock refuses physical input and focus changes")
            .with_suggestion("Use a menu or button AXPress through click, or an Accessibility value through set-value.").into());
    }
    Ok(())
}
