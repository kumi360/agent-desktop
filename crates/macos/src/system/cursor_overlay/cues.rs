//! A step can carry its narration through the effect. A quiet session rests
//! after delivery, with more time for steps that are still in progress.

use agent_desktop_core::{
    CURSOR_NARRATION_HOLD_MS, CURSOR_THINK_DELAY_MS, CursorOverlayInstruction, CursorPhase,
};
use std::time::{Duration, Instant};

const MID_STEP_REST_MS: u64 = 2_500;

#[derive(Debug, Default)]
pub(super) struct Cues {
    narrated_at: Option<Instant>,
    label: Option<String>,
    settled: bool,
}

impl Cues {
    /// An effect sent with no label of its own keeps the narration of the
    /// step it finishes on screen, so "Clicking Bold" stays while the click
    /// lands instead of blinking away.
    pub(super) fn carry(
        &self,
        instruction: &CursorOverlayInstruction,
    ) -> Option<CursorOverlayInstruction> {
        let label = self.label.as_deref()?;
        (instruction.label().is_none() && instruction.phase() == CursorPhase::Effect)
            .then(|| instruction.clone().with_narration(Some(label)))
    }

    pub(super) fn drawn(&mut self, instruction: &CursorOverlayInstruction, now: Instant) {
        let phase = instruction.phase();
        let caret = matches!(phase, CursorPhase::Caret | CursorPhase::CaretFollow);
        if instruction.is_narrated() {
            self.narrated_at = Some(now);
            self.label = instruction.label().map(str::to_owned);
        } else if !caret {
            self.narrated_at = None;
            self.label = None;
        }
        self.settled = caret || phase == CursorPhase::Effect;
    }

    /// The opening note was shown and the session is waiting for its first
    /// step.
    pub(super) fn opened(&mut self) {
        self.narrated_at = Some(Instant::now());
        self.label = None;
        self.settled = true;
    }

    pub(super) fn rest_due(&self, quiet_for: Duration) -> bool {
        let delay = if self.settled {
            CURSOR_THINK_DELAY_MS
        } else {
            MID_STEP_REST_MS
        };
        quiet_for >= Duration::from_millis(delay)
    }

    /// Whether the current narration has had time to settle
    /// and should fade, so it never captions the next, different action.
    pub(super) fn narration_due(&self, now: Instant) -> bool {
        self.narrated_at.is_some_and(|at| {
            now.saturating_duration_since(at) >= Duration::from_millis(CURSOR_NARRATION_HOLD_MS)
        })
    }

    pub(super) fn narration_faded(&mut self) {
        self.narrated_at = None;
        self.label = None;
    }
}

#[cfg(test)]
#[path = "cues_tests.rs"]
mod tests;
