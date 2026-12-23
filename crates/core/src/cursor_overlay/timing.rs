/// How long a platform renderer may take to report that the cursor reached its
/// destination before the action dispatches anyway.
pub const CURSOR_ARRIVAL_TIMEOUT_MS: u64 = 1_400;

/// How long a step's label is on screen, with the cursor still, before the
/// cursor sets off toward the target, so a person watching reads what is
/// about to happen before it happens.
pub const CURSOR_ANNOUNCE_LEAD_MS: u64 = 450;

/// The largest cursor travel plus dwell. With the announcement lead it still
/// leaves room for the socket round trip and frame pacing inside the arrival
/// timeout.
pub const CURSOR_MOTION_BUDGET_MS: u64 = 700;

const _: () =
    assert!(CURSOR_ANNOUNCE_LEAD_MS + CURSOR_MOTION_BUDGET_MS + 200 <= CURSOR_ARRIVAL_TIMEOUT_MS);

/// How long the quiet cursor waits after a settled step before it rests.
/// A narrated session keeps its cursor visible.
pub const CURSOR_QUIET_REST_MS: u64 = 700;

/// Original public name retained for callers using the previous API.
pub const CURSOR_THINK_DELAY_MS: u64 = CURSOR_QUIET_REST_MS;

/// How long a session's opening note, "Starting session: ...", stays on
/// screen at the centre of the main display before the first step.
pub const CURSOR_INTRO_HOLD_MS: u64 = 1_500;

/// How long the closing note stays beside the cursor before it fades out.
pub const CURSOR_FAREWELL_HOLD_MS: u64 = 1_500;

/// What the cursor says when its session ends.
pub const CURSOR_FAREWELL: &str = "Completed, ending session";

/// How long the overlay outside a session stays visible before it rests.
pub const CURSOR_IDLE_REST_MS: u64 = 6_000;

/// How long an action's narration, such as "Restoring TextEdit", stays on
/// the label once drawn. It then fades, so a caption never outlives its
/// action and never describes the next one.
pub const CURSOR_NARRATION_HOLD_MS: u64 = 2_400;

/// How long the outline around a clicked element stays on screen.
pub const CURSOR_HIGHLIGHT_HOLD_MS: u64 = 900;

/// How long the overlay takes to fade out once it rests.
///
/// The macOS idle loop advances this fade and cancels it on the next action.
pub const CURSOR_REST_FADE_MS: u64 = 156;

/// How long the label card takes to appear once its text changes.
///
/// The native macOS bridge also defines the duration of its opacity and
/// scale animation.
pub const CURSOR_LABEL_REVEAL_MS: u64 = 180;
