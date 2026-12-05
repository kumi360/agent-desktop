use agent_desktop_core::{
    CursorOverlayStyle, Point, Rect,
    cursor_overlay::{
        CursorTooltip, CursorTooltipState, compute_tooltip_placement, parse_board_seal_path,
        place_tooltip_clear_of_controls,
    },
};

#[test]
fn brass_defaults() {
    assert_eq!(
        CursorOverlayStyle::default().accent_rgb(),
        [1.0, 181.0 / 255.0, 71.0 / 255.0]
    );
    let alias: agent_desktop_core::CursorLook = serde_json::from_str("\"brass\"").unwrap();
    assert_eq!(alias, agent_desktop_core::CursorLook::Codex);
}

#[test]
fn tooltip_secure_and_all_states() {
    for state in [
        CursorTooltipState::Starting,
        CursorTooltipState::Moving,
        CursorTooltipState::Clicking,
        CursorTooltipState::Typing,
        CursorTooltipState::Reading,
        CursorTooltipState::WaitingPermission,
        CursorTooltipState::Done,
        CursorTooltipState::Failed,
        CursorTooltipState::Stopped,
    ] {
        let tip = CursorTooltip::for_action(
            "iris",
            state,
            "Safari",
            Some("@s1:e9"),
            Some("secret"),
            true,
        );
        assert!(!tip.action.is_empty());
        assert!(!tip.action.contains("@s1"));
        assert_eq!(tip.detail, None);
        assert_eq!(tip.step_text(), None);
        if state == CursorTooltipState::Typing {
            assert_eq!(tip.action, "Typing a password in Safari");
        }
    }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

#[test]
fn tooltip_placement_two_thousand_seeds() {
    let visible = Rect {
        x: 0.0,
        y: 0.0,
        width: 1200.0,
        height: 900.0,
    };
    let mut seed = 82_u64;
    for _ in 0..2000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let tip = Point {
            x: (seed % 1200) as f64,
            y: ((seed >> 20) % 900) as f64,
        };
        let target = Rect {
            x: tip.x - 30.0,
            y: tip.y - 20.0,
            width: 60.0,
            height: 40.0,
        };
        let mut placed = Vec::new();
        for _ in 0..(2 + seed % 4) {
            let r =
                compute_tooltip_placement(&tip, (264.0, 72.0), &visible, Some(&target), &placed);
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.x + r.width <= 1200.0 && r.y + r.height <= 900.0,
                "{r:?}"
            );
            assert!(!overlaps(&r, &target));
            assert!(
                !(tip.x >= r.x
                    && tip.x <= r.x + r.width
                    && tip.y >= r.y
                    && tip.y <= r.y + r.height)
            );
            assert!(placed.iter().all(|p| !overlaps(&r, p)));
            placed.push(r);
        }
    }
}

#[test]
fn private_repository_metadata() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("Cargo.toml"), root.join("npm/package.json")];
    for e in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        let p = e.path().join("Cargo.toml");
        if p.exists() {
            files.push(p);
        }
    }
    for p in files {
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("kumi360/agent-desktop"), "{}", p.display());
        assert!(!text.contains(&["vercel", "labs"].join("-")));
    }
}

#[test]
fn tooltip_spec_examples() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };
    let tip = Point { x: 100.0, y: 100.0 };
    let r = compute_tooltip_placement(&tip, (264.0, 58.0), &screen, None, &[]);
    assert_eq!((r.x, r.y), (114.0, 122.0));
    let target = Rect {
        x: 100.0,
        y: 120.0,
        width: 100.0,
        height: 50.0,
    };
    let r = compute_tooltip_placement(&tip, (264.0, 58.0), &screen, Some(&target), &[]);
    assert_eq!(r.y, 178.0);
    let tip = Point { x: 990.0, y: 100.0 };
    let r = compute_tooltip_placement(&tip, (264.0, 58.0), &screen, None, &[]);
    assert_eq!(r.x + r.width, 982.0);
    let tip = Point { x: 100.0, y: 790.0 };
    let r = compute_tooltip_placement(&tip, (264.0, 58.0), &screen, None, &[]);
    assert_eq!(r.y + r.height, 782.0);
    assert_eq!(
        agent_desktop_core::cursor_overlay::truncate_words(
            "one two three four five six seven eight",
            16
        ),
        "one two three…"
    );
}

#[test]
fn bottom_flip_anchors_the_bottom_for_every_height() {
    let visible = Rect {
        x: 0.0,
        y: 0.0,
        width: 1200.0,
        height: 900.0,
    };
    let tip = Point { x: 400.0, y: 870.0 };
    let target = Rect {
        x: 380.0,
        y: 850.0,
        width: 50.0,
        height: 30.0,
    };
    for height in [28.0, 62.0, 79.0, 80.0, 97.0, 180.0] {
        let open = compute_tooltip_placement(&tip, (264.0, height), &visible, None, &[]);
        assert_eq!(open.y + open.height, tip.y - 8.0);
        let r = compute_tooltip_placement(&tip, (264.0, height), &visible, Some(&target), &[]);
        assert!(
            r.y + r.height <= target.y - height + 0.01,
            "chip covers the row above the control: {r:?} height {height}"
        );
        assert!(!overlaps(&r, &target), "{r:?}");
        assert!(r.y >= 0.0 && r.x + r.width <= 1200.0 && r.y + r.height <= 900.0);
    }
}

#[test]
fn tooltip_misses_the_control_under_the_cursor_target() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1440.0,
    };
    let chip_size = (264.0, 62.0);
    let search = Rect {
        x: 240.0,
        y: 36.0,
        width: 520.0,
        height: 36.0,
    };
    let typing = Point {
        x: search.x + 36.0,
        y: search.y + 18.0,
    };
    let done = Rect {
        x: typing.x + 20.0,
        y: search.y + search.height + 4.0,
        width: 180.0,
        height: 28.0,
    };
    let chip = place_tooltip_clear_of_controls(&typing, chip_size, &screen, Some(&search), &[]);
    assert!(
        !overlaps(&chip, &search),
        "covers the search field {chip:?}"
    );
    assert!(
        !overlaps(&chip, &done),
        "covers the Done header under the field {chip:?}"
    );

    let assignee = Rect {
        x: 620.0,
        y: 210.0,
        width: 200.0,
        height: 32.0,
    };
    let on_assignee = Point {
        x: assignee.x + 48.0,
        y: assignee.y + 16.0,
    };
    let priority = Rect {
        x: assignee.x,
        y: assignee.y + assignee.height + 6.0,
        width: assignee.width,
        height: 32.0,
    };
    let chip = place_tooltip_clear_of_controls(
        &on_assignee,
        chip_size,
        &screen,
        Some(&assignee),
        &[priority],
    );
    assert!(!overlaps(&chip, &assignee), "covers the picker {chip:?}");
    assert!(
        !overlaps(&chip, &priority),
        "covers the picker under the cursor target {chip:?}"
    );

    let create = Rect {
        x: 980.0,
        y: 460.0,
        width: 128.0,
        height: 32.0,
    };
    let on_create = Point {
        x: create.x + 64.0,
        y: create.y + 16.0,
    };
    let chip = place_tooltip_clear_of_controls(&on_create, chip_size, &screen, Some(&create), &[]);
    assert!(!overlaps(&chip, &create), "covers the button {chip:?}");
}

#[test]
fn typing_chip_misses_priority_value_and_release_picker() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1280.0,
        height: 720.0,
    };
    let caret = Rect {
        x: 860.0,
        y: 188.0,
        width: 2.0,
        height: 18.0,
    };
    let tip = Point {
        x: caret.x,
        y: caret.y + caret.height / 2.0,
    };
    let priority = Rect {
        x: 760.0,
        y: 300.0,
        width: 150.0,
        height: 32.0,
    };
    let release = Rect {
        x: 920.0,
        y: 300.0,
        width: 170.0,
        height: 32.0,
    };
    let cancel = Rect {
        x: 980.0,
        y: 430.0,
        width: 80.0,
        height: 28.0,
    };
    let create = Rect {
        x: 1080.0,
        y: 430.0,
        width: 120.0,
        height: 28.0,
    };
    let chip = place_tooltip_clear_of_controls(&tip, (264.0, 79.0), &screen, Some(&caret), &[]);
    assert!(!overlaps(&chip, &priority), "covers the Priority value {chip:?}");
    assert!(!overlaps(&chip, &release), "covers the Release picker {chip:?}");
    assert!(!overlaps(&chip, &cancel), "covers Cancel {chip:?}");
    assert!(!overlaps(&chip, &create), "covers Create card {chip:?}");
    assert!(!overlaps(&chip, &caret), "covers the caret {chip:?}");
}

#[test]
fn tooltip_misses_the_reply_bubble_it_is_pointing_at() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1440.0,
    };
    let bubble = Rect {
        x: 980.0,
        y: 860.0,
        width: 460.0,
        height: 92.0,
    };
    let tip = Point {
        x: bubble.x + bubble.width - 28.0,
        y: bubble.y + 36.0,
    };
    let chip = compute_tooltip_placement(&tip, (264.0, 62.0), &screen, Some(&bubble), &[]);
    assert!(!overlaps(&chip, &bubble), "{chip:?}");
}

#[test]
fn tooltip_misses_a_wide_control_and_the_row_above_a_bottom_field() {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };
    let title = Rect {
        x: 80.0,
        y: 160.0,
        width: 900.0,
        height: 40.0,
    };
    let tip = Point { x: 120.0, y: 180.0 };
    let chip = compute_tooltip_placement(&tip, (264.0, 62.0), &screen, Some(&title), &[]);
    assert!(!overlaps(&chip, &title), "{chip:?}");
    let composer = Rect {
        x: 40.0,
        y: 820.0,
        width: 700.0,
        height: 44.0,
    };
    let bubble = Rect {
        x: 360.0,
        y: 820.0 - 72.0,
        width: 280.0,
        height: 64.0,
    };
    let typing = Point {
        x: composer.x + composer.width - 24.0,
        y: composer.y + 20.0,
    };
    let over_send =
        compute_tooltip_placement(&typing, (264.0, 62.0), &screen, Some(&composer), &[]);
    assert!(!overlaps(&over_send, &composer), "{over_send:?}");
    assert!(!overlaps(&over_send, &bubble), "{over_send:?}");
}

#[test]
fn locked_policy_two_thousand_seeds() {
    if std::env::var_os("BRASS_POLICY_WORKER").is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "locked_policy_two_thousand_seeds"])
                .env("BRASS_POLICY_WORKER", "1")
                .env("AGENT_DESKTOP_POLICY_LOCK", "headless")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let mut seed = 82_u64;
    for _ in 0..2000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let policy = agent_desktop_core::InteractionPolicy {
            allow_focus_steal: seed & 1 != 0,
            allow_cursor_move: seed & 2 != 0,
        }
        .join(agent_desktop_core::InteractionPolicy::headed());
        assert!(!policy.is_headed());
        assert_eq!(
            agent_desktop_core::InteractionPolicy::require_unlocked_input()
                .unwrap_err()
                .code,
            agent_desktop_core::ErrorCode::PolicyDenied
        );
    }
}

#[test]
fn board_128_seal_path_validation_and_env_plumbing() {
    if std::env::var_os("SEAL_PATH_WORKER").is_none() {
        let valid_ok = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "board_128_seal_path_validation_and_env_plumbing"])
            .env("SEAL_PATH_WORKER", "valid")
            .env("AGENT_DESKTOP_AGENT_ICON", "ash")
            .env("AGENT_DESKTOP_AGENT_SEAL_PATH", "M7 7V17H17V12H12V7H17")
            .status()
            .unwrap()
            .success();
        assert!(valid_ok);
        let invalid_ok = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "board_128_seal_path_validation_and_env_plumbing"])
            .env("SEAL_PATH_WORKER", "invalid")
            .env("AGENT_DESKTOP_AGENT_ICON", "ash")
            .env("AGENT_DESKTOP_AGENT_SEAL_PATH", "M7 7V17H17V12…")
            .status()
            .unwrap()
            .success();
        assert!(invalid_ok);
        return;
    }

    assert_eq!(
        parse_board_seal_path("M7 7V17H17V12H12V7H17"),
        Some(vec![
            (7, 7),
            (7, 17),
            (17, 17),
            (17, 12),
            (12, 12),
            (12, 7),
            (17, 7),
        ])
    );
    for bad in [
        "",
        "M7 7",
        "M7 7H12V12",
        "M7 7H7V12H17",
        "M7 7H18V12H17",
        "m7 7v17h17v12",
        "M7 7V17H17V12Z",
        "M7 7L17 17H12V7",
        "M7 7H12V12H7V7",
        "M7 7V17H17V12…",
        "M7 7—12",
        "M7 7\u{00A0}H12V12H17",
        "M7 7H17H12V17",
        "M7 7H12H17V12",
        "M7 7V17H17V12\0junk",
    ] {
        assert_eq!(parse_board_seal_path(bad), None, "must reject {bad:?}");
    }

    let tip = CursorTooltip::from_env("agent-ash", CursorTooltipState::Clicking);
    if std::env::var("SEAL_PATH_WORKER").as_deref() == Ok("valid") {
        assert_eq!(tip.seal_path.as_deref(), Some("M7 7V17H17V12H12V7H17"));
        let json = serde_json::to_string(&tip).unwrap();
        assert!(json.contains("\"seal_path\":\"M7 7V17H17V12H12V7H17\""));
    } else {
        assert_eq!(tip.seal_path, None);
        let json = serde_json::to_string(&tip).unwrap();
        assert!(!json.contains("seal_path"));
    }
}
