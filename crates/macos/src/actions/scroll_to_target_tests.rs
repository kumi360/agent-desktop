//! Bringing a row of a simulated list into view, one scroll after another.

use super::scroll_into_view_outcome;
use crate::actions::chain::chain_delivery::DeliveryOutcome;
use crate::actions::scroll::list_tests::List;
use crate::tree::simulated_tree::Value;
use accessibility_sys::{kAXErrorFailure, kAXErrorInvalidUIElement, kAXErrorSuccess};
use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode};

fn reveal(list: List) -> Result<DeliveryOutcome, AdapterError> {
    scroll_into_view_outcome(&list.row.element(), Deadline::after(10_000).unwrap())
}

fn revealed(list: List) -> bool {
    matches!(reveal(list), Ok(DeliveryOutcome::DeliveredVerified))
}

fn scrolls(list: List) -> (usize, usize) {
    (list.vertical.log().len(), list.horizontal.log().len())
}

fn row_at(top: f64, height: f64, whole: f64) -> List {
    List::new((400.0, 600.0), (400.0, whole), (0.0, top, 400.0, height)).snapping()
}

/// Swaps the vertical bar for page actions that move the list by one screen.
fn paging(list: List) -> List {
    let bar = list.vertical;
    let _ = list
        .area
        .without("AXVerticalScrollBar")
        .offering("AXScrollDownByPage", kAXErrorSuccess)
        .reacting(move |_| {
            let next = bar.number("AXValue") + 600.0 / list.hidden().1;
            let _ = bar.with("AXValue", Value::Number(next.min(1.0)));
            list.arrange();
        });
    list
}

#[test]
fn a_visible_row_needs_no_scroll() {
    let list = row_at(100.0, 20.0, 60_000.0);
    assert!(matches!(
        reveal(list),
        Ok(DeliveryOutcome::SatisfiedNoDelivery)
    ));
    assert_eq!(scrolls(list), (0, 0));
}

#[test]
fn a_far_row_is_reached_in_a_few_scrolls_from_either_side() {
    for whole in [6_000.0, 60_000.0, 250_000.0] {
        for share in [0.0, 0.01, 0.33, 0.5, 0.77, 1.0] {
            for start in [0.0, 0.4, 1.0] {
                let list = row_at(share * (whole - 20.0), 20.0, whole);
                let _ = list.vertical.with("AXValue", Value::Number(start));
                list.arrange();
                let outcome = reveal(list);
                assert!(outcome.is_ok(), "{whole} {share} {start}: {outcome:?}");
                assert!(
                    scrolls(list).0 <= 4,
                    "{whole} {share} {start}: {:?}",
                    scrolls(list)
                );
            }
        }
    }
}

#[test]
fn a_row_diagonally_away_is_reached_along_both_bars() {
    for place in [(39_900.0, 119_900.0), (20_000.0, 60_000.0)] {
        let list = List::new(
            (400.0, 600.0),
            (40_000.0, 120_000.0),
            (place.0, place.1, 90.0, 20.0),
        )
        .snapping();
        assert!(revealed(list));
        let (down, right) = scrolls(list);
        assert!((1..=3).contains(&down), "{down}");
        assert!((1..=3).contains(&right), "{right}");
    }
}

#[test]
fn only_a_bar_with_a_known_step_is_asked_for_more_than_one() {
    let list = row_at(1_700.0, 20.0, 60_000.0);
    let _ = list.vertical.offering("AXIncrement", kAXErrorSuccess);
    let _ = list.vertical.reacting(move |line| {
        assert_eq!(line, "AXIncrement");
        let next = list.vertical.number("AXValue") + 200.0 / 59_400.0;
        let _ = list.vertical.with("AXValue", Value::Number(next));
        list.arrange();
    });
    assert!(revealed(list));
    assert_eq!(list.vertical.log(), ["AXIncrement"; 6]);
}

#[test]
fn the_tenth_scroll_still_counts_and_an_eleventh_is_never_sent() {
    let list = |screens: f64| paging(row_at(580.0 + 600.0 * screens, 20.0, 7_200.0));
    let tenth = list(10.0);
    assert!(revealed(tenth));
    assert_eq!(tenth.area.log().len(), 10);

    let eleventh = list(11.0);
    let error = reveal(eleventh).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    assert_eq!(eleventh.area.log().len(), 10);
}

#[test]
fn nothing_to_scroll_is_a_failure_that_changed_nothing() {
    let list = row_at(900.0, 20.0, 1_200.0);
    let _ = list.vertical.with("AXEnabled", Value::Flag(false));
    let error = reveal(list).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert!(error.message.contains("nothing to scroll"));
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
}

#[test]
fn earlier_scrolls_are_not_forgotten_when_the_bar_gives_up() {
    let list = row_at(900.0, 20.0, 60_000.0);
    let _ = list.vertical.reacting(move |_| {
        list.arrange();
        let _ = list.row.at(100.0, 5_000.0, 400.0, 20.0);
        let _ = list.vertical.with("AXEnabled", Value::Flag(false));
    });
    let error = reveal(list).unwrap_err();
    assert!(error.message.contains("nothing to scroll"));
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
}

#[test]
fn unreadable_contents_never_need_more_than_ten_scrolls() {
    for whole in [700.0, 1_200.0, 2_500.0, 3_600.0] {
        for share in [0.0, 0.2, 0.45, 0.7, 1.0] {
            for failure in [kAXErrorInvalidUIElement, kAXErrorFailure] {
                let list = row_at(share * (whole - 20.0), 20.0, whole);
                let _ = list.area.with("AXContents", Value::Fails(failure));
                let outcome = reveal(list);
                assert!(outcome.is_ok(), "{whole} {share}: {outcome:?}");
                assert!(scrolls(list).0 <= 10);
            }
        }
    }
}

#[test]
fn a_row_without_a_window_is_never_called_visible() {
    let list = row_at(100.0, 20.0, 60_000.0);
    let _ = list.row.without("AXWindow");
    let error = reveal(list).unwrap_err();
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
}
