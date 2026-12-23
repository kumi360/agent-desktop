//! Where the label card is in its appearance.
//!
//! Narrated actions reveal the caption before the cursor departs. A repeated
//! label can be drawn at full opacity and still receive the full lead time.
use super::schedule;
use agent_desktop_core::CURSOR_LABEL_REVEAL_MS;
use std::time::Instant;

#[derive(Clone, Copy)]
pub(crate) enum Reveal {
    /// Nothing is appearing. A card, if there is one, is drawn in full.
    Settled,
    /// The text changed and the card is waiting to appear.
    Pending,
    /// Easing in since this instant.
    Playing(Instant),
}

impl Reveal {
    /// What a label change means for the card: text arriving has to appear,
    /// text going away has nothing to appear.
    pub(crate) fn for_label(label: Option<&str>) -> Self {
        match label {
            Some(_) => Self::Pending,
            None => Self::Settled,
        }
    }

    /// Starts the ease if a card is waiting to appear.
    pub(crate) fn begin(&mut self) {
        if matches!(self, Self::Pending) {
            *self = Self::Playing(Instant::now());
        }
    }

    /// How opaque the card should be drawn right now.
    pub(crate) fn opacity(&self) -> f64 {
        match self {
            Self::Settled => 1.0,
            Self::Pending => 0.0,
            Self::Playing(started) => schedule::reveal_progress(
                started.elapsed().as_millis() as u64,
                CURSOR_LABEL_REVEAL_MS,
            ),
        }
    }

    /// Whether the ease is still running, so a caller knows to keep drawing
    /// frames rather than leaving the card half-arrived.
    pub(crate) fn is_playing(&self) -> bool {
        match self {
            Self::Playing(started) => {
                (started.elapsed().as_millis() as u64) < CURSOR_LABEL_REVEAL_MS
            }
            Self::Settled | Self::Pending => false,
        }
    }
}

#[cfg(test)]
#[path = "reveal_tests.rs"]
mod tests;
