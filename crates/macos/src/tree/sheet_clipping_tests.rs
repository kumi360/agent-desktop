//! A sheet that is larger than the window it belongs to, read through every function that clips.

use super::ancestor_viewport;
use crate::tree::simulated_tree::{Node, Value};
use agent_desktop_core::{Deadline, Rect, adapter::hit_test::TargetVisibility};

const FRAME: Rect = Rect {
    x: 200.0,
    y: 200.0,
    width: 20.0,
    height: 20.0,
};

struct Sheet {
    app: Node,
    window: Node,
    button: Node,
}

impl Sheet {
    fn new(role: &str) -> Self {
        let app = Node::new("AXApplication");
        let window = Node::new("AXWindow")
            .inside(app)
            .at(10.0, 10.0, 100.0, 100.0);
        let sheet = Node::new(role).inside(window).at(10.0, 10.0, 300.0, 300.0);
        let button = Node::new("AXButton")
            .inside(sheet)
            .at(200.0, 200.0, 20.0, 20.0)
            .with("AXWindow", Value::One(window));
        Self {
            app,
            window,
            button,
        }
    }

    fn visibility(&self) -> TargetVisibility {
        crate::tree::target_visibility::target_visibility(&self.button.element(), deadline())
            .unwrap()
    }

    fn viewport(&self) -> Option<Rect> {
        ancestor_viewport(&self.button.element(), deadline()).unwrap()
    }

    fn visible_bounds(&self) -> Option<Rect> {
        crate::tree::hit_test::visible_bounds_ax_element(&self.button.element(), deadline())
            .unwrap()
    }
}

fn deadline() -> Deadline {
    Deadline::after(5_000).unwrap()
}

#[test]
fn a_sheet_is_not_cut_by_its_window() {
    for role in ["AXSheet", "AXPopover"] {
        let sheet = Sheet::new(role);
        assert_eq!(sheet.viewport().unwrap().width, 300.0);
        assert_eq!(sheet.visible_bounds(), Some(FRAME));
        assert_eq!(
            sheet.visibility(),
            TargetVisibility::Visible { bounds: FRAME }
        );
    }
}

#[test]
fn a_plain_group_is_cut_by_its_window() {
    let group = Sheet::new("AXGroup");
    assert_eq!(group.viewport().unwrap().width, 100.0);
    assert_eq!(group.visible_bounds(), None);
    assert!(matches!(
        group.visibility(),
        TargetVisibility::Hidden { .. }
    ));
}

#[test]
fn a_sheet_goes_away_with_its_window_and_app() {
    let minimized = Sheet::new("AXSheet");
    let _ = minimized.window.with("AXMinimized", Value::Flag(true));
    assert!(matches!(
        minimized.visibility(),
        TargetVisibility::Hidden { .. }
    ));
    let hidden = Sheet::new("AXSheet");
    let _ = hidden.app.with("AXHidden", Value::Flag(true));
    assert!(matches!(
        hidden.visibility(),
        TargetVisibility::Hidden { .. }
    ));
}

#[test]
fn an_element_without_a_window_has_no_known_viewport() {
    let sheet = Sheet::new("AXSheet");
    let _ = sheet.button.without("AXWindow");
    assert_eq!(sheet.viewport(), None);
}
