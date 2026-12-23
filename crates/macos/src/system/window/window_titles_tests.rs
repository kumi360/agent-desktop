use super::*;
use rustc_hash::FxHashMap;

fn window(id: &str, pid: u32, title: &str) -> WindowInfo {
    WindowInfo {
        id: id.into(),
        title: title.into(),
        app: "Example".into(),
        pid: agent_desktop_core::ProcessId::new(pid),
        process_instance: Some("instance".into()),
        bounds: None,
        state: agent_desktop_core::WindowState {
            accessible: true,
            ..Default::default()
        },
    }
}

fn titles(entries: &[(i64, &str)]) -> FxHashMap<i64, String> {
    entries
        .iter()
        .map(|(id, title)| (*id, (*title).to_owned()))
        .collect()
}

fn named(windows: &[WindowInfo]) -> Vec<&str> {
    windows.iter().map(|window| window.title.as_str()).collect()
}

#[test]
fn windows_named_after_their_app_get_their_own_titles_from_one_read() {
    let mut windows = [window("w-7", 42, "Example"), window("w-8", 42, "Example")];
    let mut reads = Vec::new();
    name_untitled_with(&mut windows, |pid| {
        reads.push(pid);
        titles(&[(7, "Budget"), (8, "Letter")])
    });
    assert_eq!(named(&windows), ["Budget", "Letter"]);
    assert_eq!(reads, [42]);
}

#[test]
fn a_window_with_a_real_title_is_not_read_or_changed() {
    let mut windows = [window("w-7", 42, "Budget")];
    name_untitled_with(&mut windows, |_| panic!("no read is needed"));
    assert_eq!(named(&windows), ["Budget"]);
}

#[test]
fn a_real_title_survives_beside_an_untitled_window_of_the_same_app() {
    let mut windows = [window("w-7", 42, "Budget"), window("w-8", 42, "Example")];
    name_untitled_with(&mut windows, |_| titles(&[(7, "Other"), (8, "Letter")]));
    assert_eq!(named(&windows), ["Budget", "Letter"]);
}

#[test]
fn a_window_accessibility_does_not_expose_is_left_alone() {
    let mut windows = [window("w-7", 42, "Example")];
    windows[0].state.accessible = false;
    name_untitled_with(&mut windows, |_| panic!("no read is needed"));
    assert_eq!(named(&windows), ["Example"]);
}

#[test]
fn an_app_that_answers_nothing_is_asked_once_and_keeps_its_fallback() {
    let mut windows = [window("w-7", 42, "Example"), window("w-8", 42, "Example")];
    let mut reads = 0;
    name_untitled_with(&mut windows, |_| {
        reads += 1;
        FxHashMap::default()
    });
    assert_eq!(named(&windows), ["Example", "Example"]);
    assert_eq!(reads, 1);
}

#[test]
fn a_silent_app_does_not_cost_another_app_its_title() {
    let mut windows = [window("w-7", 42, "Example"), window("w-8", 43, "Example")];
    name_untitled_with(&mut windows, |pid| match pid {
        43 => titles(&[(7, "Wrong app"), (8, "Letter")]),
        _ => FxHashMap::default(),
    });
    assert_eq!(named(&windows), ["Example", "Letter"]);
}

#[test]
fn an_unreadable_window_id_keeps_the_fallback() {
    let mut windows = [window("7", 42, "Example")];
    name_untitled_with(&mut windows, |_| titles(&[(7, "Budget")]));
    assert_eq!(named(&windows), ["Example"]);
}

#[test]
fn an_expired_deadline_keeps_every_fallback_and_returns() {
    let started = Instant::now();
    let mut windows = [window("w-7", std::process::id(), "Example")];
    name_untitled(&mut windows, started);
    assert_eq!(named(&windows), ["Example"]);
    assert!(started.elapsed() < Duration::from_secs(5));
}
