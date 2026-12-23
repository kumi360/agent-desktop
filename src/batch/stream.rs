use std::io::{BufRead, IsTerminal, Read};
use std::process::ExitCode;

use agent_desktop_core::{AppError, Deadline, commands::batch::BatchCommand, session};

use super::preparation::{MAX_BATCH_ENTRIES, MAX_BATCH_JSON_BYTES};
use crate::{Cli, Commands};

/// The caller waits for one result before committing its next action with LF.
/// No desktop lease or resolved element survives a round trip to the caller.
pub(crate) fn run(cli: &Cli, timeout_ms: u64) -> ExitCode {
    if std::io::stdin().is_terminal() {
        return crate::finish(
            "batch",
            Err(AppError::invalid_input("batch - requires a pipe")),
        );
    }
    match serve(cli, timeout_ms) {
        Ok(exit) => exit,
        Err(error) => crate::finish("batch", Err(crate::pre_dispatch_error(error))),
    }
}

fn active(session_id: &str) -> Result<u64, AppError> {
    session::read_manifest(session_id)?
        .filter(|m| {
            m.id == session_id && m.ended_at.is_none() && !m.trace_enabled() && !m.artifacts_full()
        })
        .map(|m| m.created_at)
        .ok_or_else(|| AppError::invalid_input("batch - requires an active untraced session"))
}

fn serve(cli: &Cli, timeout_ms: u64) -> Result<ExitCode, AppError> {
    let deadline = Deadline::after(timeout_ms)?;
    if cli.interaction.headed
        || std::env::var("AGENT_DESKTOP_POLICY_LOCK").as_deref() != Ok("headless")
        || cli.trace.is_some()
        || cli.trace_strict
        || cli.visual_debug.debug
        || crate::build_wait_selector(cli)?.is_some()
    {
        return Err(AppError::invalid_input(
            "batch - requires locked headless delivery without tracing, visual debug or selector waits",
        ));
    }
    agent_desktop_core::validate_state_root_env()?;
    let session_id = cli
        .identity
        .session
        .as_deref()
        .ok_or_else(|| AppError::invalid_input("batch - requires --session"))?;
    let created = active(session_id)?;
    #[cfg(target_os = "macos")]
    agent_desktop_macos::MacOSAdapter::prepare_click();
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    std::thread::Builder::new().spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut remaining = MAX_BATCH_JSON_BYTES;
        for index in 0..=MAX_BATCH_ENTRIES {
            let item = next_line(&mut input, &mut remaining, index);
            let done = !matches!(item, Ok(Some(_)));
            if tx.send(item).is_err() || done {
                break;
            }
        }
    })?;
    loop {
        let item = rx
            .recv_timeout(deadline.remaining())
            .map_err(|error| match error {
                std::sync::mpsc::RecvTimeoutError::Timeout => {
                    AppError::from(deadline.timeout_error())
                }
                std::sync::mpsc::RecvTimeoutError::Disconnected => {
                    AppError::invalid_input("Input reader stopped")
                }
            })??;
        let Some(bytes) = item else {
            return Ok(ExitCode::SUCCESS);
        };
        let command = parse(&bytes)?;
        if active(session_id)? != created {
            return Err(AppError::invalid_input("The pinned session changed"));
        }
        let typed = matches!(command, Commands::Type(_));
        let name = command.name();
        let result = crate::execute_with_deadline(cli, command, Some(deadline), None);
        let code = crate::finish(name, crate::cli_args::stdin::redact_result(result, typed));
        if code != ExitCode::SUCCESS {
            return Ok(code);
        }
    }
}

fn next_line(
    reader: &mut impl BufRead,
    remaining: &mut usize,
    index: usize,
) -> Result<Option<Vec<u8>>, AppError> {
    let mut bytes = Vec::new();
    let count = reader
        .by_ref()
        .take(*remaining as u64 + 1)
        .read_until(b'\n', &mut bytes)?;
    if count == 0 {
        return Ok(None);
    }
    if index == MAX_BATCH_ENTRIES || count > *remaining || bytes.last() != Some(&b'\n') {
        return Err(AppError::invalid_input(
            "Incomplete line or batch limit exceeded",
        ));
    }
    *remaining -= count;
    Ok(Some(bytes))
}

fn parse(bytes: &[u8]) -> Result<Commands, AppError> {
    let invalid = || {
        AppError::invalid_input(
            "Expected a window snapshot, click or type with object args and no session override",
        )
    };
    let item: BatchCommand = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if item.session.is_some()
        || !item.args.is_object()
        || !matches!(item.command.as_str(), "click" | "type" | "snapshot")
    {
        return Err(invalid());
    }
    let command = super::parse_command(item).map_err(|_| invalid())?;
    if let Commands::Snapshot(args) = &command
        && (args.surface != crate::cli_args::Surface::Window
            || args.root.is_some()
            || args.force_electron_a11y
            || args
                .scope
                .app
                .as_deref()
                .is_none_or(|app| app.trim().is_empty())
            || args
                .scope
                .window_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty()))
    {
        return Err(invalid());
    }
    if let Commands::Type(args) = &command {
        let text = args.text.as_deref().ok_or_else(invalid)?;
        crate::cli_args::stdin::validate_bytes(text.as_bytes())?;
    }
    Ok(command)
}
