use super::*;
use agent_desktop_core::{CursorOverlayConfig, Point};

fn instruction(narration: Option<&str>) -> CursorOverlayInstruction {
    let config = CursorOverlayConfig::enabled(None, 12).unwrap();
    CursorOverlayInstruction::new(Point { x: 10.0, y: 10.0 }, &config, false)
        .unwrap()
        .with_narration(narration)
}

#[test]
fn an_ambient_narration_fades_once_its_hold_has_passed() {
    let start = Instant::now();
    let hold = Duration::from_millis(CURSOR_NARRATION_HOLD_MS);
    let mut cues = Cues::default();
    cues.drawn(&instruction(Some("Restoring TextEdit")), start);
    assert!(!cues.narration_due(start + hold - Duration::from_millis(1)));
    assert!(cues.narration_due(start + hold));
    cues.drawn(&instruction(None), start);
    assert!(!cues.narration_due(start + hold * 4));
}

#[test]
fn the_effect_keeps_the_narration_of_the_step_it_finishes() {
    let mut cues = Cues::default();
    cues.drawn(&instruction(Some("Clicking Bold")), Instant::now());
    let effect = instruction(None).with_phase(CursorPhase::Effect);
    let carried = cues
        .carry(&effect)
        .expect("the effect carries the narration");
    assert_eq!(carried.label(), Some("Clicking Bold"));
    assert_eq!(carried.phase(), CursorPhase::Effect);
    assert!(cues.carry(&instruction(None)).is_none());
}

fn assert_rest_delay(cues: &Cues, delay_ms: u64) {
    assert!(!cues.rest_due(Duration::from_millis(delay_ms - 1)));
    assert!(cues.rest_due(Duration::from_millis(delay_ms)));
}

#[test]
fn quiet_steps_rest_after_the_effect_and_never_during_the_typing_grace_period() {
    let mut cues = Cues::default();
    let travel = instruction(None);
    let now = Instant::now();
    cues.drawn(&travel, now);
    assert_rest_delay(&cues, 2_500);
    cues.drawn(&travel.clone().with_phase(CursorPhase::Effect), now);
    assert_rest_delay(&cues, 700);
    cues.drawn(&travel, now);
    assert_rest_delay(&cues, 2_500);
}

#[test]
fn the_opening_note_and_a_settled_caret_do_not_linger() {
    let mut cues = Cues::default();
    let before = Instant::now();
    cues.opened();
    let hold = Duration::from_millis(CURSOR_NARRATION_HOLD_MS);
    assert!(!cues.narration_due(before));
    assert!(cues.narration_due(Instant::now() + hold));
    cues.narration_faded();
    assert!(!cues.narration_due(Instant::now() + hold));
    assert_rest_delay(&cues, 700);
    for phase in [CursorPhase::Caret, CursorPhase::CaretFollow] {
        cues.drawn(&instruction(None).with_phase(phase), Instant::now());
        assert_rest_delay(&cues, 700);
    }
}

#[test]
fn a_repeat_starts_a_new_caption_hold_and_keeps_the_full_label() {
    let mut cues = Cues::default();
    let first = Instant::now();
    let hold = Duration::from_millis(CURSOR_NARRATION_HOLD_MS);
    let repeated = first + hold / 2;
    let label = "Opening the complete comparison of the two template catalogs";
    let travel = instruction(Some(label));
    cues.drawn(&travel, first);
    cues.drawn(&travel, repeated);
    assert!(!cues.narration_due(first + hold));
    let effect = instruction(None).with_phase(CursorPhase::Effect);
    assert_eq!(cues.carry(&effect).unwrap().label(), Some(label));
    assert!(cues.narration_due(repeated + hold));
}

#[test]
fn a_typing_caret_preserves_the_caption_without_extending_its_hold() {
    let mut cues = Cues::default();
    let now = Instant::now();
    let hold = Duration::from_millis(CURSOR_NARRATION_HOLD_MS);
    cues.drawn(&instruction(Some("Typing into Notes")), now);
    for phase in [CursorPhase::Caret, CursorPhase::CaretFollow] {
        cues.drawn(&instruction(None).with_phase(phase), now + hold / 2);
    }
    assert!(!cues.narration_due(now + hold / 2));
    assert!(cues.narration_due(now + hold));
}

#[test]
fn a_faded_narration_does_not_reappear_with_the_next_effect() {
    let mut cues = Cues::default();
    cues.drawn(&instruction(Some("Clicking Bold")), Instant::now());
    cues.narration_faded();
    let effect = instruction(None).with_phase(CursorPhase::Effect);
    assert!(cues.carry(&effect).is_none());
}
