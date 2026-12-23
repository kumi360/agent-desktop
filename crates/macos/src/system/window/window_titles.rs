//! Window titles for a caller macOS will not give them to. CoreGraphics leaves
//! every title out without Screen Recording permission, which makes the windows
//! of one app indistinguishable in a list. Accessibility, which the tool needs
//! anyway, reports the same titles.

use agent_desktop_core::WindowInfo;
use std::time::{Duration, Instant};

const PROCESS_BUDGET: Duration = Duration::from_millis(50);

/// Fills in the title of each window still named after its app. The title is
/// descriptive, so an app that does not answer in time keeps the fallback.
pub(crate) fn name_untitled(windows: &mut [WindowInfo], deadline: Instant) {
    name_untitled_with(windows, |pid| {
        let budget = Instant::now()
            .checked_add(PROCESS_BUDGET)
            .map_or(deadline, |probe| probe.min(deadline));
        crate::system::window::window_ax_state::titles_until(pid, budget)
    });
}

fn name_untitled_with(
    windows: &mut [WindowInfo],
    mut read: impl FnMut(i32) -> rustc_hash::FxHashMap<i64, String>,
) {
    let mut titles = rustc_hash::FxHashMap::default();
    for window in windows
        .iter_mut()
        .filter(|window| window.title == window.app && window.state.accessible)
    {
        let Ok(pid) = crate::system::process::process_identity::to_pid_t(window.pid) else {
            continue;
        };
        let known = titles.entry(pid).or_insert_with(|| read(pid));
        if let Some(title) = crate::system::window::window_resolve::parse_window_number(&window.id)
            .and_then(|id| known.get(&id))
        {
            window.title.clone_from(title);
        }
    }
}

#[cfg(test)]
#[path = "window_titles_tests.rs"]
mod tests;
