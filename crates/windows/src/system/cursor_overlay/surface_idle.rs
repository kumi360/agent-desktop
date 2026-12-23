//! Keep the arrow through live sessions, even when a caption has faded.

use super::{SurfaceHost, animation, label, schedule, session_state};
use agent_desktop_core::{
    AMBIENT_CURSOR_ID, CURSOR_FAREWELL, CURSOR_FAREWELL_HOLD_MS, CURSOR_REST_FADE_MS,
};
use std::time::{Duration, Instant};

const WATCH_INTERVAL: Duration = Duration::from_secs(1);
const SESSION_IDLE_EXIT: Duration = Duration::from_secs(900);
const AMBIENT_IDLE_EXIT: Duration = Duration::from_secs(120);

impl SurfaceHost {
    pub(super) fn driven(&self) -> bool {
        self.session_id != AMBIENT_CURSOR_ID
    }

    fn rest_after(&self) -> Option<Duration> {
        label::rest_ms(self.driven(), self.presentation.quiet, self.rest.settled)
            .map(Duration::from_millis)
    }

    pub(crate) fn idle_tick(&self) -> Duration {
        let mut wait = WATCH_INTERVAL.saturating_sub(self.rest.last_check.elapsed());
        if !self.rest.resting && !self.rest.hidden {
            if let Some(remaining) = self.presentation.expiring() {
                wait = wait.min(remaining);
            }
            if let Some(after) = self.rest_after() {
                wait = wait.min(after.saturating_sub(self.rest.quiet_since.elapsed()));
            }
            if self.presentation.heading.turning() {
                wait = wait.min(schedule::frame_interval(self.topology.refresh_hz()));
            }
        }
        wait.max(schedule::frame_interval(self.topology.refresh_hz()))
    }

    pub(crate) fn rest(&mut self) {
        self.window.pump();
        if self.rest.resting || self.rest.hidden {
            return;
        }
        let elapsed = self.rest.quiet_since.elapsed();
        if let Some(after) = self.rest_after()
            && elapsed >= after
        {
            let fade = elapsed.saturating_sub(after);
            let progress = fade.as_secs_f64() * 1000.0 / CURSOR_REST_FADE_MS as f64;
            if self.presentation.reduced || progress >= 1.0 {
                self.clear();
                self.rest.resting = true;
            } else {
                self.paint(0.0, None, 0.0, 1.0 - progress);
            }
            return;
        }
        let turn = self.presentation.heading.settle();
        let fade = self
            .presentation
            .expiring()
            .is_some_and(|time| time.is_zero());
        if fade && (self.presentation.reduced || self.presentation.opacity() == 0.0) {
            self.presentation.set_label(None, false);
        }
        if turn || fade {
            self.draw(0.0, None, 0.0);
        }
    }

    /// An explicit end has a recorded timestamp. A disabled, expired or
    /// missing session leaves without making a claim about completion.
    pub(super) fn finish(&mut self) {
        if self.rest.hidden || self.rest.resting {
            self.clear();
            return;
        }
        self.caret.hide();
        let completed = self.driven()
            && !self.presentation.quiet
            && matches!(session_state::read_manifest(&self.session_id), Some(Ok(body)) if session_state::completed(&body));
        self.presentation.route = None;
        self.presentation
            .set_label(completed.then(|| CURSOR_FAREWELL.to_owned()), false);
        if completed {
            self.hold_label(CURSOR_FAREWELL_HOLD_MS);
        }
        let duration = if self.presentation.reduced { 200 } else { 600 };
        let frames = animation::Frames::at(self.topology.refresh_hz());
        while frames.elapsed_ms() < duration {
            let elapsed = frames.elapsed_ms() as u32;
            self.paint(
                0.0,
                None,
                0.0,
                schedule::rest_fade(elapsed, duration as u32),
            );
            frames.wait();
        }
        self.clear();
    }

    pub(crate) fn session_finished(&mut self) -> bool {
        if self.rest.last_check.elapsed() < WATCH_INTERVAL {
            return false;
        }
        self.rest.last_check = Instant::now();
        self.topology.reprobe();
        let (timeout, reading) = if self.driven() {
            (
                SESSION_IDLE_EXIT,
                session_state::classify(session_state::read_manifest(&self.session_id)),
            )
        } else {
            let reading = if agent_desktop_core::ambient_active() {
                session_state::SessionReading::Live
            } else {
                session_state::SessionReading::Finished
            };
            (AMBIENT_IDLE_EXIT, reading)
        };
        if self.rest.quiet_since.elapsed() >= timeout || self.watch.observe(reading) {
            self.finish();
            return true;
        }
        false
    }
}
