use agent_desktop_core::{
    AppError, CursorOverlayConfig, CursorOverlayControl, Deadline, FileLock, PlatformAdapter,
    context::CommandContext,
    cursor_overlay::{CursorTooltip, CursorTooltipState, truncate_words},
};

use crate::cli::Commands;

pub(crate) fn managed() -> bool {
    cfg!(target_os = "macos")
        && agent_desktop_core::InteractionPolicy::headless_locked()
        && std::env::var_os("AGENT_DESKTOP_ACTIVITY_EVENTS").is_some()
}

fn counted(cmd: &Commands) -> bool {
    if let Commands::Wait(args) = cmd {
        return args.mode.ms.is_none();
    }
    matches!(
        cmd,
        Commands::Click(_)
            | Commands::RightClick(_)
            | Commands::Type(_)
            | Commands::SetValue(_)
            | Commands::Clear(_)
            | Commands::Select(_)
            | Commands::Toggle(_)
            | Commands::Check(_)
            | Commands::Uncheck(_)
            | Commands::Expand(_)
            | Commands::Collapse(_)
            | Commands::Scroll(_)
            | Commands::ScrollTo(_)
            | Commands::Launch(_)
            | Commands::CloseApp(_)
            | Commands::MoveWindow(_)
            | Commands::ResizeWindow(_)
            | Commands::Minimize(_)
            | Commands::Maximize(_)
            | Commands::Restore(_)
            | Commands::NotificationAction(_)
            | Commands::DismissNotification(_)
            | Commands::DismissAllNotifications(_)
            | Commands::OpenSystemSurface(_)
            | Commands::ClipboardSet(_)
            | Commands::ClipboardClear
            | Commands::ClipboardGet(_)
            | Commands::Screenshot(_)
            | Commands::Snapshot(_)
            | Commands::Find(_)
            | Commands::Get(_)
            | Commands::Is(_)
            | Commands::ListWindows(_)
            | Commands::ListApps(_)
            | Commands::ListSurfaces(_)
            | Commands::ListDisplays
            | Commands::ListNotifications(_)
    )
}

pub(super) fn begin(
    cmd: &Commands,
    adapter: &dyn PlatformAdapter,
    context: &CommandContext,
    batch_index: Option<usize>,
) -> Result<Option<DeferredActivity>, AppError> {
    if !managed() || !counted(cmd) {
        return Ok(None);
    }
    let (Some(session_id), Some(agent_id)) = (context.session_id(), context.agent_id()) else {
        return Ok(None);
    };
    let dir = agent_desktop_core::session::session_dir(session_id)?;
    let _lock = FileLock::acquire(
        &dir.join("managed-activity.lock"),
        Deadline::after(4_000)?,
        "desktop activity",
    )?;
    crate::command_policy::headless_lock::check_command(cmd, context.is_headed())?;
    let active = agent_desktop_core::session::read_manifest(session_id)?.is_some_and(|manifest| {
        manifest.ended_at.is_none() && manifest.cursor_overlay.is_enabled()
    });
    if !active {
        return Err(agent_desktop_core::AppError::invalid_input(
            "The computer use session has ended.",
        ));
    }
    let tooltip = action_tooltip(cmd, agent_id, batch_index);
    let config = CursorOverlayConfig::enabled(None, 6)?;
    let control = CursorOverlayControl::enable(session_id.to_owned(), config.style().clone())
        .with_agent_id(Some(agent_id.to_owned()))
        .with_opening_tooltip(tooltip);
    let activity = DeferredActivity {
        control,
        command: cmd.name(),
        index: batch_index,
    };
    if requires_delivery_confirmation(cmd) {
        Ok(Some(activity))
    } else {
        activity.show(adapter, false)?;
        Ok(None)
    }
}

pub(super) struct DeferredActivity {
    control: CursorOverlayControl,
    command: &'static str,
    index: Option<usize>,
}

impl DeferredActivity {
    fn show(&self, adapter: &dyn PlatformAdapter, confirmed: bool) -> Result<(), AppError> {
        adapter.update_cursor_overlay(&self.control)?;
        eprintln!(
            "OPENBOT_DESKTOP_ACTIVE {}",
            serde_json::json!({ "command": self.command, "index": self.index, "confirmed": confirmed })
        );
        Ok(())
    }

    pub(super) fn finish(
        self,
        adapter: &dyn PlatformAdapter,
        result: &Result<serde_json::Value, AppError>,
    ) {
        if delivered(result) {
            let _ = self.show(adapter, true);
        }
    }
}

fn delivered(result: &Result<serde_json::Value, AppError>) -> bool {
    use agent_desktop_core::DeliverySemantics;
    match result {
        Ok(report) => report["disposition"]["delivery"] != "not_delivered",
        Err(AppError::Adapter(error)) => matches!(
            error.disposition,
            DeliverySemantics::DeliveredVerified | DeliverySemantics::DeliveredUnverified
        ),
        Err(_) => false,
    }
}

fn requires_delivery_confirmation(cmd: &Commands) -> bool {
    matches!(
        cmd,
        Commands::CloseApp(_)
            | Commands::MoveWindow(_)
            | Commands::ResizeWindow(_)
            | Commands::Minimize(_)
            | Commands::Maximize(_)
            | Commands::Restore(_)
    )
}

#[cfg(test)]
#[test]
fn denied_or_unperformed_operations_do_not_confirm_activity() {
    use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};
    use serde_json::json;
    assert!(!delivered(&Err(AdapterError::new(
        ErrorCode::PolicyDenied,
        "Fixture denial"
    )
    .with_disposition(DeliverySemantics::not_delivered())
    .into())));
    assert!(!delivered(&Ok(
        json!({ "disposition": { "delivery": "not_delivered" } })
    )));
    assert!(delivered(&Ok(
        json!({ "disposition": { "delivery": "delivered_verified" } })
    )));
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cue {
    index: Option<usize>,
    state: CursorTooltipState,
    action: String,
    detail: Option<String>,
    step: Option<u32>,
    step_total: Option<u32>,
}

fn action_tooltip(cmd: &Commands, agent_id: &str, index: Option<usize>) -> CursorTooltip {
    let cue = std::env::var("AGENT_DESKTOP_CURRENT_CUES")
        .ok()
        .and_then(|value| serde_json::from_str::<Vec<Cue>>(&value).ok())
        .and_then(|cues| cues.into_iter().find(|cue| cue.index == index));
    let Some(cue) = cue else {
        let mut tooltip = CursorTooltip::from_env(agent_id, CursorTooltipState::Moving);
        tooltip.action = action_label(cmd);
        return tooltip;
    };
    let mut tooltip = CursorTooltip::from_env(agent_id, cue.state);
    tooltip.action = truncate_words(&cue.action, 64);
    tooltip.detail = cue
        .detail
        .as_deref()
        .map(|detail| truncate_words(detail, 64));
    tooltip.step = cue.step;
    tooltip.step_total = cue.step_total;
    tooltip
}

fn action_label(cmd: &Commands) -> String {
    let name = cmd.name();
    match cmd {
        Commands::Snapshot(_) | Commands::Find(_) | Commands::Get(_) | Commands::Is(_) => {
            "Reading the screen".into()
        }
        Commands::Screenshot(_) => "Taking a screenshot".into(),
        Commands::ListApps(_) => "Listing apps".into(),
        Commands::ListWindows(_) => "Listing windows".into(),
        Commands::Click(_) | Commands::RightClick(_) => "Clicking".into(),
        Commands::Type(_) | Commands::SetValue(_) => "Typing".into(),
        Commands::Scroll(_) | Commands::ScrollTo(_) => "Scrolling".into(),
        _ => name.replace('-', " "),
    }
}
