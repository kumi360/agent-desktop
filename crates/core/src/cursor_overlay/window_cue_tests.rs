use super::CursorOverlayConfig;

#[test]
fn window_cue_points_at_title_bar_and_narrates() {
    let window = crate::Rect {
        x: 100.0,
        y: 50.0,
        width: 400.0,
        height: 300.0,
    };
    let point = super::window_cue_point(&window);
    assert_eq!((point.x, point.y), (300.0, 64.0));
    let tiny = crate::Rect {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
    };
    assert_eq!(super::window_cue_point(&tiny).y, 5.0);
    let config = CursorOverlayConfig::enabled(None, 6).unwrap();
    let instruction = super::CursorOverlayInstruction::new(point.clone(), &config, false)
        .unwrap()
        .with_narration(Some("Opening TextEdit"));
    assert_eq!(instruction.label(), Some("Opening TextEdit"));
    let kept = super::CursorOverlayInstruction::new(point, &config, false)
        .unwrap()
        .with_narration(Some("  "));
    assert_eq!(kept.label(), None);
}

#[test]
fn full_narration_is_independent_of_the_configured_cursor_name_limit() {
    let config = CursorOverlayConfig::enabled(Some("Agent".into()), 1).unwrap();
    let cue =
        super::CursorOverlayInstruction::new(crate::Point { x: 20.0, y: 40.0 }, &config, false)
            .unwrap();
    assert_eq!(cue.clone().with_narration(Some(" ")).label(), Some("Agent"));
    let message = "Opening the complete comparison of the two template catalogs";
    let narrated = cue.with_narration(Some(message));
    assert!(narrated.is_narrated());
    assert_eq!(narrated.label(), Some(message));
    assert_eq!(
        narrated.named_for(Some("Agent")).label(),
        Some(format!("Agent · {message}").as_str())
    );
}

#[test]
fn narration_is_bounded_in_unicode_scalars() {
    let config = CursorOverlayConfig::enabled(None, 6).unwrap();
    let cue =
        super::CursorOverlayInstruction::new(crate::Point { x: 20.0, y: 40.0 }, &config, false)
            .unwrap();
    let full = "界".repeat(320);
    assert_eq!(
        cue.clone().with_narration(Some(&full)).label(),
        Some(full.as_str())
    );
    let over = cue.with_narration(Some(&format!("{full}字")));
    assert_eq!(over.label(), Some(format!("{full}…").as_str()));
}
