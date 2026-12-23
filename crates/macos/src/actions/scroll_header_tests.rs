//! Bringing a row into view when a column header stays at the top of the simulated list and covers rows.

use super::scroll_into_view_outcome;
use crate::actions::chain::chain_delivery::DeliveryOutcome;
use crate::actions::scroll::list_tests::List;
use crate::actions::scroll_read::below_header;
use crate::tree::simulated_tree::{Node, Value};
use accessibility_sys::{
    kAXErrorAPIDisabled, kAXErrorCannotComplete, kAXErrorInvalidUIElement, kAXErrorSuccess,
};
use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode, Rect};

const TOP: f64 = 100.0;
const BOTTOM: f64 = 700.0;
const HEADER: f64 = 28.0;

/// A list from 100 to 700 whose first 28 points hold the header, scrolled to `start`.
fn with_header(row: f64, height: f64, whole: f64, start: f64) -> (List, Node) {
    let place = (0.0, HEADER + row, 400.0, height);
    let list = List::new((400.0, 600.0), (400.0, HEADER + whole), place).snapping();
    let _ = list.vertical.with("AXValue", Value::Number(start));
    list.arrange();
    let header = Node::new("AXGroup")
        .inside(list.content)
        .at(100.0, TOP, 400.0, HEADER);
    let _ = list.content.with("AXHeader", Value::One(header));
    (list, header)
}

/// The same list with its row resting at `top` on the screen.
fn resting(top: f64) -> (List, Node) {
    let (list, header) = with_header(30_000.0, 20.0, 60_000.0, 0.0);
    let start = (TOP + HEADER + 30_000.0 - top) / list.hidden().1;
    let _ = list.vertical.with("AXValue", Value::Number(start));
    list.arrange();
    (list, header)
}

fn reveal(target: Node) -> Result<DeliveryOutcome, AdapterError> {
    scroll_into_view_outcome(&target.element(), Deadline::after(10_000).unwrap())
}

fn needs_no_scroll(target: Node, list: List) -> bool {
    let outcome = reveal(target);
    assert!(outcome.is_ok(), "{outcome:?}");
    let quiet = matches!(outcome, Ok(DeliveryOutcome::SatisfiedNoDelivery));
    assert_eq!(quiet, list.vertical.log().is_empty());
    quiet
}

fn top_of(list: List) -> f64 {
    list.place_on_screen().0
}

fn area() -> Rect {
    Rect {
        x: 100.0,
        y: TOP,
        width: 400.0,
        height: BOTTOM - TOP,
    }
}

/// Where the free part of the list starts for its row.
fn free_from(list: List) -> Result<f64, AdapterError> {
    let (area_element, deadline) = (list.area.element(), Deadline::after(5_000).unwrap());
    let free = below_header(&list.row.element(), (&area_element, area()), deadline)?;
    assert_eq!(free.y + free.height, BOTTOM);
    assert_eq!((free.x, free.width), (100.0, 400.0));
    Ok(free.y)
}

#[test]
fn a_revealed_row_is_never_behind_the_header() {
    for whole in [1_200.0, 6_000.0, 60_000.0] {
        for row in [0.0, 20.0, 0.31, 0.5, 0.77, 1.0] {
            for start in [0.0, 0.13, 0.4, 0.5, 0.86, 1.0] {
                let row = if row > 1.0 { row } else { row * (whole - 20.0) };
                let (list, _) = with_header(row, 20.0, whole, start);
                let outcome = reveal(list.row);
                let (top, bottom) = list.place_on_screen();
                let case = format!("{whole} {row} {start}: {top} {outcome:?}");
                assert!(outcome.is_ok(), "{case}");
                assert!(top >= TOP + HEADER - 2.0 && bottom <= BOTTOM, "{case}");
                assert!(list.vertical.log().len() <= 10, "{case}");
            }
        }
    }
}

#[test]
fn a_covered_row_is_moved_and_a_free_one_is_left_alone() {
    for covered in [TOP - 10.0, TOP, 104.0, 118.0, 125.5] {
        let (list, _) = resting(covered);
        assert!(!needs_no_scroll(list.row, list), "{covered}");
        assert!(top_of(list) >= TOP + HEADER - 2.0, "{covered}");
    }
    for free in [126.5, 128.0, 129.0, 400.0, 680.0] {
        let (list, _) = resting(free);
        assert!(needs_no_scroll(list.row, list), "{free}");
        assert!((top_of(list) - free).abs() < 0.01, "{free}");
    }
}

#[test]
fn a_target_in_the_header_is_already_visible() {
    let (list, header) = resting(400.0);
    let window = Value::One(list.window());
    let button = Node::new("AXButton")
        .inside(header)
        .at(100.0, TOP, 90.0, HEADER);
    let label = Node::new("AXStaticText")
        .inside(button)
        .at(110.0, 104.0, 40.0, 16.0);
    for target in [header, button, label] {
        let _ = target.with("AXWindow", window.clone());
        assert!(needs_no_scroll(target, list));
    }
}

#[test]
fn only_a_header_at_the_top_covers_rows() {
    let whole = Some(TOP);
    let cases = [
        ((TOP, HEADER), Some(126.0)),
        ((TOP + 2.0, HEADER), Some(128.0)),
        ((TOP + 3.0, HEADER), whole),
        ((400.0, HEADER), whole),
        ((BOTTOM + 50.0, HEADER), whole),
        ((TOP - 10.0, HEADER), Some(116.0)),
        ((TOP - 40.0, HEADER), whole),
        ((TOP, 2.0), whole),
        ((TOP, 0.0), whole),
        ((TOP, 601.0), Some(699.0)),
        ((TOP, 602.0), whole),
        ((TOP, 5_000.0), whole),
        ((TOP, f64::INFINITY), whole),
        ((f64::NAN, HEADER), whole),
    ];
    for ((y, height), expected) in cases {
        let (list, header) = resting(400.0);
        let _ = header.at(100.0, y, 400.0, height);
        assert_eq!(free_from(list).ok(), expected, "header at {y}, {height}");
    }
}

#[test]
fn a_list_without_a_usable_header_keeps_its_whole_area() {
    let (without, _) = resting(TOP);
    let _ = without.content.without("AXHeader");
    let (frameless, header) = resting(TOP);
    let _ = header.without("AXSize");
    let (empty, _) = resting(TOP);
    let _ = empty.area.with("AXContents", Value::Many(vec![]));
    let (unlisted, _) = resting(TOP);
    let _ = unlisted.area.without("AXContents");
    for list in [without, frameless, empty, unlisted] {
        assert_eq!(free_from(list).unwrap(), TOP);
        assert!(needs_no_scroll(list.row, list));
    }
}

#[test]
fn the_header_is_found_behind_other_contents() {
    let (list, _) = resting(TOP);
    let ruler = Node::new("AXRuler")
        .inside(list.area)
        .at(100.0, TOP, 10.0, 600.0);
    let _ = list
        .area
        .with("AXContents", Value::Many(vec![ruler, list.content]));
    assert_eq!(free_from(list).unwrap(), 126.0);
}

#[test]
fn a_broken_answer_keeps_the_whole_area() {
    for error in [kAXErrorInvalidUIElement, kAXErrorAPIDisabled] {
        for case in 0..5 {
            let (list, header) = resting(TOP);
            let (node, attribute) = [
                (list.area, "AXContents"),
                (list.content, "AXHeader"),
                (header, "AXPosition"),
                (header, "AXSize"),
                (list.row, "AXParent"),
            ][case];
            let _ = node.with(attribute, Value::Fails(error));
            let free = free_from(list);
            assert_eq!(free.ok(), Some(TOP), "{attribute} {error}");
        }
    }
}

#[test]
fn an_app_too_slow_to_name_the_header_is_an_error() {
    let slow = || Value::Fails(kAXErrorCannotComplete);
    for case in 0..3 {
        let (list, _) = resting(TOP);
        let (node, attribute) = [
            (list.area, "AXContents"),
            (list.content, "AXHeader"),
            (list.row, "AXParent"),
        ][case];
        let _ = node.with(attribute, slow());
        let error = free_from(list).unwrap_err();
        assert_eq!(error.code, ErrorCode::Timeout, "{attribute}");
    }
}

#[test]
fn a_slow_header_stops_before_or_after_a_scroll_with_the_right_account() {
    let slow = || Value::Fails(kAXErrorCannotComplete);
    let (list, _) = resting(TOP);
    let _ = list.content.with("AXHeader", slow());
    let error = reveal(list.row).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert!(list.vertical.log().is_empty());

    let (list, header) = resting(TOP);
    let turns = vec![Value::One(header), slow()];
    let _ = list.content.with("AXHeader", Value::InTurn(turns));
    let error = reveal(list.row).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert_ne!(error.disposition, DeliverySemantics::not_delivered());
    assert_eq!(list.vertical.log().len(), 1);
}

#[test]
fn a_target_outside_any_scroll_area_is_compared_with_its_window() {
    let (list, header) = resting(400.0);
    let window = list.window();
    let _ = window
        .with("AXContents", Value::Many(vec![list.content]))
        .at(100.0, TOP, 400.0, 600.0);
    let _ = header.inside(window);
    let label = Node::new("AXStaticText")
        .inside(window)
        .with("AXWindow", Value::One(window))
        .at(110.0, 104.0, 40.0, 16.0);
    assert!(needs_no_scroll(label, list));
}

#[test]
fn a_claimed_reveal_behind_the_header_is_followed_by_real_scrolling() {
    for covered in [TOP, 118.0] {
        let (list, _) = resting(covered);
        let _ = list.row.offering("AXScrollToVisible", kAXErrorSuccess);
        let outcome = reveal(list.row);
        assert!(
            matches!(outcome, Ok(DeliveryOutcome::DeliveredVerified)),
            "{covered}: {outcome:?}"
        );
        assert_eq!(list.row.log().len(), 1);
        assert!(!list.vertical.log().is_empty(), "{covered}");
        assert!(top_of(list) >= TOP + HEADER - 2.0, "{covered}");
    }
}

#[test]
fn a_row_the_app_reveals_itself_is_verified_without_scrolling() {
    let (list, _) = resting(TOP);
    let shown = resting(400.0).0.vertical.number("AXValue");
    let _ = list
        .row
        .offering("AXScrollToVisible", kAXErrorSuccess)
        .reacting(move |_| {
            let _ = list.vertical.with("AXValue", Value::Number(shown));
            list.arrange();
        });
    let outcome = reveal(list.row);
    assert!(
        matches!(outcome, Ok(DeliveryOutcome::DeliveredVerified)),
        "{outcome:?}"
    );
    assert!(list.vertical.log().is_empty());
    assert!((top_of(list) - 400.0).abs() < 0.01);
}

#[test]
fn a_header_whose_bounds_get_no_answer_is_an_error() {
    for attribute in ["AXPosition", "AXSize"] {
        for claimed in [false, true] {
            let (list, header) = resting(TOP);
            let _ = header.with(attribute, Value::Fails(kAXErrorCannotComplete));
            let mut expected = DeliverySemantics::not_delivered();
            if claimed {
                let _ = list.row.offering("AXScrollToVisible", kAXErrorSuccess);
                expected = DeliverySemantics::delivered_unverified();
            }
            let error = reveal(list.row).unwrap_err();
            assert_eq!(error.code, ErrorCode::AppUnresponsive, "{attribute}");
            assert_eq!(error.disposition, expected, "{attribute} {claimed}");
            assert!(list.vertical.log().is_empty());
        }
    }
}

#[test]
fn a_control_beside_the_content_is_already_visible() {
    for claimed in [false, true] {
        let (list, _) = resting(400.0);
        let window = Value::One(list.window());
        let bar = list.vertical.at(485.0, TOP, 15.0, BOTTOM - TOP);
        let corner = Node::new("AXButton")
            .inside(list.area)
            .at(485.0, TOP, 15.0, HEADER);
        for target in [bar, corner] {
            let _ = target.with("AXWindow", window.clone());
            if claimed {
                let _ = target.offering("AXScrollToVisible", kAXErrorSuccess);
            }
            assert!(reveal(target).is_ok());
            assert_eq!(target.log().len(), usize::from(claimed));
            assert!((top_of(list) - 400.0).abs() < 0.01);
        }
    }
}
