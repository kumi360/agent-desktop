/// How the cursor presents a travel toward an action's target: whether it
/// arrives showing the pointer image, and what it says it is about to do.
/// The narration is shown before the cursor sets off, so the step is
/// announced before it happens.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct TravelCue<'a> {
    pub(crate) pointer: bool,
    pub(crate) target: Option<&'a crate::Rect>,
    pub(crate) tooltip: Option<&'a super::tooltip::CursorTooltip>,
    pub(crate) narration: Option<&'a str>,
}

impl<'a> TravelCue<'a> {
    pub(crate) const fn new(pointer: bool, narration: Option<&'a str>) -> Self {
        Self {
            pointer,
            narration,
            target: None,
            tooltip: None,
        }
    }
}

impl<'a> TravelCue<'a> {
    pub(crate) fn with_tooltip(
        mut self,
        tooltip: &'a super::tooltip::CursorTooltip,
        target: Option<&'a crate::Rect>,
    ) -> Self {
        self.tooltip = Some(tooltip);
        self.target = target;
        self
    }
}
