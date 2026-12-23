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
