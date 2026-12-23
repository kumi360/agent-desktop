use agent_desktop_core::{AdapterError, Deadline, ErrorCode, Rect};

use super::AXElement;

#[cfg(target_os = "macos")]
pub(crate) fn rect_from_parts(
    point: core_graphics::geometry::CGPoint,
    size: core_graphics::geometry::CGSize,
) -> Option<Rect> {
    Rect {
        x: point.x,
        y: point.y,
        width: size.width,
        height: size.height,
    }
    .validate()
    .ok()
}

#[cfg(target_os = "macos")]
pub(crate) fn read_bounds_with_deadline(
    element: &AXElement,
    deadline: std::time::Instant,
) -> Result<Option<Rect>, agent_desktop_core::AdapterError> {
    let point = super::resolve::resolve_ax_read::read_point(element, "AXPosition", deadline)?;
    let size = super::resolve::resolve_ax_read::read_size(element, "AXSize", deadline)?;
    Ok(point
        .zip(size)
        .and_then(|(point, size)| rect_from_parts(point, size)))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn read_bounds_with_deadline(
    _element: &AXElement,
    _deadline: std::time::Instant,
) -> Result<Option<Rect>, agent_desktop_core::AdapterError> {
    Ok(None)
}

pub(crate) fn owning_window_bounds(
    element: &AXElement,
    deadline: Deadline,
) -> Result<Option<Rect>, AdapterError> {
    crate::tree::properties::attributes::set_messaging_timeout(element, deadline)?;
    let window = first_owning_container(|attribute| {
        crate::tree::properties::attributes::copy_element_attr_result(element, attribute, deadline)
    })
    .map_err(|(attribute, error)| read_error(attribute, error))?;
    if deadline.is_expired() {
        return Err(deadline.timeout_error());
    }
    let Some(window) = window else {
        return Ok(None);
    };
    crate::tree::element_bounds::read_bounds_with_deadline(
        &window,
        super::locator_deadline::from_operation(deadline)?,
    )
}

pub(crate) fn clips_descendants(role: &str) -> bool {
    matches!(
        role,
        "AXWindow" | "AXScrollArea" | "AXWebArea" | "AXSheet" | "AXPopover"
    )
}

/// A sheet or popover is drawn in a window of its own, which can be larger than
/// the window it belongs to, so nothing above it in the tree cuts it off.
pub(crate) fn has_own_surface(role: &str) -> bool {
    matches!(role, "AXSheet" | "AXPopover")
}

pub(crate) fn intersect_rects(left: Rect, right: Rect) -> Option<Rect> {
    let x = left.x.max(right.x);
    let y = left.y.max(right.y);
    let width = (left.x + left.width).min(right.x + right.width) - x;
    let height = (left.y + left.height).min(right.y + right.height) - y;
    (width > 0.0 && height > 0.0).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

pub(crate) fn clipped_viewport(
    parent: Option<Rect>,
    role: &str,
    bounds: Option<Rect>,
) -> Option<Rect> {
    if !clips_descendants(role) {
        return parent;
    }
    if has_own_surface(role) {
        return bounds;
    }
    let parent = parent?;
    let bounds = bounds?;
    Some(intersect_rects(parent, bounds).unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    }))
}

/// `inner` cut by `outer`, or `outer` alone while nothing has clipped yet.
fn within(outer: Option<Rect>, inner: Option<Rect>) -> Option<Rect> {
    match inner {
        Some(inner) => clipped_viewport(outer, "AXWindow", Some(inner)),
        None => outer,
    }
}

pub(crate) fn ancestor_viewport(
    element: &AXElement,
    deadline: Deadline,
) -> Result<Option<Rect>, AdapterError> {
    let window = owning_window_bounds(element, deadline)?;
    if window.is_none() {
        return Ok(None);
    }
    let mut inner: Option<Rect> = None;
    let instant = super::locator_deadline::from_operation(deadline)?;
    let mut current = super::surface_read::element(element, "AXParent", instant)?;
    for _ in 0..super::properties::element::ABSOLUTE_MAX_DEPTH {
        let Some(parent) = current else {
            return Ok(within(window, inner));
        };
        let Some(role) = super::surface_read::string(&parent, "AXRole", instant)? else {
            return Ok(None);
        };
        if role == "AXApplication" {
            return Ok(within(window, inner));
        }
        if clips_descendants(&role) {
            let Some(bounds) = read_bounds_with_deadline(&parent, instant)? else {
                return Ok(None);
            };
            inner = within(Some(bounds), inner);
        }
        if has_own_surface(&role) {
            return Ok(inner);
        }
        if role == "AXWindow" {
            return Ok(within(window, inner));
        }
        current = super::surface_read::element(&parent, "AXParent", instant)?;
    }
    Err(AdapterError::new(
        ErrorCode::AppUnresponsive,
        "Clipping ancestry exceeded its bounded depth",
    ))
}

/// The viewport an element is clipped by. `AXTopLevelUIElement` is not a
/// substitute: for menu content it resolves to the menu bar, a 29-point strip
/// that reports every open menu item as offscreen. An element with no window is
/// drawn on its own surface, so its clipping viewport is simply unknown.
fn first_owning_container(
    mut read: impl FnMut(&'static str) -> Result<Option<AXElement>, i32>,
) -> Result<Option<AXElement>, (&'static str, i32)> {
    read("AXWindow").map_err(|error| ("AXWindow", error))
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
        format!("Could not read {attribute} for live state"),
    )
    .with_details(serde_json::json!({ "attribute": attribute, "ax_error": error }))
}

#[cfg(all(test, target_os = "macos"))]
#[path = "sheet_clipping_tests.rs"]
mod sheet_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn native_bounds_decoder_rejects_invalid_geometry_before_live_or_snapshot_use() {
        use core_graphics::geometry::{CGPoint, CGSize};
        for (point, size) in [
            (CGPoint::new(0.0, 33.0), CGSize::new(-1.0, 0.0)),
            (CGPoint::new(0.0, 0.0), CGSize::new(10.0, -0.5)),
            (CGPoint::new(f64::NAN, 0.0), CGSize::new(10.0, 10.0)),
            (CGPoint::new(0.0, 0.0), CGSize::new(f64::INFINITY, 10.0)),
            (CGPoint::new(0.0, 0.0), CGSize::new(f64::MAX, 10.0)),
        ] {
            assert_eq!(rect_from_parts(point, size), None);
        }
        for size in [CGSize::new(0.0, 0.0), CGSize::new(20.0, 10.0)] {
            let bounds = rect_from_parts(CGPoint::new(-20.0, 33.0), size).unwrap();
            assert_eq!(bounds.x, -20.0);
            assert_eq!(bounds.width, size.width);
            assert_eq!(bounds.height, size.height);
        }
    }

    fn rect(x: f64, width: f64) -> Rect {
        Rect {
            x,
            y: 0.0,
            width,
            height: 100.0,
        }
    }

    #[test]
    fn only_clipping_containers_narrow_the_viewport() {
        let window = Some(rect(0.0, 500.0));
        assert_eq!(
            clipped_viewport(window, "AXGroup", Some(rect(20.0, 10.0))),
            window
        );
        assert_eq!(
            clipped_viewport(window, "AXScrollArea", Some(rect(20.0, 100.0))),
            Some(rect(20.0, 100.0))
        );
    }

    #[test]
    fn disjoint_viewports_remain_known_empty_through_descendants() {
        let empty = clipped_viewport(
            Some(rect(0.0, 100.0)),
            "AXScrollArea",
            Some(rect(200.0, 100.0)),
        );
        assert_eq!(
            crate::tree::state_reader::offscreen(Some(rect(-50.0, 500.0)), empty),
            Some(true)
        );
        let nested = clipped_viewport(empty, "AXScrollArea", Some(rect(-50.0, 500.0)));
        assert_eq!(
            crate::tree::state_reader::offscreen(Some(rect(-50.0, 500.0)), nested),
            Some(true)
        );
    }

    #[test]
    fn missing_clipping_geometry_is_unknown_not_empty() {
        assert_eq!(
            clipped_viewport(Some(rect(0.0, 100.0)), "AXScrollArea", None),
            None
        );
        assert_eq!(
            clipped_viewport(None, "AXScrollArea", Some(rect(0.0, 100.0))),
            None
        );
    }

    /// Snapshot walks fold from the window inwards; the live checks climb from
    /// the element outwards. Both must land on the same visible area.
    #[test]
    fn a_sheet_or_popover_is_never_cut_by_the_window_behind_it() {
        let window = Some(rect(100.0, 400.0));
        let shapes = [
            ("wider than the window", rect(50.0, 600.0)),
            ("partly outside", rect(450.0, 200.0)),
            ("fully outside", rect(900.0, 100.0)),
            ("inside", rect(150.0, 100.0)),
        ];
        for role in ["AXSheet", "AXPopover"] {
            assert!(has_own_surface(role) && clips_descendants(role));
            for (case, bounds) in shapes {
                let own = Some(bounds);
                assert_eq!(clipped_viewport(window, role, own), own, "{role} {case}");
                assert_eq!(clipped_viewport(None, role, own), own, "{role} {case}");
            }
            assert_eq!(clipped_viewport(window, role, None), None, "{role}");
        }
        for role in ["AXWindow", "AXScrollArea", "AXWebArea"] {
            assert!(!has_own_surface(role), "{role} stays limited by its window");
            assert_eq!(
                clipped_viewport(window, role, Some(rect(50.0, 600.0))),
                window,
                "{role}"
            );
        }
    }

    #[test]
    fn containers_inside_a_sheet_still_limit_its_controls() {
        let sheet = clipped_viewport(Some(rect(100.0, 400.0)), "AXSheet", Some(rect(50.0, 600.0)));
        let list = clipped_viewport(sheet, "AXScrollArea", Some(rect(520.0, 200.0)));
        assert_eq!(list, Some(rect(520.0, 130.0)));
        assert_eq!(
            crate::tree::state_reader::offscreen(Some(rect(560.0, 60.0)), list),
            Some(false)
        );
        assert_eq!(
            crate::tree::state_reader::offscreen(Some(rect(200.0, 50.0)), list),
            Some(true)
        );
        assert_eq!(
            clipped_viewport(list, "AXPopover", Some(rect(700.0, 100.0))),
            Some(rect(700.0, 100.0))
        );
        let gone = clipped_viewport(sheet, "AXScrollArea", Some(rect(900.0, 50.0)));
        assert_eq!(gone.map(|area| area.width), Some(0.0));
    }

    #[test]
    fn climbing_outwards_cuts_the_same_area_as_walking_inwards() {
        let window = Some(rect(100.0, 400.0));
        assert_eq!(within(window, None), window);
        assert_eq!(
            within(window, Some(rect(450.0, 200.0))),
            Some(rect(450.0, 50.0))
        );
        assert_eq!(within(None, Some(rect(450.0, 200.0))), None);
        assert_eq!(
            within(window, Some(rect(900.0, 50.0))).map(|area| area.width),
            Some(0.0)
        );
        for (outer, inner) in [
            (rect(150.0, 200.0), rect(300.0, 200.0)),
            (rect(50.0, 80.0), rect(110.0, 50.0)),
            (rect(150.0, 100.0), rect(400.0, 50.0)),
        ] {
            let inwards = clipped_viewport(
                clipped_viewport(window, "AXScrollArea", Some(outer)),
                "AXScrollArea",
                Some(inner),
            );
            let outwards = within(window, within(Some(outer), within(Some(inner), None)));
            assert_eq!(inwards, outwards);
        }
    }

    /// A menu item's `AXTopLevelUIElement` is the menu bar, whose 29-point height
    /// clips every open menu item. A window-less element therefore reports no
    /// clipping viewport rather than a wrong one.
    #[test]
    fn a_window_less_element_reports_no_clipping_viewport() {
        let mut attributes = Vec::new();
        let container = first_owning_container(|attribute| {
            attributes.push(attribute);
            Ok(None)
        })
        .unwrap();

        assert!(container.is_none());
        assert_eq!(attributes, ["AXWindow"]);
    }

    #[test]
    fn incomplete_window_read_never_falls_through_to_a_weaker_container() {
        for error in [
            accessibility_sys::kAXErrorCannotComplete,
            accessibility_sys::kAXErrorInvalidUIElement,
        ] {
            let calls = std::cell::Cell::new(0);
            let result = first_owning_container(|_| {
                calls.set(calls.get() + 1);
                Err(error)
            });

            let failure = match result {
                Err(failure) => failure,
                Ok(_) => panic!("incomplete AXWindow read must fail"),
            };
            assert_eq!(failure, ("AXWindow", error));
            assert_eq!(calls.get(), 1);
        }
    }
}
