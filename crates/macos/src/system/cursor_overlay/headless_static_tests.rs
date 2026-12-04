#[test]
fn physical_boundaries_are_locked_before_delivery() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for path in [
        "input/keyboard/keyboard_event.rs",
        "input/mouse/mod.rs",
        "input/mouse/mouse_move.rs",
        "input/mouse/mouse_scroll.rs",
        "system/focus.rs",
        "system/window/window_ops.rs",
    ] {
        let source = std::fs::read_to_string(root.join(path)).unwrap();
        assert!(
            source.contains("require_unlocked_input"),
            "unguarded physical boundary: {path}"
        );
    }
}

#[test]
fn headless_paths_have_zero_unguarded_event_post_sites() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let allowed = [
        "input/keyboard/keyboard_event.rs",
        "input/mouse/mod.rs",
        "input/mouse/mouse_move.rs",
        "input/mouse/mouse_scroll.rs",
        "input/mouse/mouse_drag.rs",
    ];
    let mut pending = vec![root.clone()];
    let mut unguarded = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
            if name.ends_with("tests.rs") {
                continue;
            }
            if !matches!(path.extension().and_then(|s| s.to_str()), Some("rs" | "m")) {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let posts = source.contains(".post(")
                || source.contains(".post_to_pid(")
                || source.contains("CGEventPost(")
                || source.contains("CGEventPostToPid(");
            let guarded = allowed.contains(&name)
                && source.contains("InteractionPolicy::require_unlocked_input()?");
            if posts && !guarded {
                unguarded.push(name.to_string());
            }
        }
    }
    assert!(
        unguarded.is_empty(),
        "unguarded CGEventPost sites: {unguarded:?}"
    );
}
