use super::child_source::READ_ATTEMPTS;

#[derive(Default)]
pub(crate) struct ChildReadStatus {
    pub(crate) attempts: u64,
    pub(crate) refused_attempts: usize,
    pub(crate) health: agent_desktop_core::LocatorReadHealth,
    pub(crate) invalid_element: bool,
    pub(crate) api_disabled: bool,
    pub(crate) count_changed: bool,
    pub(crate) cursor_stalled: bool,
}

impl ChildReadStatus {
    pub(crate) fn merge(&mut self, other: Self) {
        self.attempts += other.attempts;
        self.refused_attempts += other.refused_attempts;
        self.health.cannot_complete += other.health.cannot_complete;
        self.health.native_read_failures += other.health.native_read_failures;
        self.health.deadline_exhausted = self
            .health
            .deadline_exhausted
            .max(other.health.deadline_exhausted);
        self.invalid_element |= other.invalid_element;
        self.api_disabled |= other.api_disabled;
        self.count_changed |= other.count_changed;
        self.cursor_stalled |= other.cursor_stalled;
    }

    /// Whether every attempt was answered with an outright refusal and nothing
    /// that a later read could change. A cancelled or timed-out read, a moving
    /// child list and a vanished element are all excluded, because those can
    /// still hide children that exist.
    pub(crate) fn refused_every_attempt(&self) -> bool {
        self.refused_attempts >= READ_ATTEMPTS
            && self.health.cannot_complete == 0
            && self.health.deadline_exhausted == 0
            && !self.invalid_element
            && !self.api_disabled
            && !self.count_changed
            && !self.cursor_stalled
    }
}
