use agent_desktop_core::AdapterError;

pub(crate) fn headed_requirement(
    request: &agent_desktop_core::ActionRequest,
    classify: impl FnOnce() -> Result<bool, AdapterError>,
) -> Result<agent_desktop_core::HeadedRequirement, AdapterError> {
    use agent_desktop_core::{Action, HeadedRequirement};
    if request.policy.is_headed()
        && matches!(
            request.action,
            Action::Click | Action::RightClick | Action::DoubleClick | Action::TripleClick
        )
        && classify()?
    {
        return Ok(if matches!(request.action, Action::Click) {
            HeadedRequirement::FocusedApplication
        } else {
            HeadedRequirement::FocusedApplicationAndCursor
        });
    }
    Ok(request.headed_requirement())
}

/// Prepares a menu item of a background app for its press and keeps the app
/// active for as long as the returned guard lives. Pressing a greyed out item
/// reports success and does nothing, so one that stays disabled is refused.
/// Nothing is pressed here, so every failure is safe to retry.
#[cfg(target_os = "macos")]
pub(crate) fn ready_menu_item(
    element: &crate::tree::AXElement,
    deadline: agent_desktop_core::Deadline,
) -> Result<Option<crate::system::background_activation::BackgroundActivation>, AdapterError> {
    try_ready_menu_item(element, deadline).map_err(|error| {
        error.with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
    })
}

#[cfg(target_os = "macos")]
fn try_ready_menu_item(
    element: &crate::tree::AXElement,
    deadline: agent_desktop_core::Deadline,
) -> Result<Option<crate::system::background_activation::BackgroundActivation>, AdapterError> {
    let end = crate::tree::locator_deadline::from_operation(deadline)?;
    if crate::tree::surface_read::string(element, "AXRole", end)?.as_deref() != Some("AXMenuItem") {
        return Ok(None);
    }
    let Some(identity) = crate::tree::native_menu::owning_process(element, deadline)? else {
        return Ok(None);
    };
    let activation =
        crate::system::background_activation::BackgroundActivation::begin(identity, deadline)?;
    let mut answered = false;
    let enabled = crate::system::background_activation::menus_refreshed(deadline, || {
        answered = false;
        let enabled = crate::tree::surface_read::boolean(element, "AXEnabled", end)?;
        answered = true;
        Ok(enabled != Some(false))
    })?;
    match (enabled, answered) {
        (true, _) => Ok(activation),
        (false, true) => Err(stayed_disabled()),
        (false, false) => Err(stayed_silent()),
    }
}

#[cfg(target_os = "macos")]
fn stayed_silent() -> AdapterError {
    AdapterError::timeout(
        "The app did not answer in time to say whether the menu item is available, so nothing was pressed",
    )
    .with_suggestion("The app is busy. Try again once it responds.")
    .with_details(serde_json::json!({ "kind": "menu_item_unanswered" }))
    .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

#[cfg(target_os = "macos")]
fn stayed_disabled() -> AdapterError {
    AdapterError::new(
        agent_desktop_core::ErrorCode::ActionFailed,
        "The menu item stayed disabled (greyed out), so nothing was pressed",
    )
    .with_suggestion(
        "It is not available yet. Do what the app needs first, such as selecting or copying something, then take a fresh snapshot and try again.",
    )
    .with_details(serde_json::json!({ "kind": "menu_item_disabled" }))
    .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

#[cfg(test)]
#[path = "native_menu_tests.rs"]
mod tests;
