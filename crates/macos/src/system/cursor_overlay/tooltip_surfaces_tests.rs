use super::*;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn surface(number: i64, bounds: Rect) -> SurfaceFrame {
    SurfaceFrame {
        pid: 17,
        number,
        bounds,
    }
}

/// The session-end renderer gets a cursor point and no target. The window
/// lookup must supply the mic geometry; the previous Send target cannot.
#[test]
fn farewell_at_send_resolves_the_mic_without_an_action_target() {
    let screen = rect(0., 30., 2560., 1410.);
    let tip = Point { x: 895., y: 1388. };
    let mic = rect(922., 1364., 48., 48.);
    let send = rect(879., 1372., 32., 32.);
    let plus = rect(560., 1372., 32., 32.);
    let controls = vec![mic, send, plus];
    let surfaces = [
        surface(11, rect(920., 45., 490., 52.)),
        surface(12, rect(0., 30., 1000., 1410.)),
        surface(13, screen),
    ];
    let note =
        crate::system::cursor_overlay::session_flow::still(&tip, Some("Done · 18 steps")).unwrap();
    assert!(note.target().is_none());
    let occupied = occupied_in(&surfaces, note.destination(), |w| {
        assert_eq!(w.number, 12);
        Some(controls.clone())
    });
    let placed = super::super::tooltip_placement::place(
        note.destination(),
        (264., 62.),
        &screen,
        note.target(),
        &[],
        &occupied,
    )
    .unwrap();
    assert!(
        controls
            .iter()
            .all(|&r| intersect_rects(placed, r).is_none())
    );
    assert!(placed.y + placed.height <= mic.y - 8.);
}

#[test]
fn unknown_controls_protect_the_whole_window_or_suppress_the_chip() {
    let screen = rect(-1280., 24., 1280., 800.);
    let tip = Point { x: -610., y: 790. };
    let window = rect(-1280., 24., 800., 800.);
    let occupied = occupied_in(&[surface(12, window)], &tip, |_| None);
    let placed =
        super::super::tooltip_placement::place(&tip, (264., 62.), &screen, None, &[], &occupied)
            .unwrap();
    assert!(placed.x >= window.x + window.width + 8.);
    let busy = occupied_in(&[surface(13, screen)], &tip, |_| None);
    assert!(
        super::super::tooltip_placement::place(&tip, (264., 62.), &screen, None, &[], &busy)
            .is_none()
    );
}

#[test]
fn an_overlying_panel_remains_protected_and_occluded_windows_do_not_block_the_front() {
    let screen = rect(0., 0., 1280., 800.);
    let app = rect(150., 100., 900., 600.);
    let panel = rect(260., 200., 480., 48.);
    let button = rect(800., 500., 40., 40.);
    let tip = Point { x: 820., y: 520. };
    let occupied = occupied_in(
        &[surface(1, panel), surface(2, app), surface(3, screen)],
        &tip,
        |_| Some(vec![button]),
    );
    let clear = |r| super::super::tooltip_placement::clear(r, &screen, &occupied);
    assert!(!clear(panel));
    assert!(!clear(button));
    assert!(!clear(rect(1170., 190., 24., 24.)));
    assert!(clear(rect(210., 370., 264., 62.)));
}
