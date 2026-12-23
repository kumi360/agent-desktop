use super::*;
use crate::refs::refs_test_support::HomeGuard;

#[test]
fn the_ambient_cursor_is_on_and_purple_by_default() {
    let _guard = HomeGuard::new();
    let config = ambient_config();
    assert!(config.is_enabled());
    assert!(ambient_active());
    let json = serde_json::to_value(&config).unwrap();
    assert_eq!(json["style"]["accent"], "#9B5CFF");
}

#[test]
fn off_values_are_recognised_case_insensitively() {
    for value in ["off", "OFF", " 0 ", "false", "No", "none", "disabled"] {
        assert!(env_value_is_off(value), "{value}");
    }
    for value in ["on", "1", "", "purple"] {
        assert!(!env_value_is_off(value), "{value}");
    }
}

#[test]
fn a_saved_disable_turns_the_ambient_cursor_off_and_enable_restores_it() {
    let _guard = HomeGuard::new();
    save_ambient_config(&CursorOverlayConfig::default()).unwrap();
    assert!(ambient_config().is_disabled());
    assert!(!ambient_active());
    let labelled = CursorOverlayConfig::enabled(Some("Nimbus".into()), 6).unwrap();
    save_ambient_config(&labelled).unwrap();
    assert!(ambient_config().is_enabled());
    assert_eq!(ambient_config().label(), None);
    assert!(ambient_active());
}

#[test]
fn the_ambient_id_is_a_valid_session_key_that_generated_ids_never_take() {
    crate::context::validate_session_id(AMBIENT_CURSOR_ID).unwrap();
    assert!(!crate::session::new_session_id().starts_with('_'));
}

fn write_preference(home: &HomeGuard, json: &serde_json::Value) {
    let root = crate::session::agent_desktop_dir().unwrap();
    assert!(root.starts_with(home.path()), "never the real home");
    crate::session::make_state_root_private(&root).unwrap();
    crate::refs::write_private_file(
        &root.join(PREFERENCE_FILE),
        &serde_json::to_vec(json).unwrap(),
    )
    .unwrap();
}

/// What an older version saved for `cursor-overlay enable --label` without a
/// session: the look is the user's, the text was one task's.
#[test]
fn a_label_saved_by_an_older_version_is_ignored_and_its_look_still_applies() {
    let home = HomeGuard::new();
    write_preference(
        &home,
        &serde_json::json!({
            "enabled": true,
            "label": "Inspect audio",
            "max_words": 9,
            "style": { "accent": "#112233", "size": 2.5, "look": "arrow" },
        }),
    );

    let config = ambient_config();

    assert_eq!(config.label(), None);
    assert!(config.is_enabled());
    assert!(ambient_active());
    assert_eq!(config.max_words(), 9);
    let json = serde_json::to_value(&config).unwrap();
    assert!(json.get("label").is_none(), "{json}");
    assert_eq!(json["style"]["accent"], "#112233");
    assert_eq!(json["style"]["size"], 2.5);
}

#[test]
fn a_step_without_its_own_narration_draws_no_stale_caption() {
    let home = HomeGuard::new();
    write_preference(
        &home,
        &serde_json::json!({ "enabled": true, "label": "Inspect audio" }),
    );
    let context = crate::CommandContext::new(None, None, false).unwrap();
    let drawn = |narration| {
        crate::cursor_overlay::CursorOverlayInstruction::new(
            crate::Point { x: 1.0, y: 1.0 },
            context.cursor_overlay(),
            false,
        )
        .unwrap()
        .with_narration(narration)
        .label()
        .map(str::to_owned)
    };
    assert_eq!(drawn(None), None);
    assert_eq!(drawn(Some("  ")), None);
    assert_eq!(
        drawn(Some("Clicking Bold")).as_deref(),
        Some("Clicking Bold")
    );
}

/// A label no longer makes the whole preference unusable. Falling back to the
/// default would turn a cursor the user had switched off back on.
#[test]
fn a_label_that_is_not_allowed_never_costs_the_rest_of_the_preference() {
    let long = "word ".repeat(120);
    for enabled in [true, false] {
        for label in ["Inspect audio", long.as_str(), "", "\u{7}"] {
            let home = HomeGuard::new();
            write_preference(
                &home,
                &serde_json::json!({
                    "enabled": enabled,
                    "label": label,
                    "style": { "accent": "#112233", "size": 2.5, "look": "arrow" },
                }),
            );

            let config = ambient_config();

            assert_eq!(config.is_enabled(), enabled, "{label:?}");
            assert_eq!(ambient_active(), enabled, "{label:?}");
            assert_eq!(config.label(), None, "{label:?}");
            let json = serde_json::to_value(&config).unwrap();
            assert_eq!(json["style"]["accent"], "#112233", "{label:?}");
            assert_eq!(json["style"]["size"], 2.5, "{label:?}");
        }
    }
}
