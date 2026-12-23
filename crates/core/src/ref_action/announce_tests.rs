use super::narration;
use crate::{Action, Direction, RefEntry};

fn entry(name: Option<&str>, app: Option<&str>) -> RefEntry {
    let mut entry = crate::adapter::minimal_ref_entry("button", name);
    entry.source.source_app = app.map(str::to_owned);
    entry
}

#[test]
fn every_step_says_its_verb_and_target_before_it_acts() {
    let bold = entry(Some("Bold"), Some("TextEdit"));
    assert_eq!(narration(&bold, &Action::Click), "Clicking Bold");
    assert_eq!(
        narration(&bold, &Action::DoubleClick),
        "Double-clicking Bold"
    );
    assert_eq!(narration(&bold, &Action::Check), "Turning on Bold");
    assert_eq!(
        narration(&bold, &Action::Scroll(Direction::Down, 3)),
        "Scrolling Bold down"
    );
}

#[test]
fn typing_names_the_field_or_falls_back_to_the_app() {
    let mut field = crate::adapter::minimal_ref_entry("textarea", None);
    field.source.source_app = Some("TextEdit".into());
    assert_eq!(
        narration(&field, &Action::TypeText("hi".into())),
        "Typing into TextEdit"
    );
    let bare = crate::adapter::minimal_ref_entry("group", None);
    assert_eq!(narration(&bare, &Action::TypeText("hi".into())), "Typing");
    assert_eq!(narration(&bare, &Action::Click), "Clicking");
}

#[test]
fn an_unnamed_control_is_described_by_its_kind_not_only_the_app() {
    let mut title = crate::adapter::minimal_ref_entry("menubutton", None);
    title.source.source_app = Some("TextEdit".into());
    assert_eq!(
        narration(&title, &Action::Click),
        "Clicking the menu button in TextEdit"
    );
    let bare = entry(None, None);
    assert_eq!(narration(&bare, &Action::Click), "Clicking the button");
}

#[test]
fn names_that_differ_only_at_the_end_keep_the_distinguishing_words() {
    for name in [
        "Show all available graph templates for two dimensions",
        "Show all available graph templates for three dimensions",
    ] {
        let control = entry(Some(name), None);
        assert_eq!(
            narration(&control, &Action::Click),
            format!("Clicking {name}")
        );
        assert_eq!(
            narration(&control, &Action::Select(name.to_owned())),
            format!("Choosing {name}")
        );
    }
}

#[test]
fn long_labels_bound_the_control_name_without_splitting_unicode() {
    let name = "界".repeat(260);
    let label = |text: &str| narration(&entry(Some(text), None), &Action::Click);
    assert_eq!(label(&name), format!("Clicking {name}"));
    assert_eq!(label(&format!("{name}字")), format!("Clicking {name}…"));
}

#[test]
fn field_narration_never_echoes_the_value_being_entered() {
    let field = crate::adapter::minimal_ref_entry("textarea", Some("Notes"));
    let text = "first line\nsecond line";
    assert_eq!(
        narration(&field, &Action::TypeText(text.into())),
        "Typing into Notes"
    );
    assert_eq!(
        narration(&field, &Action::SetValue(text.into())),
        "Typing into Notes"
    );
}

fn control(role: &str, name: Option<&str>, app: Option<&str>) -> RefEntry {
    let mut entry = crate::adapter::minimal_ref_entry(role, name);
    entry.source.source_app = app.map(str::to_owned);
    entry
}

fn set(value: &str) -> Action {
    Action::SetValue(value.into())
}

#[test]
fn entering_a_value_into_a_text_control_reads_as_typing() {
    for role in ["textfield", "textarea", "searchfield", " TextField "] {
        let say = |name, app| narration(&control(role, name, app), &set("draft"));
        assert_eq!(
            say(Some("Save As:"), Some("TextEdit")),
            "Typing into Save As:"
        );
        assert_eq!(say(None, Some("TextEdit")), "Typing into TextEdit");
        assert_eq!(say(Some("  "), Some("TextEdit")), "Typing into TextEdit");
        assert_eq!(say(None, None), "Typing");
    }
}

#[test]
fn setting_any_other_control_still_reads_as_setting() {
    for (role, unnamed) in [
        ("slider", "Setting the slider in Music"),
        ("combobox", "Setting the combo box in Music"),
        ("incrementor", "Setting an item in Music"),
    ] {
        let named = control(role, Some("Volume"), Some("Music"));
        assert_eq!(narration(&named, &set("7")), "Setting Volume");
        let bare = control(role, None, Some("Music"));
        assert_eq!(narration(&bare, &set("7")), unnamed);
    }
}

#[test]
fn the_entered_value_is_in_no_label_whatever_the_control() {
    let value = "correct horse";
    for role in [
        "textfield",
        "textarea",
        "searchfield",
        "combobox",
        "slider",
        "group",
    ] {
        for name in [None, Some("Password")] {
            for app in [None, Some("Notes")] {
                let entry = control(role, name, app);
                for action in [set(value), Action::TypeText(value.into())] {
                    let label = narration(&entry, &action);
                    assert!(!label.contains("horse"), "{role}: {label}");
                    assert!(!label.is_empty());
                }
            }
        }
    }
}

#[test]
fn an_unnamed_control_never_reads_as_the_whole_app() {
    let steps = [
        (Action::Click, "Clicking"),
        (Action::DoubleClick, "Double-clicking"),
        (Action::RightClick, "Right-clicking"),
        (Action::Clear, "Clearing"),
        (Action::SetFocus, "Focusing"),
        (Action::Toggle, "Switching"),
        (Action::Check, "Turning on"),
        (Action::Uncheck, "Turning off"),
        (Action::ScrollTo, "Scrolling to"),
        (Action::Hover, "Pointing at"),
    ];
    for (action, verb) in &steps {
        for (role, kind) in [
            ("textfield", "the text field"),
            ("textarea", "the text field"),
            ("searchfield", "the search field"),
            ("button", "the button"),
        ] {
            let in_app = control(role, None, Some("TextEdit"));
            assert_eq!(
                narration(&in_app, action),
                format!("{verb} {kind} in TextEdit")
            );
            let bare = control(role, None, None);
            assert_eq!(narration(&bare, action), format!("{verb} {kind}"));
        }
        for role in ["group", "scrollarea", "unknown", ""] {
            let in_app = control(role, None, Some("TextEdit"));
            assert_eq!(
                narration(&in_app, action),
                format!("{verb} an item in TextEdit")
            );
            let bare = control(role, None, Some(" "));
            assert_eq!(narration(&bare, action), *verb);
        }
    }
}

#[test]
fn steps_that_happen_inside_an_unnamed_control_say_where() {
    let area = control("textarea", None, Some("TextEdit"));
    assert_eq!(
        narration(&area, &Action::TripleClick),
        "Selecting the line in TextEdit"
    );
    let bare = control("group", None, None);
    assert_eq!(narration(&bare, &Action::TripleClick), "Selecting the line");
}

#[test]
fn scrolling_an_unnamed_area_does_not_read_as_scrolling_the_whole_app() {
    for (direction, way) in [
        (Direction::Up, "up"),
        (Direction::Down, "down"),
        (Direction::Left, "left"),
        (Direction::Right, "right"),
    ] {
        let action = Action::Scroll(direction, 3);
        let say = |role, name, app| narration(&control(role, name, app), &action);
        for role in ["scrollarea", "textarea", "group"] {
            for name in [None, Some("  ")] {
                assert_eq!(
                    say(role, name, Some("TextEdit")),
                    format!("Scrolling {way} in TextEdit")
                );
                assert_eq!(say(role, name, None), format!("Scrolling {way}"));
                assert_eq!(say(role, name, Some(" ")), format!("Scrolling {way}"));
            }
            assert_eq!(
                say(role, Some("Bold"), Some("TextEdit")),
                format!("Scrolling Bold {way}")
            );
        }
    }
}
