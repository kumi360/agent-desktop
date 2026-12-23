//! The Windows cursor and the one caption carried through its action.

#[cfg(target_os = "windows")]
pub(crate) use imp::{Presentation, RestState};

#[cfg(target_os = "windows")]
mod imp {
    use crate::system::cursor_overlay::{codex::Heading, label, reveal::Reveal, text};
    use agent_desktop_core::{
        CURSOR_NARRATION_HOLD_MS, CURSOR_REST_FADE_MS, CursorLook, CursorOverlayControl,
        CursorOverlayStyle, LABEL_FONT_POINTS, LabelPill, Point,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    pub(crate) struct Caption {
        pub(crate) pill: LabelPill,
        pub(crate) lines: String,
        pub(crate) height: f64,
        pub(crate) points: f64,
        viewport: (f64, f64, f64),
    }

    pub(crate) struct Presentation {
        pub(crate) style: CursorOverlayStyle,
        pub(crate) pose: Point,
        pub(crate) label: Option<String>,
        pub(crate) reveal: Reveal,
        pub(crate) route: Option<(Point, Point)>,
        pub(in crate::system::cursor_overlay) heading: Heading,
        pub(crate) quiet: bool,
        pub(crate) reduced: bool,
        layout: RefCell<Option<Rc<Caption>>>,
        expires: Option<Instant>,
        pointing: bool,
        arrives_pointing: bool,
    }

    fn reduce_motion() -> bool {
        if agent_desktop_core::cursor_reduce_motion_requested() {
            return true;
        }
        let mut animated = 1i32;
        let read = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0)
        };
        read != 0 && animated == 0
    }

    impl Presentation {
        pub(crate) fn resting_at(pose: Point) -> Self {
            Self {
                style: CursorOverlayStyle::default(),
                pose,
                label: None,
                reveal: Reveal::Settled,
                route: None,
                heading: Heading::default(),
                quiet: agent_desktop_core::cursor_quiet_requested(),
                reduced: reduce_motion(),
                layout: RefCell::default(),
                expires: None,
                pointing: false,
                arrives_pointing: false,
            }
        }

        pub(crate) fn set_label(&mut self, next: Option<String>, temporary: bool) {
            if self.label != next {
                self.reveal = if self.reduced {
                    Reveal::Settled
                } else {
                    Reveal::for_label(next.as_deref())
                };
                self.label = next;
                self.layout.get_mut().take();
            }
            self.expires = (temporary && self.label.is_some())
                .then(|| Instant::now() + Duration::from_millis(CURSOR_NARRATION_HOLD_MS));
        }

        /// A caret or unlabelled effect never shortens the preceding action's
        /// hold, nor does it bring back text that has already faded.
        pub(crate) fn adopt(&mut self, control: &CursorOverlayControl) {
            if control.is_transient() || control.is_disable() {
                return;
            }
            self.reduced = reduce_motion();
            if self.quiet {
                self.set_label(None, false);
            } else if control.is_enable() {
                let note = control.label().filter(|_| self.style.image().is_none());
                self.set_label(note.and_then(label::opening), true);
            } else if let Some(cue) = control.instruction() {
                if label::carries_caption(control) && self.expires.is_some() {
                    return;
                }
                let next = if cue.is_narrated() {
                    let mut next = cue.label().and_then(label::narration);
                    if let (Some(agent), Some(value)) = (control.agent_id(), &mut next)
                        && !value.starts_with(agent)
                    {
                        *value = format!("{agent} · {value}");
                    }
                    next
                } else {
                    cue.label().and_then(label::clamp)
                };
                self.set_label(next, cue.is_narrated());
            }
        }

        pub(crate) fn refresh_hold(&mut self) {
            if self.expires.is_some() {
                self.expires =
                    Some(Instant::now() + Duration::from_millis(CURSOR_NARRATION_HOLD_MS));
            }
        }

        pub(crate) fn landed(&mut self) {
            self.refresh_hold();
            self.pointing = std::mem::take(&mut self.arrives_pointing);
        }

        pub(crate) fn depart(&mut self, to: &Point, pointer: bool) {
            self.route = Some((self.pose.clone(), to.clone()));
            self.pointing = false;
            self.arrives_pointing = pointer;
        }

        pub(crate) fn advance(&mut self, next: Point) {
            if !self.reduced
                && self.style.look() == CursorLook::Codex
                && self.style.image().is_none()
            {
                self.heading.follow(&self.pose, &next);
            } else {
                self.heading = Heading::default();
            }
            self.pose = next;
        }

        pub(crate) fn expiring(&self) -> Option<Duration> {
            self.expires
                .map(|at| at.saturating_duration_since(Instant::now()))
        }

        pub(crate) fn opacity(&self) -> f64 {
            let mut value = self.reveal.opacity();
            if let Some(at) = self.expires
                && let Some(elapsed) = Instant::now().checked_duration_since(at)
            {
                value *=
                    (1.0 - elapsed.as_secs_f64() * 1000.0 / CURSOR_REST_FADE_MS as f64).max(0.0);
            }
            value
        }

        /// Measure once per caption and monitor size. Large style settings
        /// may need a smaller font so every line fits on one side of the tip.
        pub(crate) fn label_layout(
            &self,
            screen: &agent_desktop_core::Rect,
        ) -> Option<Rc<Caption>> {
            let label = self.label.as_deref()?;
            let scale = self.style.size();
            let viewport = (screen.width, screen.height, scale);
            if let Some(cached) = self.layout.borrow().as_ref()
                && cached.viewport == viewport
            {
                return Some(Rc::clone(cached));
            }
            let mut points = LABEL_FONT_POINTS * scale;
            let width = text::measure_label(label, points)?;
            let pill = LabelPill::for_label(label, width, scale)?.within(screen.width);
            let available = pill.text_frame(0.0).width;
            let max_height = screen.height * 0.5 - 30.0_f64.max(18.0 * scale) - 8.0 * scale;
            let (lines, height) = loop {
                let block = text::wrap_label(label, points, available)?;
                if block.1 <= max_height || points <= LABEL_FONT_POINTS * 0.5 {
                    break block;
                }
                points = (points * 0.8).max(LABEL_FONT_POINTS * 0.5);
            };
            let caption = Rc::new(Caption {
                pill,
                lines,
                height,
                points,
                viewport,
            });
            self.layout.replace(Some(Rc::clone(&caption)));
            Some(caption)
        }

        pub(crate) fn shown_style(&self) -> CursorOverlayStyle {
            let mut shown = self.style.clone();
            if self.pointing
                && let Some(pointer) = self.style.pointer_image()
            {
                shown.set_image(Some(pointer.clone()));
            }
            shown
        }
    }

    pub(crate) struct RestState {
        pub(crate) resting: bool,
        pub(crate) hidden: bool,
        pub(crate) settled: bool,
        pub(crate) quiet_since: Instant,
        pub(crate) last_check: Instant,
    }
}
