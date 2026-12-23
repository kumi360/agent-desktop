use agent_desktop_core::{AdapterError, Deadline, Direction, ErrorCode, Rect};

use crate::tree::AXElement;

const MAX_SCROLL_CHILDREN: usize = 128;

/// AppKit lets content overlap the border of its scroll area by a point.
const BORDER_OVERLAP: f64 = 2.0;

pub(crate) fn element(
    source: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Option<AXElement>, AdapterError> {
    prepare(source, deadline)?;
    let result =
        crate::tree::properties::attributes::copy_element_attr_result(source, attribute, deadline);
    deadline.ensure_remaining()?;
    result.map_err(|error| read_error(attribute, error))
}

pub(crate) fn elements(
    element: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Vec<AXElement>, AdapterError> {
    prepare(element, deadline)?;
    let result = crate::tree::properties::attributes::copy_ax_array_prefix_result(
        element,
        attribute,
        MAX_SCROLL_CHILDREN,
        deadline,
    );
    deadline.ensure_remaining()?;
    let children = result
        .map(|children| children.unwrap_or_default())
        .map_err(|error| read_error(attribute, error))?;
    if children.len() == MAX_SCROLL_CHILDREN {
        return Err(AdapterError::new(
            ErrorCode::AppUnresponsive,
            "Scroll sub-element lookup reached its bounded child limit",
        )
        .with_details(serde_json::json!({ "complete": false })));
    }
    Ok(children)
}

/// Whether everything the scroll area holds already ends inside it on the side
/// `direction` would reveal. Anything unreadable answers `false`.
pub(crate) fn content_ends_here(
    area: &AXElement,
    direction: &Direction,
    deadline: Deadline,
) -> bool {
    let read = || -> Result<Option<bool>, AdapterError> {
        let instant = crate::tree::locator_deadline::from_operation(deadline)?;
        let bounds =
            |element| crate::tree::element_bounds::read_bounds_with_deadline(element, instant);
        let Some(viewport) = bounds(area)? else {
            return Ok(None);
        };
        let contents = elements(area, "AXContents", deadline)?;
        for content in &contents {
            let Some(content) = bounds(content)? else {
                return Ok(None);
            };
            if !ends_inside(viewport, content, direction) {
                return Ok(Some(false));
            }
        }
        Ok(Some(!contents.is_empty()))
    };
    matches!(read(), Ok(Some(true)))
}

fn ends_inside(viewport: Rect, content: Rect, direction: &Direction) -> bool {
    let beyond = match direction {
        Direction::Down => content.y + content.height - (viewport.y + viewport.height),
        Direction::Up => viewport.y - content.y,
        Direction::Right => content.x + content.width - (viewport.x + viewport.width),
        Direction::Left => viewport.x - content.x,
    };
    beyond <= BORDER_OVERLAP
}

pub(crate) fn string(
    element: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Option<String>, AdapterError> {
    prepare(element, deadline)?;
    let result =
        crate::tree::properties::attributes::copy_string_attr_result(element, attribute, deadline);
    deadline.ensure_remaining()?;
    result.map_err(|error| read_error(attribute, error))
}

pub(crate) fn boolean(
    element: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Option<bool>, AdapterError> {
    prepare(element, deadline)?;
    let result =
        crate::tree::properties::attributes::copy_bool_attr_result(element, attribute, deadline);
    deadline.ensure_remaining()?;
    result.map_err(|error| read_error(attribute, error))
}

pub(crate) fn number(
    element: &AXElement,
    attribute: &str,
    deadline: Deadline,
) -> Result<Option<f64>, AdapterError> {
    use accessibility_sys::kAXErrorSuccess;
    use core_foundation::{base::TCFType, number::CFNumber, string::CFString};

    prepare(element, deadline)?;
    let attribute = CFString::new(attribute);
    let (error, value) = crate::tree::properties::ax_ipc::copy_attribute_value(
        element,
        attribute.as_concrete_TypeRef(),
        deadline,
    );
    deadline.ensure_remaining()?;
    if error != kAXErrorSuccess {
        return if error == accessibility_sys::kAXErrorNoValue
            || error == accessibility_sys::kAXErrorAttributeUnsupported
        {
            Ok(None)
        } else {
            Err(read_error("AXValue", error))
        };
    }
    if value.is_null() {
        return Ok(None);
    }
    let value = unsafe { core_foundation::base::CFType::wrap_under_create_rule(value) };
    Ok(value
        .downcast::<CFNumber>()
        .and_then(|number| number.to_f64()))
}

fn prepare(element: &AXElement, deadline: Deadline) -> Result<(), AdapterError> {
    crate::tree::properties::attributes::set_messaging_timeout(element, deadline)
}

fn read_error(attribute: &str, error: i32) -> AdapterError {
    AdapterError::new(
        if error == accessibility_sys::kAXErrorCannotComplete {
            ErrorCode::Timeout
        } else if error == accessibility_sys::kAXErrorAPIDisabled {
            ErrorCode::PermDenied
        } else if error == accessibility_sys::kAXErrorInvalidUIElement {
            ErrorCode::StaleRef
        } else {
            ErrorCode::ActionFailed
        },
        format!("Accessibility read failed for {attribute} during scroll"),
    )
    .with_details(serde_json::json!({ "attribute": attribute, "ax_error": error }))
}

#[cfg(test)]
#[path = "scroll_read_tests.rs"]
mod tests;
