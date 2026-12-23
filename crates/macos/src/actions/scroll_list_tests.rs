//! Scrolling a simulated app: which mechanism is used, how far one step goes and what is reported.

use super::{MAX_SCROLL_AMOUNT, ax_scroll};
use crate::tree::simulated_tree::{Node, Value};
use accessibility_sys::{
    kAXErrorCannotComplete, kAXErrorFailure, kAXErrorInvalidUIElement, kAXErrorSuccess,
};
use agent_desktop_core::{
    Action, ActionRequest, AdapterError, Deadline, DeliverySemantics, Direction, ErrorCode,
    InteractionPolicy, StepMechanism,
};

/// A scroll area at (100, 100) whose bars move its content and the row in it.
#[derive(Clone, Copy)]
pub(crate) struct List {
    pub(crate) area: Node,
    pub(crate) vertical: Node,
    pub(crate) horizontal: Node,
    pub(crate) content: Node,
    pub(crate) row: Node,
    visible: (f64, f64),
    whole: (f64, f64),
    place: (f64, f64, f64, f64),
}

impl List {
    /// `place` is the row's position and size inside the content.
    pub(crate) fn new(visible: (f64, f64), whole: (f64, f64), place: (f64, f64, f64, f64)) -> Self {
        let app = Node::new("AXApplication");
        let window = Node::new("AXWindow")
            .inside(app)
            .at(0.0, 0.0, 5_000.0, 5_000.0);
        let area = Node::new("AXScrollArea")
            .inside(window)
            .at(100.0, 100.0, visible.0, visible.1);
        let bar = || {
            Node::new("AXScrollBar")
                .inside(area)
                .with("AXEnabled", Value::Flag(true))
                .with("AXValue", Value::Number(0.0))
        };
        let content = Node::new("AXTable").inside(area);
        let row = Node::new("AXRow")
            .inside(content)
            .with("AXWindow", Value::One(window));
        let list = Self {
            area,
            vertical: bar(),
            horizontal: bar(),
            content,
            row,
            visible,
            whole,
            place,
        };
        let _ = area
            .with("AXVerticalScrollBar", Value::One(list.vertical))
            .with("AXHorizontalScrollBar", Value::One(list.horizontal))
            .with("AXContents", Value::Many(vec![content]));
        for bar in [list.vertical, list.horizontal] {
            let _ = bar.reacting(move |_| list.arrange());
        }
        list.arrange();
        list
    }

    pub(crate) fn tall(whole: f64) -> Self {
        Self::new(
            (400.0, 600.0),
            (400.0, whole),
            (0.0, whole - 20.0, 400.0, 20.0),
        )
    }

    /// Rests on half pixels like a list on a Retina display.
    pub(crate) fn snapping(self) -> Self {
        let bars = [
            (self.horizontal, self.hidden().0),
            (self.vertical, self.hidden().1),
        ];
        for (bar, hidden) in bars.into_iter().filter(|(_, hidden)| *hidden > 0.0) {
            let _ = bar.reacting(move |_| {
                let offset = (bar.number("AXValue") * hidden * 2.0).round() / 2.0;
                let _ = bar.with("AXValue", Value::Number(offset / hidden));
                self.arrange();
            });
        }
        self
    }

    pub(crate) fn hidden(self) -> (f64, f64) {
        (
            (self.whole.0 - self.visible.0).max(0.0),
            (self.whole.1 - self.visible.1).max(0.0),
        )
    }

    pub(crate) fn arrange(self) {
        let x = 100.0 - self.horizontal.number("AXValue") * self.hidden().0;
        let y = 100.0 - self.vertical.number("AXValue") * self.hidden().1;
        let _ = self.content.at(x, y, self.whole.0, self.whole.1);
        let (left, top, width, height) = self.place;
        let _ = self.row.at(x + left, y + top, width, height);
    }

    pub(crate) fn window(self) -> Node {
        self.row.linked("AXWindow")
    }

    /// Where the row starts and ends on the screen.
    pub(crate) fn place_on_screen(self) -> (f64, f64) {
        let top = 100.0 - self.vertical.number("AXValue") * self.hidden().1 + self.place.1;
        (top, top + self.place.3)
    }

    fn scroll(self, direction: Direction, amount: u32) -> Scrolled {
        ax_scroll(
            &self.area.element(),
            &direction,
            amount,
            InteractionPolicy::headless(),
            Deadline::after(5_000).unwrap(),
        )
    }

    fn position(self) -> f64 {
        self.vertical.number("AXValue")
    }
}

type Scrolled = Result<Option<(StepMechanism, bool)>, AdapterError>;

const SENT: Option<(StepMechanism, bool)> = Some((StepMechanism::SemanticApi, false));
const MOVED: Option<(StepMechanism, bool)> = Some((StepMechanism::SemanticApi, true));

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1e-6
}

#[test]
fn one_step_in_a_long_list_moves_half_of_what_is_visible() {
    let list = List::tall(120_600.0);
    assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
    assert!(close(list.position(), 0.0025), "{}", list.position());
    assert_eq!(list.scroll(Direction::Down, 7).unwrap(), MOVED);
    assert!(close(list.position(), 0.02), "{}", list.position());
    assert_eq!(list.scroll(Direction::Up, 3).unwrap(), MOVED);
    assert!(close(list.position(), 0.0125), "{}", list.position());
    assert_eq!(
        list.scroll(Direction::Down, MAX_SCROLL_AMOUNT).unwrap(),
        MOVED
    );
    assert!(close(list.position(), 1.0));
}

#[test]
fn paging_through_a_list_shows_every_row() {
    let list = List::tall(12_345.0);
    let mut shown = 600.0;
    while list.position() < 1.0 {
        assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
        let top = list.position() * list.hidden().1;
        assert!(
            top <= shown - 299.0,
            "rows from {shown} to {top} were skipped"
        );
        shown = top + 600.0;
    }
    assert!(close(shown, 12_345.0));
}

#[test]
fn a_short_list_keeps_a_tenth_as_its_step() {
    for whole in [600.5, 601.0, 900.0, 3_600.0] {
        let list = List::tall(whole);
        assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
        assert!(close(list.position(), 0.1), "{whole}: {}", list.position());
    }
}

#[test]
fn unknown_geometry_keeps_a_tenth_as_the_step() {
    let gone = Node::new("AXTable");
    let endless = Node::new("AXTable").at(0.0, 0.0, 400.0, f64::INFINITY);
    let fits = Node::new("AXTable").at(100.0, 100.0, 400.0, 600.0);
    let flat = Node::new("AXTable").at(100.0, 100.0, 0.0, 0.0);
    for contents in [
        Value::Fails(kAXErrorCannotComplete),
        Value::Fails(kAXErrorFailure),
        Value::Many(Vec::new()),
        Value::Many(vec![gone]),
        Value::Many(vec![List::tall(120_600.0).content, gone]),
        Value::Many(vec![endless]),
        Value::Many(vec![fits]),
        Value::Many(vec![flat]),
    ] {
        let list = List::tall(120_600.0);
        let _ = list.area.with("AXContents", contents);
        assert_eq!(list.scroll(Direction::Down, 2).unwrap(), MOVED);
        assert!(close(list.position(), 0.2), "{}", list.position());
    }
    let list = List::tall(120_600.0);
    let _ = list.area.without("AXContents");
    assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
    assert!(close(list.position(), 0.1));
    let list = List::tall(120_600.0);
    let _ = list.area.at(100.0, 100.0, 0.0, 0.0);
    assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
    assert!(close(list.position(), 0.1));
}

#[test]
fn the_longest_content_along_the_direction_sets_the_step() {
    let list = List::new((400.0, 600.0), (40_400.0, 120_600.0), (0.0, 0.0, 9.0, 9.0));
    let short = Node::new("AXGroup").at(100.0, 100.0, 400.0, 700.0);
    let _ = list
        .area
        .with("AXContents", Value::Many(vec![short, list.content, short]));
    assert_eq!(list.scroll(Direction::Right, 1).unwrap(), MOVED);
    assert!(close(list.horizontal.number("AXValue"), 0.005));
    assert_eq!(list.position(), 0.0);
    assert_eq!(list.scroll(Direction::Down, 1).unwrap(), MOVED);
    assert!(close(list.position(), 0.0025));
    assert_eq!(list.scroll(Direction::Left, 1).unwrap(), MOVED);
    assert!(close(list.horizontal.number("AXValue"), 0.0));
}

#[test]
fn a_step_too_small_to_see_is_not_written() {
    let list = List::new((400.0, 9.0), (400.0, 9_000_009.0), (0.0, 0.0, 9.0, 9.0));
    let error = list.scroll(Direction::Down, 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionNotSupported);
    assert!(list.vertical.log().is_empty());
    let at_the_end = List::tall(120_600.0);
    let _ = at_the_end
        .vertical
        .with("AXValue", Value::Number(0.999_999_5));
    at_the_end.arrange();
    assert_eq!(at_the_end.scroll(Direction::Down, 1).unwrap(), None);
    assert!(at_the_end.vertical.log().is_empty());
}

#[test]
fn a_bar_that_does_not_move_is_reported_as_uncertain() {
    let list = List::tall(120_600.0);
    let _ = list.vertical.reacting(move |_| {
        let _ = list.vertical.with("AXValue", Value::Number(0.0));
    });
    let error = list.scroll(Direction::Down, 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
}

#[test]
fn a_disabled_bar_means_nothing_to_scroll() {
    for offering in [false, true] {
        let list = List::tall(1_200.0);
        let _ = list.vertical.with("AXEnabled", Value::Flag(false));
        if offering {
            let _ = list.vertical.offering("AXIncrement", kAXErrorSuccess);
        }
        assert_eq!(list.scroll(Direction::Down, 1).unwrap(), None);
        assert!(list.vertical.log().is_empty());
        let request = ActionRequest::headless(Action::Scroll(Direction::Down, 1));
        let result = crate::actions::dispatch::perform_action(
            &list.area.element(),
            &request,
            Deadline::after(5_000).unwrap(),
        );
        let result = serde_json::to_value(result.unwrap()).unwrap();
        assert_eq!(result["steps"][0]["label"], "NothingToScroll");
        assert_eq!(result["steps"][0]["outcome"], "skipped");
        assert_eq!(result["steps"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn only_a_readable_no_counts_as_disabled() {
    let unknown = List::tall(1_200.0);
    let _ = unknown.vertical.without("AXEnabled");
    assert_eq!(unknown.scroll(Direction::Down, 1).unwrap(), MOVED);

    let offering = List::tall(1_200.0);
    let _ = offering.vertical.offering("AXIncrement", kAXErrorSuccess);
    assert_eq!(offering.scroll(Direction::Down, 4).unwrap(), SENT);
    assert_eq!(offering.vertical.log(), ["AXIncrement"; 4]);

    let busy = List::tall(1_200.0);
    let _ = busy
        .vertical
        .with("AXEnabled", Value::Fails(kAXErrorCannotComplete));
    let error = busy.scroll(Direction::Down, 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(busy.vertical.log().is_empty());
}

/// An area without bars, as in many SwiftUI lists.
fn barless(whole: f64) -> List {
    let list = List::tall(whole);
    let _ = list
        .area
        .without("AXVerticalScrollBar")
        .without("AXHorizontalScrollBar");
    list
}

#[test]
fn without_a_page_action_only_a_finished_list_has_nothing_to_scroll() {
    assert_eq!(barless(600.0).scroll(Direction::Down, 1).unwrap(), None);
    let error = barless(900.0).scroll(Direction::Down, 1).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionNotSupported);
    assert_eq!(
        error.details.unwrap()["kind"],
        "scroll_advertised_but_inert"
    );
}

#[test]
fn content_that_is_partly_unknown_is_never_called_finished() {
    let ends = Node::new("AXTable").at(100.0, 100.0, 400.0, 600.0);
    let continues = Node::new("AXTable").at(100.0, 100.0, 400.0, 900.0);
    let unframed = Node::new("AXTable");
    for contents in [vec![ends, continues], vec![], vec![ends, unframed]] {
        let list = barless(600.0);
        let _ = list.area.with("AXContents", Value::Many(contents));
        let error = list.scroll(Direction::Down, 1).unwrap_err();
        assert_eq!(error.code, ErrorCode::ActionNotSupported);
    }
}

#[test]
fn a_failed_page_scroll_is_only_forgiven_at_the_end() {
    let paging = |whole, error| {
        let list = barless(whole);
        let _ = list.area.offering("AXScrollDownByPage", error);
        list.scroll(Direction::Down, 1)
    };
    assert_eq!(paging(600.0, kAXErrorFailure).unwrap(), SENT);
    assert_eq!(paging(900.0, kAXErrorSuccess).unwrap(), SENT);

    let error = paging(900.0, kAXErrorFailure).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(error.disposition, DeliverySemantics::uncertain());
    assert!(error.suggestion.unwrap().contains("--headed"));

    let error = paging(600.0, kAXErrorInvalidUIElement).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleRef);
}

#[test]
fn an_empty_list_is_read_as_empty_and_a_failure_is_not() {
    let deadline = Deadline::after(5_000).unwrap();
    let read = |value| {
        let area = Node::new("AXScrollArea").with("AXContents", value);
        crate::actions::scroll_read::elements(&area.element(), "AXContents", deadline)
    };
    assert!(read(Value::Many(Vec::new())).unwrap().is_empty());
    assert!(read(Value::Fails(kAXErrorCannotComplete)).is_err());
    assert!(read(Value::Fails(kAXErrorInvalidUIElement)).is_err());
}
