use agent_desktop_core::{
    ActionStep, AdapterError, Deadline, DeliverySemantics, ErrorCode, InteractionPolicy,
    StepMechanism,
};

use crate::tree::AXElement;

pub(crate) fn execute_type(
    element: &AXElement,
    text: &str,
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<ActionStep, AdapterError> {
    if !is_text_target(element, deadline)? {
        return Err(AdapterError::new(
            ErrorCode::ActionNotSupported,
            "Type requires a text field, secure text field, or combo box",
        ));
    }
    if policy.is_headed() {
        crate::actions::physical_keyboard::type_text(element, text, policy, deadline)?;
        return Ok(ActionStep::succeeded("PIDTargetedUnicodeText")
            .with_mechanism(StepMechanism::PhysicalSynthetic)
            .with_verified(false));
    }
    let landed = insert_selected_text(element, text, deadline)?;
    Ok(ActionStep::succeeded(landed)
        .with_mechanism(StepMechanism::SemanticApi)
        .with_verified(true))
}

fn insert_selected_text(
    element: &AXElement,
    text: &str,
    deadline: Deadline,
) -> Result<&'static str, AdapterError> {
    prepare(element, deadline)?;
    let landed = commit_typed_text(
        text,
        |attribute| read_attr(element, attribute, deadline),
        |attribute, value| {
            crate::actions::ax_helpers::set_ax_string_or_err(element, attribute, value, deadline)
        },
    )?;
    if deadline.is_expired() {
        return Err(deadline
            .timeout_error()
            .with_details(serde_json::json!({ "operation": "AXSelectedText" }))
            .with_disposition(DeliverySemantics::delivered_unverified()));
    }
    Ok(landed)
}

fn read_attr(
    element: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Option<String>, AdapterError> {
    if deadline.is_expired() {
        return Err(deadline
            .timeout_error()
            .with_details(serde_json::json!({ "operation": attribute }))
            .with_disposition(DeliverySemantics::delivered_unverified()));
    }
    match crate::tree::properties::attributes::copy_string_attr_result(element, attribute, deadline)
    {
        Ok(value) => Ok(value),
        Err(_) if deadline.is_expired() => Err(deadline
            .timeout_error()
            .with_details(serde_json::json!({ "operation": attribute }))
            .with_disposition(DeliverySemantics::delivered_unverified())),
        Err(_) => Ok(None),
    }
}

fn write_selected_text(
    text: &str,
    write: impl FnOnce(&str, &str) -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    write("AXSelectedText", text)
}

/// What the field should hold after `typed` replaces `selected`. An empty
/// selection is a caret, and without a caret index the fallback appends.
fn inserted(before: &str, selected: &str, typed: &str) -> String {
    if !selected.is_empty()
        && let Some(index) = before.find(selected)
    {
        let mut out = String::with_capacity(before.len() - selected.len() + typed.len());
        out.push_str(&before[..index]);
        out.push_str(typed);
        out.push_str(&before[index + selected.len()..]);
        return out;
    }
    let mut out = String::with_capacity(before.len() + typed.len());
    out.push_str(before);
    out.push_str(typed);
    out
}

/// The typed characters are in the value, and the rest of the value is what
/// was there with the selection removed. A caret can sit in the middle.
fn value_shows_typed(before: &str, selected: &str, typed: &str, after: &str) -> bool {
    if typed.is_empty() {
        return after == before;
    }
    let Some(index) = after.find(typed) else {
        return false;
    };
    let mut rest = String::with_capacity(after.len() - typed.len());
    rest.push_str(&after[..index]);
    rest.push_str(&after[index + typed.len()..]);
    rest == removed(before, selected)
}

fn removed(before: &str, selected: &str) -> String {
    if !selected.is_empty()
        && let Some(index) = before.find(selected)
    {
        let mut rest = String::with_capacity(before.len() - selected.len());
        rest.push_str(&before[..index]);
        rest.push_str(&before[index + selected.len()..]);
        return rest;
    }
    before.to_owned()
}

/// Writes the selection, then reads `AXValue`. A field that ignores
/// `AXSelectedText` gets one `AXValue` write of that same insertion.
/// The returned name is the write that the readback confirmed.
fn commit_typed_text(
    text: &str,
    mut read: impl FnMut(&str) -> Result<Option<String>, AdapterError>,
    mut write: impl FnMut(&str, &str) -> Result<(), AdapterError>,
) -> Result<&'static str, AdapterError> {
    let before = read("AXValue")?;
    let selected = read("AXSelectedText")?.unwrap_or_default();
    write("AXSelectedText", text)?;
    let before_text = before.as_deref().unwrap_or("");
    if let Some(after) = read("AXValue")?
        && value_shows_typed(before_text, &selected, text, &after)
    {
        return Ok("AXSelectedText");
    }
    let Some(before) = before else {
        return Err(unread_type());
    };
    let next = inserted(&before, &selected, text);
    write("AXValue", &next)?;
    if let Some(after) = read("AXValue")?
        && (after == next || value_shows_typed(&before, &selected, text, &after))
    {
        return Ok("AXValue");
    }
    Err(unread_type())
}

fn unread_type() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "Typed text was not in the field after writing it",
    )
    .with_disposition(DeliverySemantics::delivered_unverified())
    .with_details(serde_json::json!({ "operation": "AXSelectedText" }))
}

fn is_text_target(element: &AXElement, deadline: Deadline) -> Result<bool, AdapterError> {
    prepare(element, deadline)?;
    let result =
        crate::tree::properties::attributes::copy_string_attr_result(element, "AXRole", deadline);
    if deadline.is_expired() {
        return Err(deadline.timeout_error());
    }
    let role = result.map_err(|error| {
        AdapterError::new(
            ErrorCode::ActionFailed,
            "Could not read keyboard target role",
        )
        .with_details(serde_json::json!({ "ax_error": error }))
    })?;
    Ok(matches!(
        role.as_deref(),
        Some("AXTextField" | "AXTextArea" | "AXSecureTextField" | "AXComboBox")
    ))
}

fn prepare(element: &AXElement, deadline: Deadline) -> Result<(), AdapterError> {
    crate::tree::properties::attributes::set_messaging_timeout(element, deadline)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn execute_type(
    _element: &crate::tree::AXElement,
    _text: &str,
    _policy: agent_desktop_core::InteractionPolicy,
    _deadline: Deadline,
) -> Result<agent_desktop_core::ActionStep, AdapterError> {
    Err(AdapterError::not_supported("type_text"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    #[test]
    fn type_writes_the_current_selection_instead_of_the_whole_value() {
        let observed = RefCell::new(None);
        super::write_selected_text("inserted", |attribute, value| {
            observed.replace(Some((attribute.to_owned(), value.to_owned())));
            Ok(())
        })
        .unwrap();

        assert_eq!(
            observed.into_inner(),
            Some(("AXSelectedText".into(), "inserted".into()))
        );
    }

    #[test]
    fn headless_type_reads_back_when_selected_text_does_not_stick() {
        let field = RefCell::new(String::new());
        let writes = RefCell::new(Vec::new());
        let landed = super::commit_typed_text(
            "QA Lane B 20261205T2226",
            |attribute| {
                if attribute == "AXValue" {
                    Ok(Some(field.borrow().clone()))
                } else {
                    Ok(Some(String::new()))
                }
            },
            |attribute, value| {
                writes.borrow_mut().push(attribute.to_owned());
                if attribute == "AXValue" {
                    *field.borrow_mut() = value.to_owned();
                }
                Ok(())
            },
        )
        .expect("the field keeps the typed text");

        assert_eq!(landed, "AXValue");
        assert_eq!(field.into_inner(), "QA Lane B 20261205T2226");
        assert_eq!(
            writes.into_inner(),
            vec!["AXSelectedText".to_owned(), "AXValue".to_owned()]
        );
    }

    #[test]
    fn selected_text_that_sticks_is_not_replaced_with_the_whole_value() {
        let field = RefCell::new("ab".to_owned());
        let writes = RefCell::new(Vec::new());
        let landed = super::commit_typed_text(
            "X",
            |attribute| {
                if attribute == "AXValue" {
                    Ok(Some(field.borrow().clone()))
                } else {
                    Ok(Some(String::new()))
                }
            },
            |attribute, value| {
                writes
                    .borrow_mut()
                    .push((attribute.to_owned(), value.to_owned()));
                if attribute == "AXSelectedText" {
                    let mut current = field.borrow().clone();
                    current.insert_str(1, value);
                    *field.borrow_mut() = current;
                }
                Ok(())
            },
        )
        .expect("a real selection insert is enough");

        assert_eq!(landed, "AXSelectedText");
        assert_eq!(field.into_inner(), "aXb");
        assert_eq!(
            writes.into_inner(),
            vec![("AXSelectedText".to_owned(), "X".to_owned())]
        );
    }
}
