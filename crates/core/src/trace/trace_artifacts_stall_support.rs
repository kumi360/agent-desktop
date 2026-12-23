use super::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ATTEMPTS: usize = 6;
const SHORTEST_STALL: Duration = Duration::from_millis(50);
const STALL_REASONS: [&str; 4] = [
    "\"deadline\"",
    "\"dispatch_budget\"",
    "\"lock_failed\"",
    "\"adapter: TIMEOUT\"",
];

/// Records `actions` actions in one fresh session and returns its screenshot
/// files and trace text.
///
/// Artifact capture gives up on the clock by design, and flushing files to a
/// busy disk can outlast that clock. Only an attempt that ran out of time on an
/// uncontended lock or a capture window, or whose artifact event was dropped for
/// the same reason, is repeated in a new session, and only if that much time
/// really passed. Anything else is returned for the caller to
/// judge, and a build that never captures in time fails on every attempt.
pub(in crate::trace::trace_artifacts) fn record_without_stall(
    adapter: &dyn PlatformAdapter,
    actions: usize,
) -> (Vec<PathBuf>, String) {
    let mut last = String::new();
    for _ in 0..ATTEMPTS {
        let started = Instant::now();
        let stall = match record(adapter, actions) {
            Ok((screens, body)) if !stalled(&body) => return (screens, body),
            Ok((_, body)) => body,
            Err(error) if timed_out_unopposed(&error) => format!("{error:?}"),
            Err(error) => panic!("{error:?}"),
        };
        assert!(
            started.elapsed() >= SHORTEST_STALL,
            "gave up before its time ran out: {stall}"
        );
        last = stall;
    }
    panic!("ran out of time in {ATTEMPTS} attempts: {last}");
}

fn record(
    adapter: &dyn PlatformAdapter,
    actions: usize,
) -> Result<(Vec<PathBuf>, String), crate::AppError> {
    let manifest = try_artifacts_session()?;
    let context = CommandContext::new(Some(manifest.id.clone()), None, false)?;
    for _ in 0..actions {
        run_ref_action(&context, adapter, 42)?;
    }
    let trace_dir = RefStore::for_session(Some(&manifest.id))?.trace_dir();
    let body = files_in(&trace_dir)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    Ok((files_in(&trace_dir.join("screens")), body))
}

fn files_in(directory: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(directory)
        .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default()
}

fn stalled(body: &str) -> bool {
    !body.contains("\"action.artifacts\"")
        || STALL_REASONS.iter().any(|reason| body.contains(reason))
}

fn timed_out_unopposed(error: &crate::AppError) -> bool {
    let crate::AppError::Adapter(error) = error else {
        return false;
    };
    error.code == crate::ErrorCode::Timeout
        && error
            .details
            .as_ref()
            .is_none_or(|details| details["contention_count"] == 0)
}

#[test]
fn only_a_wait_that_ran_out_of_time_is_repeated() {
    let event = |fields: &str| format!(r#"{{"event":"action.artifacts",{fields}}}"#);
    assert!(stalled(r#"{"event":"action.dispatch.ok"}"#));
    assert!(stalled(&event(r#""skipped":"lock_failed""#)));
    assert!(stalled(&event(r#""skipped_pre":"deadline""#)));
    assert!(!stalled(&event(r#""skipped":"budget""#)));
    assert!(!stalled(&event(r#""skipped":"write_failed""#)));
    let lock_timeout = |contended: u64| {
        crate::AppError::Adapter(
            AdapterError::new(crate::ErrorCode::Timeout, "late")
                .with_details(serde_json::json!({ "contention_count": contended })),
        )
    };
    assert!(timed_out_unopposed(&lock_timeout(0)));
    assert!(!timed_out_unopposed(&lock_timeout(1)));
    let refused = AdapterError::new(crate::ErrorCode::PermDenied, "no");
    assert!(!timed_out_unopposed(&crate::AppError::Adapter(refused)));
}
