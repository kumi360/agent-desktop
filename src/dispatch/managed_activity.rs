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
    let mut activity = DeferredActivity {
        control,
        command: cmd.name(),
        index: batch_index,
        shown: false,
    };
    if !requires_delivery_confirmation(cmd) {
        activity.show(adapter, false)?;
    }
    Ok(Some(activity))
}

pub(super) struct DeferredActivity {
    control: CursorOverlayControl,
    command: &'static str,
    index: Option<usize>,
    shown: bool,
}

impl DeferredActivity {
    fn show(&mut self, adapter: &dyn PlatformAdapter, confirmed: bool) -> Result<(), AppError> {
        let overlay_unavailable = adapter.update_cursor_overlay(&self.control).is_err();
        emit_activity(&overlay_cue(
            self.command,
            self.index,
            confirmed,
            overlay_unavailable,
        ));
        self.shown = true;
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        adapter: &dyn PlatformAdapter,
        result: &Result<serde_json::Value, AppError>,
    ) {
        if !self.shown && delivered(result) {
            let _ = self.show(adapter, true);
        }
        if self.shown {
            emit_activity(&finished_cue(self.command, self.index));
            // A search is not a mutating command, so the dispatch hide/show
            // pair never runs. Without this, the chip stays where the cursor
            // stopped, including across a card close and reopen.
            let _ = adapter.update_cursor_overlay(
                &CursorOverlayControl::show(self.control.session_id().to_owned())
                    .with_agent_id(self.control.agent_id().map(str::to_owned)),
            );
        }
    }
}

fn overlay_cue(
    command: &str,
    index: Option<usize>,
    confirmed: bool,
    overlay_unavailable: bool,
) -> serde_json::Value {
    serde_json::json!({
        "command": command,
        "index": index,
        "confirmed": confirmed,
        "overlayUnavailable": overlay_unavailable,
    })
}

fn finished_cue(command: &str, index: Option<usize>) -> serde_json::Value {
    serde_json::json!({
        "command": command,
        "index": index,
        "finished": true,
    })
}

fn emit_activity(payload: &serde_json::Value) {
    #[cfg(test)]
    ACTIVITY_LINES.with(|lines| lines.borrow_mut().push(payload.clone()));
    eprintln!("OPENBOT_DESKTOP_ACTIVE {payload}");
}

#[cfg(test)]
thread_local! {
    static ACTIVITY_LINES: std::cell::RefCell<Vec<serde_json::Value>> =
        const { std::cell::RefCell::new(Vec::new()) };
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

#[cfg(test)]
struct OverlayDown;

#[cfg(test)]
impl agent_desktop_core::ObservationOps for OverlayDown {}
#[cfg(test)]
impl agent_desktop_core::ActionOps for OverlayDown {}
#[cfg(test)]
impl agent_desktop_core::InputOps for OverlayDown {}
#[cfg(test)]
impl agent_desktop_core::SystemOps for OverlayDown {
    fn update_cursor_overlay(
        &self,
        _control: &CursorOverlayControl,
    ) -> Result<(), agent_desktop_core::AdapterError> {
        Err(agent_desktop_core::AdapterError::not_supported("overlay"))
    }
}

#[cfg(test)]
struct ChipHideRecorder {
    shows: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl agent_desktop_core::ObservationOps for ChipHideRecorder {}
#[cfg(test)]
impl agent_desktop_core::ActionOps for ChipHideRecorder {}
#[cfg(test)]
impl agent_desktop_core::InputOps for ChipHideRecorder {}
#[cfg(test)]
impl agent_desktop_core::SystemOps for ChipHideRecorder {
    fn update_cursor_overlay(
        &self,
        control: &CursorOverlayControl,
    ) -> Result<(), agent_desktop_core::AdapterError> {
        if control.is_show() {
            self.shows
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(())
    }
}

#[test]
fn finished_search_hides_the_chip() {
    use serde_json::json;
    ACTIVITY_LINES.with(|lines| lines.borrow_mut().clear());
    let config = CursorOverlayConfig::enabled(None, 6).expect("overlay style");
    let adapter = ChipHideRecorder {
        shows: std::sync::atomic::AtomicUsize::new(0),
    };
    let activity = DeferredActivity {
        control: CursorOverlayControl::enable("fixture-session".into(), config.style().clone())
            .with_agent_id(Some("agent-rook".into())),
        command: "find",
        index: Some(0),
        shown: true,
    };
    activity.finish(
        &adapter,
        &Ok(json!({ "disposition": { "delivery": "delivered_verified" } })),
    );
    assert_eq!(adapter.shows.load(std::sync::atomic::Ordering::Relaxed), 1);
    let lines = ACTIVITY_LINES.with(|lines| lines.borrow().clone());
    assert_eq!(
        lines.last().map(|line| line["finished"].as_bool()),
        Some(Some(true))
    );
    assert_eq!(
        lines.last().map(|line| line["command"].as_str()),
        Some(Some("find"))
    );
}

#[cfg(test)]
fn window_activity() -> DeferredActivity {
    let config = CursorOverlayConfig::enabled(None, 6).expect("overlay style");
    DeferredActivity {
        control: CursorOverlayControl::enable("fixture-session".into(), config.style().clone()),
        command: "move-window",
        index: Some(2),
        shown: false,
    }
}

#[test]
fn failed_overlay_still_reports_the_row_then_finishes_the_step() {
    use serde_json::json;
    ACTIVITY_LINES.with(|lines| lines.borrow_mut().clear());
    let mut activity = window_activity();
    activity.show(&OverlayDown, true).expect("report");
    activity.finish(
        &OverlayDown,
        &Ok(json!({ "disposition": { "delivery": "delivered_verified" } })),
    );
    let lines = ACTIVITY_LINES.with(|lines| lines.borrow().clone());
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["command"], "move-window");
    assert_eq!(lines[0]["index"], 2);
    assert_eq!(lines[0]["confirmed"], true);
    assert_eq!(lines[0]["overlayUnavailable"], true);
    assert_ne!(lines[0]["finished"], true);
    assert_eq!(lines[1]["finished"], true);
    assert_eq!(lines[1]["command"], "move-window");
    assert_eq!(lines[1]["index"], 2);
}

#[test]
fn undelivered_window_action_emits_no_row() {
    use serde_json::json;
    ACTIVITY_LINES.with(|lines| lines.borrow_mut().clear());
    window_activity().finish(
        &OverlayDown,
        &Ok(json!({ "disposition": { "delivery": "not_delivered" } })),
    );
    assert!(ACTIVITY_LINES.with(|lines| lines.borrow().is_empty()));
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
