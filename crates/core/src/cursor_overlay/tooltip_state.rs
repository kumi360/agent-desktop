use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorTooltipState {
    Starting,
    Moving,
    Clicking,
    Typing,
    Reading,
    WaitingPermission,
    Done,
    Failed,
    Stopped,
}
