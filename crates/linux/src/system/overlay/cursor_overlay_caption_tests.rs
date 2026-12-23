use super::super::{CAPTION, OWNER, with_hidden};
use super::update;
use agent_desktop_core::{
    CursorOverlayConfig, CursorOverlayControl, CursorOverlayInstruction, Deadline, Point,
};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

const ID: &str = "caption-proof";

fn owned(connection: &RustConnection, root: Window, name: &[u8]) -> Vec<Window> {
    let atom = connection
        .intern_atom(false, name)
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    connection
        .query_tree(root)
        .unwrap()
        .reply()
        .unwrap()
        .children
        .into_iter()
        .filter(|window| {
            connection
                .get_property(false, *window, atom, AtomEnum::STRING, 0, 1024)
                .unwrap()
                .reply()
                .ok()
                .and_then(|p| serde_json::from_slice::<(String, Option<String>)>(&p.value).ok())
                .is_some_and(|(session, agent)| session == ID && agent.is_none())
        })
        .collect()
}

fn check_caption(
    c: &RustConnection,
    window: Window,
    screen: &Screen,
    target: &Point,
    message: &str,
) {
    let geometry = c.get_geometry(window).unwrap().reply().unwrap();
    let (w, h) = (geometry.width, geometry.height);
    let (x, y) = (geometry.x, geometry.y);
    assert_eq!(geometry.depth, 32);
    assert!(x >= 0 && y >= 0);
    assert!(x as u16 + w <= screen.width_in_pixels && y as u16 + h <= screen.height_in_pixels);
    assert!(f64::from(y) >= target.y + 30.0 || f64::from(y) + f64::from(h) <= target.y - 30.0);
    assert!(w <= 800 && h > 24, "long text must wrap: {w} × {h}");
    let image = c
        .get_image(ImageFormat::Z_PIXMAP, window, 0, 0, w, h, u32::MAX)
        .unwrap()
        .reply()
        .unwrap();
    let full = super::super::text::render(
        message,
        1.0,
        screen.width_in_pixels - 8,
        screen.height_in_pixels / 2 - 30,
    )
    .unwrap();
    assert_eq!((w, h), (full.width, full.height));
    for (wanted, actual) in full.data.chunks_exact(4).zip(image.data.chunks_exact(4)) {
        if wanted[0] > 0 {
            assert_eq!(actual, wanted, "caption glyph missing from the X11 surface");
        }
    }
    let rows = image.data.chunks_exact(usize::from(w) * 4);
    let mut ink = Vec::new();
    let mut black = 0;
    for (i, row) in rows.enumerate() {
        let mut light = 0;
        for bytes in row.chunks_exact(4) {
            let pixel = u32::from_ne_bytes(bytes.try_into().unwrap());
            black += usize::from(pixel == 0xff00_0000);
            light += usize::from(pixel & 0x00ff_ffff > 0x00b0_b0b0);
        }
        if light > 2 {
            ink.push(i);
        }
    }
    assert!(black > usize::from(w) * usize::from(h) / 2);
    assert!(ink.last().unwrap() - ink[0] > 20, "missing wrapped lines");
}

#[test]
#[ignore = "requires scripts/private-session.sh with PangoCairo and a desktop font"]
fn live_x11_narrated_travel_repeats_and_keeps_private_captures_clear() {
    std::env::var("AGENT_DESKTOP_PRIVATE_SESSION").expect("private desktop");
    let (c, index) = x11rb::connect(None).unwrap();
    let screen = &c.setup().roots[index];
    let root = screen.root;
    let focus = c.get_input_focus().unwrap().reply().unwrap().focus;
    let pointer = c.query_pointer(root).unwrap().reply().unwrap();
    let config = CursorOverlayConfig::enabled(None, 6).unwrap();
    let at = Point { x: 20., y: 20. };
    let destination = Point {
        x: f64::from(screen.width_in_pixels) - 24.,
        y: f64::from(screen.height_in_pixels) - 24.,
    };
    let travel = |point, text| {
        CursorOverlayControl::present(
            ID.into(),
            CursorOverlayInstruction::new(point, &config, false)
                .unwrap()
                .with_narration(text),
        )
    };
    update(&travel(at, None)).unwrap();
    let cursor = owned(&c, root, OWNER)[0];
    c.change_window_attributes(
        cursor,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
    )
    .unwrap()
    .check()
    .unwrap();
    let inset = if crate::system::x11::capture::compositing::read(&c, index).unwrap() {
        46
    } else {
        0
    };
    let text = "Starting session: Comparing Grapher templates for a geometry lesson. "
        .chars()
        .cycle()
        .take(320)
        .collect::<String>();
    let narrated = travel(destination.clone(), Some(&text));
    let visible = |win| {
        c.get_window_attributes(win)
            .unwrap()
            .reply()
            .unwrap()
            .map_state
            == MapState::VIEWABLE
    };
    for _ in 0..2 {
        let start = Instant::now();
        update(&narrated).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(450));
        assert_eq!(owned(&c, root, OWNER), vec![cursor]);
        while let Some(event) = c.poll_for_event().unwrap() {
            if let x11rb::protocol::Event::ConfigureNotify(frame) = event {
                let (x, y) = (frame.x + inset, frame.y + inset);
                assert!(
                    x >= 0 && (x as u16) < screen.width_in_pixels,
                    "horizontal overshoot at {x}"
                );
                assert!(
                    y >= 0 && (y as u16) < screen.height_in_pixels,
                    "vertical overshoot at {y}"
                );
            }
        }
        let arrival = c.get_geometry(cursor).unwrap().reply().unwrap();
        assert_eq!(f64::from(arrival.x + inset), destination.x);
        assert_eq!(f64::from(arrival.y + inset), destination.y);
        let captions = owned(&c, root, CAPTION);
        assert_eq!(captions.len(), 1);
        let caption = captions[0];
        for window in [cursor, caption] {
            assert!(visible(window));
            assert!(
                c.shape_get_rectangles(window, SK::INPUT)
                    .unwrap()
                    .reply()
                    .unwrap()
                    .rectangles
                    .is_empty()
            );
        }
        check_caption(&c, caption, screen, &destination, &text);
        with_hidden(
            &std::env::var("DISPLAY").unwrap(),
            Deadline::after(4_000).unwrap(),
            || {
                assert!(!visible(cursor) && !visible(caption));
                Ok(())
            },
        )
        .unwrap();
        assert!(visible(cursor) && visible(caption));
    }
    let limit = Instant::now() + Duration::from_secs(5);
    while !owned(&c, root, CAPTION).is_empty() {
        assert!(Instant::now() < limit, "stuck caption");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(visible(cursor));
    update(&CursorOverlayControl::disable(ID.into())).unwrap();
    assert!(owned(&c, root, OWNER).is_empty() && owned(&c, root, CAPTION).is_empty());
    assert_eq!(c.get_input_focus().unwrap().reply().unwrap().focus, focus);
    let after = c.query_pointer(root).unwrap().reply().unwrap();
    assert_eq!(
        (after.root_x, after.root_y),
        (pointer.root_x, pointer.root_y)
    );
}
