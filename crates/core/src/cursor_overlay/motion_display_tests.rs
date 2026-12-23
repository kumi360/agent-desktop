use super::{CursorMotion, CursorMotionProfile, Point, Rect, point, profile};

fn screen(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn inside(p: Point, displays: &[Rect]) -> bool {
    displays.iter().any(|r| {
        (r.x..r.x + r.width).contains(&p.x.round()) && (r.y..r.y + r.height).contains(&p.y.round())
    })
}

#[test]
fn an_interior_path_preserves_every_pose_and_its_seed() {
    let left = screen(-1920., -480., 1920., 1080.);
    let tuned = profile(|p| p.set_seed(Some(1234)));
    let start = point(-1725.5, -201.);
    let end = point(-237., 413.125);
    let expected = CursorMotion::shaped(start.clone(), end.clone(), &tuned, 42);
    for displays in [&[][..], &[left][..]] {
        let actual =
            CursorMotion::shaped_for_displays(start.clone(), end.clone(), &tuned, 42, displays);
        assert_eq!(actual.duration_ms(), expected.duration_ms());
        for t in 0..=actual.duration_ms() {
            assert_eq!(actual.sample(t), expected.sample(t));
        }
    }
}

#[test]
fn corner_travel_avoids_overshoot_without_shortening_the_glide_or_dwell() {
    let screen = screen(0., 0., 1280., 800.);
    let start = point(20., 20.);
    let end = point(1256., 776.);
    let tuned = profile(|p| p.set_dwell_ms(120));
    let original = CursorMotion::shaped(start.clone(), end.clone(), &tuned, 0);
    assert!((0..original.duration_ms()).any(|t| !inside(original.sample(t), &[screen])));
    let bounded =
        CursorMotion::shaped_for_displays(start.clone(), end.clone(), &tuned, 0, &[screen]);
    assert_eq!(bounded.duration_ms(), original.duration_ms());
    assert_eq!(bounded.dwell_ms(), 120);
    assert_eq!(bounded.sample(0), start);
    assert_eq!(bounded.sample(bounded.duration_ms()), end);
    for t in 0..bounded.duration_ms() {
        let p = bounded.sample(t);
        let next = bounded.sample(t + 1);
        assert!(inside(p.clone(), &[screen]));
        assert!(next.x > p.x && next.y > p.y);
    }
}

#[test]
fn a_trip_across_displays_skips_the_gap_in_both_directions() {
    let displays = [
        screen(-1440., -320., 1280., 800.),
        screen(0., 0., 1920., 1080.),
    ];
    let left = point(-1250., -206.);
    let right = point(1780., 1031.);
    for (from, to) in [(&left, &right), (&right, &left)] {
        let motion = CursorMotion::shaped_for_displays(
            from.clone(),
            to.clone(),
            &CursorMotionProfile::default(),
            1,
            &displays,
        );
        assert_eq!(&motion.sample(0), from);
        assert_eq!(&motion.sample(motion.duration_ms()), to);
        for t in 0..=motion.duration_ms() {
            let p = motion.sample(t);
            assert!(inside(p.clone(), &displays), "dead space at {t} ms: {p:?}");
        }
    }
}
