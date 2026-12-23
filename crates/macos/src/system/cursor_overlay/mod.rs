mod bridge;
mod child;
mod cues;
mod endpoint;
mod lifecycle;
mod session_flow;
mod spawn;

pub(crate) use child::entry_from_env;
pub(crate) use spawn::update;

pub(super) use agent_desktop_core::{
    cursor_quiet_requested as quiet, cursor_reduce_motion_requested as reduce_motion_requested,
};

/// The longest unlabelled glide eligible for a direct landing under the lease.
pub(super) const SHORT_GLIDE_MS: u64 = 67;
