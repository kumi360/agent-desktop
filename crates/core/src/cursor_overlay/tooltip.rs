use super::tooltip_state::CursorTooltipState;
use crate::Rect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorTooltip {
    pub agent_id: String,
    pub name: String,
    pub seal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal_path: Option<String>,
    pub state: CursorTooltipState,
    pub action: String,
    pub detail: Option<String>,
    pub card_id: Option<String>,
    pub card_title: Option<String>,
    pub step: Option<u32>,
    pub step_total: Option<u32>,
    pub target_frame: Option<Rect>,
    #[serde(default)]
    pub collapsed: bool,
}

impl CursorTooltip {
    pub fn for_action(
        agent_id: &str,
        state: CursorTooltipState,
        app: &str,
        target: Option<&str>,
        text: Option<&str>,
        secure: bool,
    ) -> Self {
        let target = target
            .filter(|t| !t.contains('@') && !t.contains('[') && !t.contains('#'))
            .unwrap_or("the control");
        let action = match state {
            CursorTooltipState::Starting => "Starting on this Mac".into(),
            CursorTooltipState::Moving => format!("Moving to {target}"),
            CursorTooltipState::Clicking => format!("Clicking {target} in {app}"),
            CursorTooltipState::Typing if secure => format!("Typing a password in {app}"),
            CursorTooltipState::Typing => format!("Typing in {app}"),
            CursorTooltipState::Reading => format!("Reading the {app} window"),
            CursorTooltipState::WaitingPermission => "Waiting for you".into(),
            CursorTooltipState::Done => "Done".into(),
            CursorTooltipState::Failed => format!("Couldn’t use {target}"),
            CursorTooltipState::Stopped => "Stopped by you".into(),
        };
        Self {
            agent_id: agent_id.into(),
            name: agent_id.into(),
            seal: "fallback".into(),
            seal_path: None,
            state,
            action: truncate_words(&action, 64),
            detail: if secure {
                None
            } else {
                text.map(|t| format!("“{}”", truncate_words(t, 64)))
            },
            card_id: None,
            card_title: None,
            step: None,
            step_total: None,
            target_frame: None,
            collapsed: false,
        }
    }

    pub fn from_env(agent_id: &str, state: CursorTooltipState) -> Self {
        let mut tooltip = Self::for_action(agent_id, state, "this Mac", None, None, false);
        tooltip.name = std::env::var("AGENT_DESKTOP_AGENT_NAME")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| agent_id.into());
        tooltip.seal =
            std::env::var("AGENT_DESKTOP_AGENT_ICON").unwrap_or_else(|_| "fallback".into());
        tooltip.seal_path = std::env::var("AGENT_DESKTOP_AGENT_SEAL_PATH")
            .ok()
            .filter(|raw| parse_board_seal_path(raw).is_some());
        tooltip.card_id = std::env::var("AGENT_DESKTOP_CARD_ID").ok();
        tooltip.card_title = std::env::var("AGENT_DESKTOP_CARD_TITLE")
            .ok()
            .map(|t| truncate_words(&t, 48));
        tooltip
    }

    pub fn step_text(&self) -> Option<String> {
        self.step
            .zip(self.step_total)
            .filter(|(s, t)| *t > 0 && s <= t)
            .map(|(s, t)| format!("{s} of {t}"))
    }
}

pub fn truncate_words(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max_chars {
        return normalized;
    }
    let mut out = String::new();
    for word in normalized.split_whitespace() {
        if out.chars().count() + usize::from(!out.is_empty()) + word.chars().count() + 1 > max_chars
        {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.push('…');
    out
}

fn parse_grid_coord(rest: &str) -> Option<(u8, &str)> {
    if let Some(after) = rest.strip_prefix("12") {
        Some((12, after))
    } else if let Some(after) = rest.strip_prefix("17") {
        Some((17, after))
    } else if let Some(after) = rest.strip_prefix('7') {
        Some((7, after))
    } else {
        None
    }
}

/// Strictly validates Board 128 canonical one-stroke seal paths (`M<x> <y>([HV]<n>)+`)
/// on the 3x3 `{7, 12, 17}` grid inside `0 0 24 24` (`3..=8` alternating orthogonal non-zero strokes).
pub fn parse_board_seal_path(raw: &str) -> Option<Vec<(u8, u8)>> {
    if !raw.is_ascii() || !(10..=64).contains(&raw.len()) {
        return None;
    }
    let rest = raw.strip_prefix('M')?;
    let (mut x, rest) = parse_grid_coord(rest)?;
    let rest = rest.strip_prefix(' ')?;
    let (mut y, mut rest) = parse_grid_coord(rest)?;
    let mut points = vec![(x, y)];
    let mut prev_cmd: Option<char> = None;
    while !rest.is_empty() {
        let (cmd, after_cmd) = if let Some(after) = rest.strip_prefix('H') {
            ('H', after)
        } else if let Some(after) = rest.strip_prefix('V') {
            ('V', after)
        } else {
            return None;
        };
        if prev_cmd == Some(cmd) {
            return None;
        }
        let (next, after_num) = parse_grid_coord(after_cmd)?;
        match cmd {
            'H' if next != x => x = next,
            'V' if next != y => y = next,
            _ => return None,
        }
        if points.len() >= 9 || points.contains(&(x, y)) {
            return None;
        }
        points.push((x, y));
        prev_cmd = Some(cmd);
        rest = after_num;
    }
    (points.len() >= 4).then_some(points)
}
