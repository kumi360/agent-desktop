//! Lets one background app act as the active app without bringing it forward.
//!
//! AppKit ignores menu shortcuts and greys out menu items while an app believes
//! it is inactive, so a key or menu press sent to a background app is accepted
//! and then does nothing. The app learns whether it is active from an event in
//! its own queue. Posting that event to one process enables its menus while the
//! workspace keeps the same frontmost app, and the matching event undoes it.

use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode};
use std::time::{Duration, Instant};

use crate::system::process::{interrupt::SignalHold, process_identity::ProcessIdentity};

const ACTIVATION_LIMIT: Duration = Duration::from_millis(250);
const BUSY_LIMIT: Duration = Duration::from_millis(3_000);
const REFRESH_LIMIT: Duration = Duration::from_millis(1500);
const REFRESH_PAUSE: Duration = Duration::from_millis(30);
const POLL_PAUSE: Duration = Duration::from_millis(5);
const DELIVERY_SETTLE: Duration = Duration::from_millis(60);

/// Holds a background app in its active state until dropped.
pub(crate) struct BackgroundActivation {
    identity: ProcessIdentity,
    _hold: SignalHold,
}

impl BackgroundActivation {
    /// Returns `None` when the app already is the frontmost app, which needs no
    /// help and must not be told it became inactive afterwards.
    ///
    /// Nothing is delivered here, so every failure is safe to retry.
    pub(crate) fn begin(
        identity: ProcessIdentity,
        deadline: Deadline,
    ) -> Result<Option<Self>, AdapterError> {
        Self::try_begin(identity, deadline)
            .map_err(|error| error.with_disposition(DeliverySemantics::not_delivered()))
    }

    fn try_begin(
        identity: ProcessIdentity,
        deadline: Deadline,
    ) -> Result<Option<Self>, AdapterError> {
        if owns_front(identity.pid(), deadline)? {
            return Ok(None);
        }
        let hold = SignalHold::begin();
        if !post(identity, true) {
            tracing::debug!("background activation event was not posted");
            return Ok(None);
        }
        let activation = Self {
            identity,
            _hold: hold,
        };
        settle(deadline, || believes_active(identity.pid(), deadline))?;
        Ok(Some(activation))
    }
}

/// Waits for the app to report itself active. An app busy with its own
/// activation answers nothing for a while, and repeating the command would only
/// activate it again, so that silence is waited out. An app that does answer,
/// but never as active, is left as it is after a short while.
fn settle(
    deadline: Deadline,
    mut active: impl FnMut() -> Result<bool, AdapterError>,
) -> Result<bool, AdapterError> {
    let mut first_answer = None;
    poll_until(deadline, BUSY_LIMIT, POLL_PAUSE, || {
        let Some(active) = unless_busy(active(), deadline)? else {
            return Ok(false);
        };
        let answered = *first_answer.get_or_insert_with(Instant::now);
        Ok(active || answered.elapsed() >= ACTIVATION_LIMIT)
    })
}

/// `None` when the app did not answer in time although the command still has
/// time left.
fn unless_busy(
    read: Result<bool, AdapterError>,
    deadline: Deadline,
) -> Result<Option<bool>, AdapterError> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code == ErrorCode::Timeout && !deadline.remaining().is_zero() => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Refuses to go on once a signal asked the command to stop. Called right
/// before every key and accessibility change is sent, because a held signal no
/// longer ends the process by itself.
pub(crate) fn ensure_not_interrupted() -> Result<(), AdapterError> {
    if SignalHold::interrupted() {
        return Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "The command was interrupted before anything was pressed",
        )
        .with_disposition(DeliverySemantics::not_delivered()));
    }
    Ok(())
}

/// Waits until `ready` holds. An app that just became active revalidates its
/// menu items on its own, but at most about once a second.
pub(crate) fn menus_refreshed(
    deadline: Deadline,
    mut ready: impl FnMut() -> Result<bool, AdapterError>,
) -> Result<bool, AdapterError> {
    poll_until(deadline, REFRESH_LIMIT, REFRESH_PAUSE, || {
        Ok(unless_busy(ready(), deadline)?.unwrap_or(false))
    })
}

/// Undoes the activation. The app was in the background when it began, so an
/// unreadable workspace is no reason to leave it believing it is active.
impl Drop for BackgroundActivation {
    fn drop(&mut self) {
        std::thread::sleep(DELIVERY_SETTLE);
        let owns_front = Deadline::after(1_000)
            .and_then(|deadline| owns_front(self.identity.pid(), deadline))
            .unwrap_or(false);
        if !owns_front {
            post(self.identity, false);
        }
    }
}

/// Reads the workspace, because an app posted an activation event reports
/// itself as frontmost through accessibility.
fn owns_front(pid: i32, deadline: Deadline) -> Result<bool, AdapterError> {
    let end = crate::tree::locator_deadline::from_operation(deadline)?;
    Ok(
        crate::system::app::workspace_apps::focused_owner_until(end)?
            .is_some_and(|owner| owner.pid == pid),
    )
}

pub(crate) fn believes_active(pid: i32, deadline: Deadline) -> Result<bool, AdapterError> {
    let end = crate::tree::locator_deadline::from_operation(deadline)?;
    let app = crate::tree::element_for_pid(pid);
    Ok(crate::tree::surface_read::boolean(&app, "AXFrontmost", end)?.unwrap_or(false))
}

fn poll_until(
    deadline: Deadline,
    limit: Duration,
    pause: Duration,
    mut ready: impl FnMut() -> Result<bool, AdapterError>,
) -> Result<bool, AdapterError> {
    let end = Instant::now() + deadline.remaining_slice(limit)?;
    loop {
        ensure_not_interrupted()?;
        let ready = ready()?;
        ensure_not_interrupted()?;
        if ready || Instant::now() >= end {
            return Ok(ready);
        }
        std::thread::sleep(pause.min(deadline.remaining()));
    }
}

fn post(identity: ProcessIdentity, active: bool) -> bool {
    matches!(identity.still_matches(), Ok(true))
        && crate::system::appkit_bridge::post_activation_event(identity.pid(), active)
}

#[cfg(test)]
#[path = "background_activation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stop_signal_tests.rs"]
mod stop_signal_tests;
