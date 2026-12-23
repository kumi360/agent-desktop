use super::super::compose;
use super::{frame, pill, screen};
use agent_desktop_core::{CursorOverlayStyle, Point};

/// The label's rectangle is where GDI is allowed to write, and it has to sit
/// inside the surface or the text lands outside the window entirely.
#[test]
fn a_label_yields_a_text_rectangle_inside_the_surface() {
    let style = CursorOverlayStyle::default();

    let composed = compose(&frame(&style, Some(pill(80.0))));

    let text = composed.text_rect.expect("a label yields a text rectangle");
    assert!(text.x >= 0.0 && text.y >= 0.0);
    assert!(text.x + text.width <= f64::from(composed.surface.width));
    assert!(text.y + text.height <= f64::from(composed.surface.height));
    assert!(text.width > 0.0 && text.height > 0.0);
}

/// The pill fits its text: a longer label yields a wider card, and the text
/// sits centred in it rather than against its left end.
#[test]
fn the_card_fits_its_text_and_centres_it() {
    let style = CursorOverlayStyle::default();

    let short = compose(&frame(&style, Some(pill(30.0))));
    let long = compose(&frame(&style, Some(pill(200.0))));

    let card = |composed: &super::super::Composed| composed.card_rect.expect("a card");
    assert!(card(&long).width > card(&short).width + 150.0);
    for composed in [&short, &long] {
        let text = composed.text_rect.expect("a text rectangle");
        let card = card(composed);
        let centre = |x: f64, width: f64| x + width / 2.0;
        assert!((centre(text.x, text.width) - centre(card.x, card.width)).abs() < 0.01);
    }
}

/// The bubble body must be opaque under the text, because that is what makes
/// forcing the text rectangle's alpha correct rather than a workaround.
#[test]
fn the_bubble_body_is_opaque_beneath_where_the_text_will_go() {
    let style = CursorOverlayStyle::default();

    let composed = compose(&frame(&style, Some(pill(80.0))));
    let text = composed.text_rect.expect("a text rectangle");

    let alpha = composed.surface.alpha_at(
        (text.x + text.width / 2.0) as i32,
        (text.y + text.height / 2.0) as i32,
    );
    assert_eq!(
        alpha, 255,
        "GDI writes RGB without alpha, so it may only draw where the body is already opaque"
    );
    for (x, y) in [
        (text.x, text.y),
        (text.x + text.width - 1.0, text.y),
        (text.x, text.y + text.height - 1.0),
        (text.x + text.width - 1.0, text.y + text.height - 1.0),
    ] {
        assert_eq!(
            composed.surface.alpha_at(x.ceil() as i32, y.ceil() as i32),
            255,
            "the text rectangle's corner ({x}, {y}) lies where the rounded body is opaque"
        );
    }
}

/// A destination near the screen edge must not push the bubble off it: core
/// places the label, and the surface has to follow that placement.
#[test]
fn a_label_near_the_screen_edge_stays_on_screen() {
    let style = CursorOverlayStyle::default();
    let mut edge = frame(&style, Some(pill(80.0)));
    edge.tip = Point {
        x: 1600.0,
        y: 770.0,
    };

    let composed = compose(&edge);
    let text = composed.text_rect.expect("a text rectangle");

    let absolute_right = composed.origin.x + text.x + text.width;
    let absolute_bottom = composed.origin.y + text.y + text.height;
    assert!(
        absolute_right <= screen().width + 1.0,
        "{absolute_right} runs off the right"
    );
    assert!(
        absolute_bottom <= screen().height + 1.0,
        "{absolute_bottom} runs off the bottom"
    );
}

/// A label wider than the screen is clamped with its pill, so the text and
/// its ellipsis stay inside the pill rather than running past its end.
#[test]
fn a_label_wider_than_the_screen_keeps_its_text_inside_the_clamped_pill() {
    let mut style = CursorOverlayStyle::default();
    style.set_size(2.0);
    let wide = agent_desktop_core::LabelPill::for_label("a long label", 600.0, 2.0)
        .expect("a label yields a pill");
    let mut narrow = frame(&style, Some(wide));
    narrow.screen.width = 500.0;

    let composed = compose(&narrow);
    let text = composed.text_rect.expect("a text rectangle");

    let absolute_right = composed.origin.x + text.x + text.width;
    assert!(
        absolute_right <= narrow.screen.width,
        "{absolute_right} runs past the {} wide screen",
        narrow.screen.width
    );
}

#[test]
fn the_codex_fill_and_rim_ignore_an_agent_color_override() {
    let mut style = CursorOverlayStyle::default();
    style.set_accent("#00FF00".into());
    style.set_fill("#00FF00".into());
    let pose = frame(&style, None);
    let composed = compose(&pose);
    let pixels = &composed.surface.pixels;
    assert!(pixels.contains(&0xff65_0ceb), "missing purple dart");
    assert!(pixels.contains(&0xffff_ffff), "missing white rim");
    assert!(!pixels.contains(&0xff00_ff00));
    let x = (pose.tip.x - composed.origin.x) as i32;
    let y = (pose.tip.y - composed.origin.y) as i32;
    assert_eq!(composed.surface.pixel_at(x + 4, y + 4), Some(0xff65_0ceb));
    let glow = composed.surface.pixel_at(x - 5, y - 5).unwrap();
    let alpha = glow >> 24;
    assert!((84..=88).contains(&alpha), "matching the 11.6 point glow");
    for (shift, component) in [(16, 155), (8, 92), (0, 255)] {
        let observed = ((glow >> shift) & 255u32) * 255 / alpha;
        assert!(observed.abs_diff(component) <= 3);
    }
}

#[test]
fn a_black_tooltip_stays_clear_of_each_corner_tip_on_a_negative_origin_display() {
    let style = CursorOverlayStyle::default();
    for (x, y) in [(-1599., -779.), (-1., -779.), (-1599., -1.), (-1., -1.)] {
        let mut pose = frame(&style, Some(pill(780.)));
        pose.screen.x = -1600.;
        pose.screen.y = -780.;
        pose.screen.width = 1600.;
        pose.tip = Point { x, y };
        let destination = Point {
            x: -1600. - x,
            y: -780. - y,
        };
        let route = (pose.tip.clone(), destination);
        let out = super::super::compose_at(&pose, 45., 45., Some(&route));
        let text = out.text_rect.expect("caption inside the screen");
        assert_eq!(text.height, 45.);
        let left = out.origin.x + text.x;
        let top = out.origin.y + text.y;
        assert!(left >= -1600. && left + text.width <= 0.);
        assert!(top >= -780. && top + text.height <= 0.);
        assert!(top >= y + 30. || top + text.height <= y - 30.);
        let center = out.surface.pixel_at(
            (text.x + text.width / 2.) as i32,
            (text.y + text.height / 2.) as i32,
        );
        assert_eq!(center, Some(0xff00_0000));
    }
}

#[test]
fn the_codex_dart_turns_with_travel_but_ignores_jitter_and_screen_jumps() {
    let mut heading = super::super::super::codex::Heading::default();
    assert_eq!(heading.degrees(), 45.0);
    let at = Point { x: 0., y: 0. };
    for x in [0.1, 421.] {
        heading.follow(&at, &Point { x, y: 0. });
        assert_eq!(heading.degrees(), 45.0);
        assert!(!heading.turning());
    }
    heading.follow(&at, &Point { x: 18., y: 0. });
    assert!(heading.turning());
    assert!((heading.degrees() - (45. + 135. * 0.38)).abs() < 1e-9);
}
