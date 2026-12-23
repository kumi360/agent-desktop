//! The renderer's state: where the cursor is, what style it wears, and what
//! it does when a control arrives.
//!
//! Core owns the trajectory. `CursorMotion` is a function of elapsed
//! milliseconds, so this samples a clock rather than counting frames — a
//! dropped frame changes smoothness and never the instant the cursor lands,
//! which is the instant the action is waiting on.
//!
//! A control is served in two halves. `apply` does only what has to be true
//! before its sender is answered: the style and the caption are adopted, and
//! a narrated action shows its intention before moving to the destination.
//! A click flourish runs after acknowledgement and yields to the next step.

#[cfg(target_os = "windows")]
use super::presentation::{Presentation, RestState};
#[cfg(target_os = "windows")]
use crate::system::cursor_overlay::{
    animation, caret_mark::CaretMark, fade, label, monitors, render, schedule, session_state, text,
    topology::DisplayTopology, window::OverlayWindow,
};
#[cfg(target_os = "windows")]
use agent_desktop_core::{
    CURSOR_HIGHLIGHT_HOLD_MS, CursorMotion, CursorMotionProfile, CursorOverlayControl, CursorPhase,
    Point, Rect,
};
#[cfg(target_os = "windows")]
use std::time::Instant;

#[path = "surface_idle.rs"]
mod idle;

#[cfg(target_os = "windows")]
pub(crate) struct SurfaceHost {
    window: OverlayWindow,
    caret: CaretMark,
    session_id: String,
    presentation: Presentation,
    rest: RestState,
    moves: u64,
    motion: CursorMotionProfile,
    watch: session_state::EndWatch,
    topology: DisplayTopology,
}

#[cfg(target_os = "windows")]
impl SurfaceHost {
    pub(crate) fn create(session_id: String) -> Result<Self, agent_desktop_core::AdapterError> {
        let topology = DisplayTopology::probe();
        let pose = monitors::resting_point(topology.monitors()).unwrap_or(Point { x: 0.0, y: 0.0 });
        Ok(Self {
            window: OverlayWindow::create()?,
            caret: CaretMark::create()?,
            session_id,
            presentation: Presentation::resting_at(pose),
            rest: RestState {
                resting: false,
                hidden: false,
                settled: true,
                quiet_since: Instant::now(),
                last_check: Instant::now(),
            },
            moves: 0,
            motion: CursorMotionProfile::default(),
            watch: session_state::EndWatch::default(),
            topology,
        })
    }

    /// The acknowledgement follows the caption lead and the full travel.
    pub(crate) fn apply(&mut self, control: &CursorOverlayControl) {
        if control.is_disable() {
            self.finish();
            return;
        }
        if self.rest.resting && (control.is_caret_follow() || control.is_transient()) {
            return;
        }
        if control.is_hide() {
            self.rest.hidden = true;
            self.clear();
            return;
        }
        if self.rest.hidden && !control.is_show() && !control.is_enable() {
            return;
        }
        self.rest.hidden = false;
        self.rest.resting = false;
        if let Some(style) = control.style() {
            self.presentation.style = style.clone();
        }
        if let Some(motion) = control.motion() {
            self.motion = motion.clone();
        }
        self.presentation.adopt(control);
        match control {
            CursorOverlayControl::Enable { .. } | CursorOverlayControl::Show { .. } => {
                if control.is_enable() {
                    self.moves = 0;
                    self.presentation.route = None;
                }
                if control.is_enable() && self.driven() && self.presentation.label.is_some() {
                    self.hold_label(agent_desktop_core::CURSOR_INTRO_HOLD_MS);
                    self.presentation.refresh_hold();
                } else {
                    self.presentation.reveal.begin();
                    self.draw(0.0, None, 0.0);
                }
            }
            CursorOverlayControl::Present { instruction, .. } => match instruction.phase() {
                CursorPhase::Travel | CursorPhase::Drag => {
                    let drag = instruction.phase() == CursorPhase::Drag;
                    let to = if drag {
                        instruction.drag_from().unwrap_or(instruction.destination())
                    } else {
                        instruction.destination()
                    };
                    self.presentation
                        .depart(to, !drag && instruction.is_pointer());
                    let lead = label::lead_ms(control, self.presentation.quiet);
                    if lead > 0 && self.presentation.label.is_some() {
                        self.hold_label(lead);
                    }
                    self.travel(to.clone(), instruction.target().cloned());
                }
                phase @ (CursorPhase::Caret | CursorPhase::CaretFollow) => {
                    let accent = self.presentation.style.accent_rgb();
                    let follow = phase == CursorPhase::CaretFollow;
                    self.caret.place(instruction.target(), accent, follow);
                }
                CursorPhase::Effect => {}
            },
            CursorOverlayControl::Hide { .. } | CursorOverlayControl::Disable { .. } => {}
        }
        if !control.is_transient() && !control.is_caret_follow() {
            self.rest.quiet_since = Instant::now();
            self.rest.settled = !control.is_travel();
        }
    }

    /// Start the clock at the first painted frame. A repeated action has
    /// the same lead even if its caption needs no fresh opacity animation.
    fn hold_label(&mut self, duration: u64) {
        self.presentation.reveal.begin();
        self.draw(0.0, None, 0.0);
        let frames = animation::Frames::at(self.topology.refresh_hz());
        while frames.elapsed_ms() < duration {
            let revealing = self.presentation.reveal.is_playing();
            frames.wait();
            let turning = self.presentation.heading.settle();
            if revealing || turning {
                self.draw(0.0, None, 0.0);
            } else {
                self.window.pump();
            }
        }
        self.draw(0.0, None, 0.0);
    }

    /// Everything nothing waits on, played after the sender has been
    /// answered and the connection released.
    ///
    /// `interrupt` reports that a newer control is already on the wire.
    /// Honouring it keeps a flourish from spending its hold on an action
    /// that has already been superseded, and keeps the sender of that
    /// newer control from spending its arrival budget on a busy pipe.
    pub(crate) fn settle(&mut self, control: &CursorOverlayControl, interrupt: &dyn Fn() -> bool) {
        if self.rest.hidden || self.rest.resting {
            return;
        }
        match control {
            CursorOverlayControl::Enable { .. } | CursorOverlayControl::Show { .. } => {
                self.play_reveal(None, interrupt);
            }
            CursorOverlayControl::Present { instruction, .. } => {
                let target = instruction.target().cloned();
                match instruction.phase() {
                    CursorPhase::Travel | CursorPhase::Drag => {
                        self.play_reveal(target.as_ref(), interrupt);
                    }
                    CursorPhase::Effect => self.effect(
                        instruction.destination().clone(),
                        target,
                        instruction.is_click(),
                        interrupt,
                    ),
                    CursorPhase::Caret | CursorPhase::CaretFollow => {}
                }
            }
            CursorOverlayControl::Hide { .. } | CursorOverlayControl::Disable { .. } => {}
        }
    }

    /// A drag ends its visible travel at the origin. Physical input is
    /// handled by the action adapter and never by the overlay.
    fn travel(&mut self, destination: Point, target: Option<Rect>) {
        self.caret
            .hide_when_leaving(&self.presentation.pose, &destination);
        let displays: Vec<_> = self.topology.monitors().iter().map(|m| m.bounds).collect();
        let motion = CursorMotion::shaped_for_displays(
            self.presentation.pose.clone(),
            destination.clone(),
            &self.motion,
            self.moves,
            &displays,
        )
        .with_impact(false)
        .with_ripple(false);
        self.moves = self.moves.wrapping_add(1);
        let frames = animation::Frames::at(self.topology.refresh_hz());
        loop {
            let elapsed = frames.elapsed_ms();
            if self.presentation.reduced || schedule::has_arrived(elapsed, motion.total_ms()) {
                break;
            }
            self.presentation.advance(motion.sample(elapsed));
            self.draw(0.0, target.as_ref(), 0.0);
            frames.wait();
        }
        self.presentation.advance(destination);
        self.presentation.landed();
        self.presentation.reveal.begin();
        self.draw(0.0, target.as_ref(), 0.0);
    }

    /// The click flourish and the outline, after dispatch has already
    /// confirmed. Fire-and-forget by contract, so nothing waits on it and
    /// anything newer takes it over.
    fn effect(
        &mut self,
        destination: Point,
        target: Option<Rect>,
        click: bool,
        interrupt: &dyn Fn() -> bool,
    ) {
        self.presentation.pose = destination.clone();
        self.presentation.reveal.begin();
        if self.presentation.reduced {
            self.draw(0.0, None, 0.0);
            return;
        }
        let motion = CursorMotion::new(destination.clone(), destination)
            .with_impact(click)
            .with_ripple(self.presentation.style.ripple());
        let frames = animation::Frames::at(self.topology.refresh_hz());
        loop {
            let elapsed = frames.elapsed_ms();
            self.presentation.heading.settle();
            let pose = motion.pose(elapsed);
            let opacity = schedule::highlight_progress(elapsed, CURSOR_HIGHLIGHT_HOLD_MS);
            self.draw(pose.ripple, target.as_ref(), opacity);
            if elapsed >= motion.total_ms().max(CURSOR_HIGHLIGHT_HOLD_MS) {
                self.draw(0.0, None, 0.0);
                return;
            }
            if frames.wait_unless(interrupt) == animation::Continuation::Stop {
                return;
            }
        }
    }

    /// One frame at full strength, with the card at whatever point of
    /// its reveal it has reached.
    fn draw(&self, ripple_phase: f64, target: Option<&Rect>, highlight_opacity: f64) {
        self.paint(ripple_phase, target, highlight_opacity, 1.0);
    }

    /// One frame, dimmed to `overlay_opacity`.
    ///
    /// Both fades happen here and after everything is drawn, which is
    /// forced rather than chosen: GDI writes the label's text with no
    /// alpha, so it may only be drawn where the card beneath it is
    /// already opaque. Fading the card before the text went on would put
    /// the glyphs onto transparency and then force them back to full
    /// strength - a card that appears to arrive complete while only its
    /// border catches up.
    ///
    /// Measure and place the caption inside the work area of the monitor
    /// containing the tip. The composed surface stays in physical pixels.
    fn paint(
        &self,
        ripple_phase: f64,
        target: Option<&Rect>,
        highlight_opacity: f64,
        overlay_opacity: f64,
    ) {
        let screen = monitors::monitor_for_point(self.topology.monitors(), &self.presentation.pose)
            .map(|monitor| monitor.work_area)
            .unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            });
        let shown = self.presentation.shown_style();
        let layout = self.presentation.label_layout(&screen);
        let frame = render::Frame {
            tip: self.presentation.pose.clone(),
            style: &shown,
            ripple_phase,
            target: target.cloned(),
            highlight_opacity,
            label: layout.as_ref().map(|caption| caption.pill),
            screen,
        };
        let mut composed = if layout.is_none() && !self.presentation.heading.turning() {
            render::compose(&frame)
        } else {
            render::compose_at(
                &frame,
                self.presentation.heading.degrees(),
                layout.as_ref().map_or(0.0, |caption| caption.height),
                self.presentation.route.as_ref(),
            )
        };
        if let (Some(text_rect), Some(caption)) = (composed.text_rect, layout.as_ref()) {
            text::draw_label(
                &mut composed.surface,
                &text_rect,
                &caption.lines,
                [1.0, 1.0, 1.0],
                caption.points,
            );
        }
        if let Some(card) = composed.card_rect {
            fade::dim_region(&mut composed.surface, &card, self.presentation.opacity());
        }
        fade::dim_surface(&mut composed.surface, overlay_opacity);
        self.window.raise();
        let _ = self.window.present(
            composed.origin.x as i32,
            composed.origin.y as i32,
            composed.surface.width,
            composed.surface.height,
            &composed.surface.pixels,
        );
        self.window.pump();
    }

    fn clear(&self) {
        let _ = self.window.present(0, 0, 1, 1, &[0u32]);
        self.window.pump();
        self.caret.hide();
    }

    /// Draws frames until the card has finished appearing. Nothing waits
    /// on this - the cursor has already arrived and the action has
    /// already been acknowledged - so a newer control takes it over.
    fn play_reveal(&mut self, target: Option<&Rect>, interrupt: &dyn Fn() -> bool) {
        let frames = animation::Frames::at(self.topology.refresh_hz());
        while self.presentation.reveal.is_playing() {
            self.draw(0.0, target, 0.0);
            if frames.wait_unless(interrupt) == animation::Continuation::Stop {
                return;
            }
        }
        self.draw(0.0, target, 0.0);
    }
}
