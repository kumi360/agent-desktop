use agent_desktop_core::CursorOverlayStyle;
#[test]
fn default_is_approved_paper_brass() {
    assert_eq!(
        CursorOverlayStyle::default().accent_rgb(),
        [1.0, 181.0 / 255.0, 71.0 / 255.0]
    );
}
