use agent_desktop_core::{AdapterError, AppError, CursorLook, ErrorCode, InteractionPolicy};

use crate::cli::Commands;
use crate::cli_args::{cursor_overlay_action::CursorOverlayAction, session::SessionAction};

pub(crate) fn denied_name(name: &str) -> bool {
    matches!(
        name,
        "focus"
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
            | "sandbox"
    )
}

/// Headless lock allows `press` only for Return or Shift-Return aimed at one
/// app or window. The early name check cannot see the combo, so `press` stays
/// out of [`denied_name`] and this function refuses everything else.
pub(crate) fn allows_locked_press(args: &crate::cli_args::actions::PressArgs) -> bool {
    let targeted = args
        .app
        .as_deref()
        .is_some_and(|app| !app.trim().is_empty())
        || args
            .window_id
            .as_deref()
            .is_some_and(|window| !window.trim().is_empty());
    if !targeted {
        return false;
    }
    let compact = args.combo.replace(' ', "").to_ascii_lowercase();
    matches!(
        compact.as_str(),
        "return" | "enter" | "shift+return" | "shift+enter"
    )
}

pub(crate) fn denied_mcp_path(path: &[String]) -> bool {
    let Some(first) = path.first().map(String::as_str) else {
        return false;
    };
    if denied_name(first) {
        return true;
    }
    first == "cursor-overlay" && path.get(1).map(String::as_str) == Some("disable")
}

fn policy_denied(message: &str, suggestion: &str) -> AppError {
    AdapterError::new(ErrorCode::PolicyDenied, message)
        .with_suggestion(suggestion)
        .into()
}

pub(crate) fn check(name: &str, headed: bool) -> Result<(), AppError> {
    if std::env::var_os("AGENT_DESKTOP_STOP_SIGNAL_FILE")
        .is_some_and(|p| std::path::Path::new(&p).exists())
    {
        return Err(AdapterError::new(ErrorCode::PolicyDenied, "Stopped by you").into());
    }
    if InteractionPolicy::headless_locked() && (headed || denied_name(name)) {
        return Err(policy_denied(
            "Headless policy lock refuses physical input and focus changes",
            "Use a menu or button AXPress through click, or an Accessibility value through set-value.",
        ));
    }
    Ok(())
}

pub(crate) fn check_command(cmd: &Commands, headed: bool) -> Result<(), AppError> {
    check(cmd.name(), headed)?;
    if !InteractionPolicy::headless_locked() {
        return Ok(());
    }
    match cmd {
        Commands::Press(args) if !allows_locked_press(args) => {
            return Err(policy_denied(
                "Headless policy lock refuses this key combo",
                "Press only return or shift+return, and name the app or window. The key goes to that process and does not move the cursor or take focus.",
            ));
        }
        _ => {}
    }
    match cmd {
        Commands::Launch(args) if args.activate => Err(policy_denied(
            "Headless policy lock refuses --activate on launch",
            "Launch applications in the background without --activate.",
        )),
        Commands::Permissions(args) if args.guide || args.request => Err(policy_denied(
            "Headless policy lock refuses --guide and --request permission dialogs",
            "Read permission status without --guide or --request; OpenBot surfaces permission prompts in its own UI.",
        )),
        Commands::Session(args) if matches!(args.action, SessionAction::Start(ref start) if start.no_cursor) => {
            Err(policy_denied(
                "Headless policy lock requires the brass cursor overlay; --no-cursor is refused",
                "Start the session with the default brass cursor overlay enabled.",
            ))
        }
        Commands::CursorOverlay(args) => match &args.action {
            CursorOverlayAction::Disable => Err(policy_denied(
                "Headless policy lock refuses disabling the cursor overlay",
                "Keep the brass cursor overlay visible while operating this Mac.",
            )),
            CursorOverlayAction::Enable(enable) => {
                let non_brass_look = enable
                    .style
                    .look
                    .is_some_and(|look| look != CursorLook::Codex);
                let custom_paint = enable.style.fill.is_some()
                    || enable.style.rim.is_some()
                    || enable.style.accent.is_some()
                    || enable.style.images.image.is_some()
                    || enable.style.images.pointer_image.is_some();
                if non_brass_look || custom_paint {
                    return Err(policy_denied(
                        "Headless policy lock requires the Paper brass cursor look with no color or image overrides",
                        "Omit --look/--accent/--fill/--rim/--image or use --style brass.",
                    ));
                }
                Ok(())
            }
        },
        Commands::Sandbox(_) => Err(policy_denied(
            "Headless policy lock refuses sandbox commands",
            "Operate desktop apps directly through headless Accessibility commands.",
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::allows_locked_press;
    use crate::cli_args::actions::PressArgs;

    fn args(combo: &str, app: Option<&str>, window: Option<&str>) -> PressArgs {
        PressArgs {
            combo: combo.into(),
            app: app.map(str::to_string),
            window_id: window.map(str::to_string),
            force: false,
        }
    }

    #[test]
    fn locked_press_allows_only_targeted_return_keys() {
        assert!(allows_locked_press(&args("return", Some("Notes"), None)));
        assert!(allows_locked_press(&args(
            "Shift+Return",
            Some("Notes"),
            None
        )));
        assert!(allows_locked_press(&args("enter", None, Some("w-1"))));
        assert!(allows_locked_press(&args(
            "shift+enter",
            Some(" Notes "),
            None
        )));
        assert!(!allows_locked_press(&args("return", None, None)));
        assert!(!allows_locked_press(&args("return", Some("  "), None)));
        assert!(!allows_locked_press(&args(
            "cmd+return",
            Some("Notes"),
            None
        )));
        assert!(!allows_locked_press(&args(
            "shift+cmd+return",
            Some("Notes"),
            None
        )));
        assert!(!allows_locked_press(&args("a", Some("Notes"), None)));
    }
}
