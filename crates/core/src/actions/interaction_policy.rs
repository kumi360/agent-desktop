use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct InteractionPolicy {
    pub allow_focus_steal: bool,
    pub allow_cursor_move: bool,
}

impl InteractionPolicy {
    pub fn headless_locked() -> bool {
        std::env::var("AGENT_DESKTOP_POLICY_LOCK").is_ok_and(|v| v == "headless")
    }

    pub fn require_unlocked_input() -> Result<(), crate::AdapterError> {
        if Self::headless_locked() {
            return Err(crate::AdapterError::new(
                crate::ErrorCode::PolicyDenied,
                "Headless policy lock refuses physical input and focus changes",
            )
            .with_suggestion("Use menu/button AXPress or Accessibility value APIs."));
        }
        Ok(())
    }

    pub fn headless() -> Self {
        Self {
            allow_focus_steal: false,
            allow_cursor_move: false,
        }
    }

    pub fn focus_fallback() -> Self {
        if Self::headless_locked() {
            return Self::headless();
        }
        Self {
            allow_focus_steal: true,
            allow_cursor_move: false,
        }
    }

    pub fn headed() -> Self {
        if Self::headless_locked() {
            return Self::headless();
        }
        Self {
            allow_focus_steal: true,
            allow_cursor_move: true,
        }
    }

    pub fn is_headed(self) -> bool {
        !Self::headless_locked() && self.allow_focus_steal && self.allow_cursor_move
    }

    pub fn join(self, other: InteractionPolicy) -> InteractionPolicy {
        if Self::headless_locked() {
            return Self::headless();
        }
        InteractionPolicy {
            allow_focus_steal: self.allow_focus_steal || other.allow_focus_steal,
            allow_cursor_move: self.allow_cursor_move || other.allow_cursor_move,
        }
    }
}

impl Default for InteractionPolicy {
    fn default() -> Self {
        Self::headless()
    }
}

#[cfg(test)]
#[path = "interaction_policy_tests.rs"]
mod tests;
