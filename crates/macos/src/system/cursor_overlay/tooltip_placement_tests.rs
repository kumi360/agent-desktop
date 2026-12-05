use super::*;
use crate::tree::element_bounds::intersect_rects;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Signed J1 and J2 use one point per pixel at crop origin (576, 30).
/// Plus is an additional fixture for composers with an attachment button.
#[test]
fn done_at_parked_send_clears_mic_and_composer_controls() {
    let screen = rect(0., 30., 2560., 1410.);
    let send = rect(879., 1372., 32., 32.);
    let mic = rect(922., 1364., 48., 48.);
    let field = rect(604., 1366., 266., 44.);
    let plus = rect(560., 1372., 32., 32.);
    let tip = Point { x: 895., y: 1388. };
    let controls = [mic, send, plus, field];
    let chip =
        place(&tip, (264., 62.), &screen, None, &[], &controls).expect("space beside composer");
    for control in controls {
        assert!(
            intersect_rects(chip, control).is_none(),
            "chip {chip:?} covers {control:?}"
        );
    }
}

#[test]
fn done_clears_each_button_when_it_occupies_the_bottom_flip_slot() {
    let screen = rect(-1280., 24., 1280., 800.);
    let tip = Point { x: -550., y: 790. };
    for (name, width) in [("mic", 48.), ("send", 32.), ("plus", 40.)] {
        let adjacent = rect(tip.x + 26., tip.y - width / 2., width, width);
        let peer = rect(tip.x + 16., tip.y - 150., 264., 62.);
        let chip = place(&tip, (264., 62.), &screen, None, &[peer], &[adjacent]).unwrap();
        assert!(clear(chip, &screen, &[adjacent, peer]), "{name}: {chip:?}");
    }
}

#[test]
fn no_room_suppresses_the_chip_and_a_free_slot_remains_visible() {
    let screen = rect(0., 24., 800., 600.);
    let tip = Point { x: 340., y: 520. };
    assert!(place(&tip, (264., 62.), &screen, None, &[], &[screen]).is_none());
    assert!(place(&tip, (801., 62.), &screen, None, &[], &[]).is_none());
    let preferred = place_tooltip_clear_of_controls(&tip, (264., 62.), &screen, None, &[]);
    assert_eq!(
        place(&tip, (264., 62.), &screen, None, &[], &[]),
        Some(preferred)
    );
}

/// The exhaustive integral-grid oracle tests both overlap and false suppression.
#[test]
fn nearest_slot_matches_exhaustive_search_in_two_thousand_layouts() {
    let screen = rect(-12., 3., 24., 20.);
    let mut seed = 0x0825f813_u64;
    let mut draw = |n: u32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) as u32 % n) as f64
    };
    for _ in 0..2000 {
        let mut busy: Vec<_> = (0..8)
            .map(|_| rect(draw(28) - 15., draw(24), 1. + draw(12), 1. + draw(10)))
            .collect();
        let preferred = rect(draw(24) - 12., draw(20) + 3., 2. + draw(10), 2. + draw(7));
        let cost = |r: Rect| (r.x - preferred.x).powi(2) + (r.y - preferred.y).powi(2);
        let oracle = (-12..=12)
            .flat_map(|x| {
                (3..=23).map(move |y| Rect {
                    x: x as f64,
                    y: y as f64,
                    ..preferred
                })
            })
            .filter(|&r| clear(r, &screen, &busy))
            .map(cost)
            .min_by(f64::total_cmp);
        let found = nearest_clear(preferred, &screen, &mut busy);
        assert_eq!(found.map(cost), oracle);
    }
}
