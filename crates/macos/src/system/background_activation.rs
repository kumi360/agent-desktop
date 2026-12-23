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
        poll_until(deadline, ACTIVATION_LIMIT, POLL_PAUSE, || {
            believes_active(identity.pid(), deadline)
        })?;
        Ok(Some(activation))
    }
}

/// Waits until `ready` holds. An app that just became active revalidates its
/// menu items on its own, but at most about once a second.
pub(crate) fn menus_refreshed(
    deadline: Deadline,
    ready: impl FnMut() -> Result<bool, AdapterError>,
) -> Result<bool, AdapterError> {
    poll_until(deadline, REFRESH_LIMIT, REFRESH_PAUSE, ready)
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
        if SignalHold::interrupted() {
            return Err(AdapterError::new(
                ErrorCode::ActionFailed,
                "The command was interrupted before anything was pressed",
            ));
        }
        if ready()? {
            return Ok(true);
        }
        if Instant::now() >= end {
            return Ok(false);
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
