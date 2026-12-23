use super::clamp;
use agent_desktop_core::MAX_CURSOR_LABEL_WORDS;

/// The ceiling the reading side applies, restated here so a change to it has
/// to be a deliberate one rather than a number these assertions follow.
const BYTE_CEILING: usize = 512;

/// A character wide enough that the byte ceiling lands inside one, which is
/// where cutting on the byte alone would split it.
const WIDE: &str = "日";

#[test]
fn an_ordinary_caption_is_left_alone() {
    assert_eq!(clamp("Opening the menu"), Some("Opening the menu".into()));
}

#[test]
fn a_caption_of_only_whitespace_says_nothing() {
    assert_eq!(clamp("   \t \n "), None);
}

/// The frame cap is 4096 bytes, so a sender that skips the configuration can
/// put a caption an order of magnitude past the card's ceiling on the wire.
///
/// One unbroken run rather than many words, because a caption of many words
/// would be bounded by the word ceiling on its own and the byte ceiling would
/// go unmeasured.
#[test]
fn a_caption_far_past_the_byte_ceiling_is_cut_down() {
    let shouted = "x".repeat(3_000);
    let clamped = clamp(&shouted).expect("a caption this long still says something");
    assert!(
        clamped.len() <= BYTE_CEILING,
        "the byte ceiling must bound what reaches the card, got {} bytes",
        clamped.len()
    );
}

/// Cutting on the byte alone would split a multi-byte character. The renderer
/// is being asked to shorten a caption, not to lose it.
#[test]
fn cutting_a_multibyte_caption_does_not_panic_or_split_a_character() {
    let wide = WIDE.repeat(1_000);
    let clamped = clamp(&wide).expect("a caption this long still says something");
    assert!(
        clamped.len() <= BYTE_CEILING,
        "the byte ceiling still applies, got {} bytes",
        clamped.len()
    );
    assert_eq!(
        clamped.chars().count() * WIDE.len(),
        clamped.len(),
        "every character must have survived whole: {clamped}"
    );
}

#[test]
fn a_caption_past_the_word_ceiling_is_cut_and_marked() {
    let many = (0..MAX_CURSOR_LABEL_WORDS + 5)
        .map(|index| format!("word{index}"))
        .collect::<Vec<_>>()
        .join(" ");
    let clamped = clamp(&many).expect("a caption this long still says something");
    assert!(clamped.ends_with('…'), "the cut must be marked: {clamped}");
    assert_eq!(
        clamped.split_whitespace().count(),
        MAX_CURSOR_LABEL_WORDS,
        "no more words than the card was designed to hold: {clamped}"
    );
}

#[test]
fn narration_preserves_the_action_instead_of_applying_the_agent_name_limit() {
    let text = "Starting session: Comparing Grapher templates for a geometry lesson";
    assert_eq!(super::narration(text).as_deref(), Some(text));
    assert!(super::narration("\n\t ").is_none());
    let bounded = WIDE.repeat(320);
    assert_eq!(super::narration(&bounded).unwrap(), bounded);
    assert_eq!(super::narration(&WIDE.repeat(321)).unwrap(), bounded + "…");
}

#[test]
fn every_travel_gets_a_lead_even_when_the_target_does_not_change() {
    use agent_desktop_core::{
        CursorOverlayConfig, CursorOverlayControl, CursorOverlayInstruction, CursorPhase, Point,
    };
    let config = CursorOverlayConfig::enabled(None, 6).unwrap();
    let travel = CursorOverlayInstruction::new(Point { x: 5.0, y: 5.0 }, &config, false).unwrap();
    let present = |step| CursorOverlayControl::present("lead".into(), step);
    assert_eq!(super::lead_ms(&present(travel.clone()), false), 0);
    assert!(super::carries_caption(&present(
        travel.clone().with_phase(CursorPhase::Effect)
    )));
    let step = travel.with_narration(Some("Clicking 3D Graph"));
    let action = present(step.clone());
    assert!(!super::carries_caption(&action));
    for _ in 0..2 {
        assert_eq!(super::lead_ms(&action, false), 450);
    }
    assert_eq!(super::lead_ms(&action, true), 0);
    for phase in [
        CursorPhase::Effect,
        CursorPhase::Caret,
        CursorPhase::CaretFollow,
    ] {
        assert_eq!(
            super::lead_ms(&present(step.clone().with_phase(phase)), false),
            0
        );
    }
}

#[test]
fn an_active_narrated_session_keeps_the_pointer_across_short_and_long_gaps() {
    for settled in [true, false] {
        assert_eq!(super::rest_ms(true, false, settled), None);
        assert_eq!(super::rest_ms(false, false, settled), Some(6_000));
    }
    assert_eq!(super::rest_ms(true, true, true), Some(700));
    assert_eq!(super::rest_ms(true, true, false), Some(2_500));
}

#[test]
fn wrapping_preserves_literal_ampersands_and_an_unbroken_unicode_name() {
    let input = format!("Black & White\n{}", WIDE.repeat(37));
    let wrapped = super::wrap(&input, |s| Some(s.chars().count().min(15))).unwrap();
    assert_eq!(wrapped.lines().next(), Some("Black & White"));
    assert!(wrapped.lines().all(|line| line.chars().count() <= 15));
    assert_eq!(wrapped.lines().skip(1).collect::<String>(), WIDE.repeat(37));
    assert!(super::wrap(&input, |_| None).is_none());
}
