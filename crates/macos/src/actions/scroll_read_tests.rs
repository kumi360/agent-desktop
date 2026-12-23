use agent_desktop_core::{Deadline, Direction, Rect};

use super::{content_ends_here, ends_inside};

const ALL: [Direction; 4] = [
    Direction::Down,
    Direction::Up,
    Direction::Right,
    Direction::Left,
];

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn ends(viewport: Rect, content: Rect) -> [bool; 4] {
    ALL.map(|direction| ends_inside(viewport, content, &direction))
}

/// Frames read from two live Finder windows in list view.
#[test]
fn finder_lists_end_in_view_only_when_all_rows_fit() {
    assert_eq!(
        ends(
            rect(1656.0, 606.0, 772.0, 384.0),
            rect(1655.0, 633.0, 774.0, 358.0)
        ),
        [true; 4]
    );
    assert_eq!(
        ends(
            rect(1685.0, 635.0, 772.0, 384.0),
            rect(1684.0, 662.0, 774.0, 1617.0)
        ),
        [false, true, true, true]
    );
}

#[test]
fn each_direction_looks_only_at_the_side_it_would_reveal() {
    let viewport = rect(100.0, 100.0, 200.0, 100.0);
    for (content, expected) in [
        (rect(100.0, 100.0, 200.0, 150.0), [false, true, true, true]),
        (rect(100.0, 50.0, 200.0, 150.0), [true, false, true, true]),
        (rect(100.0, 100.0, 260.0, 100.0), [true, true, false, true]),
        (rect(40.0, 100.0, 260.0, 100.0), [true, true, true, false]),
    ] {
        assert_eq!(ends(viewport, content), expected, "{content:?}");
    }
}

#[test]
fn an_overlap_of_two_points_is_a_border_and_more_is_hidden_content() {
    let viewport = rect(100.0, 100.0, 200.0, 100.0);
    assert_eq!(
        ends(viewport, rect(98.0, 98.0, 204.0, 104.0)),
        [true; 4],
        "two points on every side"
    );
    assert_eq!(
        ends(viewport, rect(97.5, 97.5, 205.0, 105.0)),
        [false; 4],
        "two and a half points on every side"
    );
}

#[test]
fn an_unreadable_scroll_area_never_counts_as_finished() {
    let gone = crate::tree::element_for_pid(999_983);
    for direction in ALL {
        let deadline = Deadline::after(1_000).unwrap();
        assert!(!content_ends_here(&gone, &direction, deadline));
    }
}
