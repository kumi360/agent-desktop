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
    viewport_and_contents(area, deadline).is_some_and(|(viewport, contents)| {
        contents
            .into_iter()
            .all(|content| ends_inside(viewport, content, direction))
    })
}

/// The share of the scroll bar's range that moves the content by half of what
/// is visible, or `None` when the geometry is unknown or everything fits.
pub(crate) fn half_page(
    area: &AXElement,
    direction: &Direction,
    deadline: Deadline,
) -> Option<f64> {
    let (viewport, contents) = viewport_and_contents(area, deadline)?;
    let longest = contents
        .into_iter()
        .map(|content| length(content, direction))
        .fold(0.0, f64::max);
    half_page_share(length(viewport, direction), longest)
}

fn half_page_share(viewport: f64, content: f64) -> Option<f64> {
    let hidden = content - viewport;
    (viewport > 0.0 && hidden > 0.0).then(|| viewport / 2.0 / hidden)
}

pub(crate) fn length(bounds: Rect, direction: &Direction) -> f64 {
    match direction {
        Direction::Down | Direction::Up => bounds.height,
        Direction::Right | Direction::Left => bounds.width,
    }
}

/// The bounds of a scroll area and of everything in it, or `None` unless every
/// one of them can be read.
fn viewport_and_contents(area: &AXElement, deadline: Deadline) -> Option<(Rect, Vec<Rect>)> {
    let instant = crate::tree::locator_deadline::from_operation(deadline).ok()?;
    let bounds = |element: &AXElement| {
        crate::tree::element_bounds::read_bounds_with_deadline(element, instant)
            .ok()
            .flatten()
    };
    let viewport = bounds(area)?;
    let contents = elements(area, "AXContents", deadline).ok()?;
    let contents: Vec<Rect> = contents.iter().map(bounds).collect::<Option<_>>()?;
    (!contents.is_empty()).then_some((viewport, contents))
}

/// `bounds` of the scroll area without the header that stays at its top and
/// covers the rows below it. A target inside that header or outside the content,
/// such as a scroll bar, keeps all of `bounds`. Only an app that is too slow to
/// answer is an error.
pub(crate) fn below_header(
    target: &AXElement,
    (area, bounds): (&AXElement, Rect),
    deadline: Deadline,
) -> Result<Rect, AdapterError> {
    let read = || -> Result<Rect, AdapterError> {
        let instant = crate::tree::locator_deadline::from_operation(deadline)?;
        for content in elements(area, "AXContents", deadline)? {
            let Some(header) = element(&content, "AXHeader", deadline)? else {
                continue;
            };
            if let Some(covered) =
                crate::tree::element_bounds::read_bounds_with_deadline(&header, instant)?
                && is_within(target, &content, deadline)?
                && !is_within(target, &header, deadline)?
            {
                return Ok(without_header(bounds, covered));
            }
        }
        Ok(bounds)
    };
    match read() {
        Err(error) if error.code == ErrorCode::Timeout || unanswered(&error) => Err(error),
        visible => Ok(visible.unwrap_or(bounds)),
    }
}

fn unanswered(error: &AdapterError) -> bool {
    error
        .details
        .as_ref()
        .and_then(|details| details["ax_error"].as_i64())
        == Some(i64::from(accessibility_sys::kAXErrorCannotComplete))
}

fn without_header(area: Rect, header: Rect) -> Rect {
    let top = header.y + header.height - BORDER_OVERLAP;
    let bottom = area.y + area.height;
    if header.y > area.y + BORDER_OVERLAP || top <= area.y || top >= bottom {
        return area;
    }
    Rect {
        y: top,
        height: bottom - top,
        ..area
    }
}

fn is_within(
    target: &AXElement,
    container: &AXElement,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    let mut current = Some(target.clone());
    for _ in 0..=5 {
        let Some(candidate) = current else {
            return Ok(false);
        };
        if crate::tree::same_element(&candidate, container) {
            return Ok(true);
        }
        current = element(&candidate, "AXParent", deadline)?;
    }
    Ok(false)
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
