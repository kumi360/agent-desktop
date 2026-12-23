use super::{super::motion, Result, pixels, protocol::Desktop, surface::Sprite, unavailable};
use agent_desktop_core::{
    AMBIENT_CURSOR_ID, CURSOR_ANNOUNCE_LEAD_MS, CURSOR_FAREWELL, CURSOR_FAREWELL_HOLD_MS,
    CURSOR_IDLE_REST_MS, CURSOR_INTRO_HOLD_MS, CURSOR_LABEL_REVEAL_MS, CURSOR_NARRATION_HOLD_MS,
    CURSOR_QUIET_REST_MS, CURSOR_REST_FADE_MS, CursorMotion, CursorOverlayControl,
    CursorOverlayStyle, CursorPhase, Point, Rect, place_label,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Scene(BTreeMap<Option<String>, Cursor>);

struct Cursor {
    point: Point,
    style: CursorOverlayStyle,
    dart: Sprite,
    inset: i32,
    caption: Option<Sprite>,
    offset: (f64, f64),
    hide_label: Option<Instant>,
    rest: Option<Instant>,
    hidden: bool,
    asleep: bool,
    reduced: bool,
    index: u64,
}

fn screen(displays: &[Rect], p: &Point) -> (usize, Point) {
    displays
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let x = p.x.clamp(r.x, r.x + r.width - 1.);
            let y = p.y.clamp(r.y, r.y + r.height - 1.);
            (i, Point { x, y }, (x - p.x).hypot(y - p.y))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, p, _)| (i, p))
        .unwrap_or((0, p.clone()))
}

impl Cursor {
    fn new(style: &CursorOverlayStyle, screen: &Rect) -> Result<Self> {
        let (pixels, inset) = pixels::dart(style)?;
        Ok(Self {
            point: Point {
                x: screen.x + screen.width / 2.,
                y: screen.y + screen.height / 2.,
            },
            style: style.clone(),
            dart: Sprite::new(pixels),
            inset,
            caption: None,
            offset: (0., 0.),
            hide_label: None,
            rest: None,
            hidden: false,
            asleep: false,
            reduced: false,
            index: 0,
        })
    }

    fn hide(&mut self) {
        self.dart.hide();
        if let Some(caption) = &mut self.caption {
            caption.hide();
        }
    }

    fn place(&mut self, d: &mut Desktop, screens: &[Rect], p: Point) -> Result<()> {
        let (idx, point) = screen(screens, &p);
        self.point = point;
        if self.hidden || self.asleep {
            return Ok(());
        }
        let monitors = d.displays()?;
        let (output, r) = monitors.get(idx).ok_or_else(unavailable)?;
        let left = |x: f64| (x - r.x).round() as i32;
        let top = |y: f64| (y - r.y).round() as i32;
        self.dart.place(
            d,
            output,
            left(self.point.x) - self.inset,
            top(self.point.y) - self.inset,
        )?;
        if let Some(label) = &mut self.caption {
            let size = (
                f64::from(label.pixels.width),
                f64::from(label.pixels.height),
            );
            let x = (self.point.x + self.offset.0).clamp(r.x, (r.x + r.width - size.0).max(r.x));
            let mut y = self.point.y + self.offset.1;
            if y < r.y || y + size.1 > r.y + r.height {
                y = place_label(&self.point, size, r).y;
            }
            label.place(d, output, left(x), top(y))?;
        }
        d.flush()
    }

    fn label(&mut self, message: Option<&str>, displays: &[Rect], to: &Point) {
        self.caption = None;
        self.hide_label = None;
        if let Some(text) = message
            && let Ok(pixels) = pixels::caption(text, self.style.size(), displays)
        {
            let size = (f64::from(pixels.width), f64::from(pixels.height));
            let landing = place_label(to, size, &displays[screen(displays, to).0]);
            self.offset = (landing.x - to.x, landing.y - to.y);
            self.caption = Some(Sprite::new(pixels));
        }
    }

    fn fade(&mut self, d: &Desktop, show: bool, dart: bool) -> Result<()> {
        let duration = if self.reduced {
            0
        } else if show {
            CURSOR_LABEL_REVEAL_MS
        } else {
            CURSOR_REST_FADE_MS
        };
        motion::frames(duration, |elapsed| {
            let t = if duration == 0 {
                1.
            } else {
                elapsed as f64 / duration as f64
            };
            let value = t * t * (3. - 2. * t);
            let alpha = if show { value } else { 1. - value };
            if dart {
                self.dart.opacity(d, alpha)?;
            }
            if let Some(label) = &mut self.caption {
                label.opacity(d, alpha)?;
            }
            d.flush()
        })
    }

    fn present(
        &mut self,
        d: &mut Desktop,
        screens: &[Rect],
        c: &CursorOverlayControl,
        quiet: bool,
        fresh: bool,
    ) -> Result<()> {
        let instruction = c.instruction();
        let to = instruction
            .map(|i| {
                i.drag_from()
                    .filter(|_| i.phase() == CursorPhase::Drag)
                    .unwrap_or_else(|| i.destination())
            })
            .unwrap_or(&self.point);
        let to = screen(screens, to).1;
        let opening = c.is_enable() && c.session_id() != AMBIENT_CURSOR_ID;
        let narrated = instruction.is_some_and(|i| i.is_narrated());
        let announce = c.is_travel() || opening || narrated;
        if announce || quiet {
            let message = if quiet { None } else { motion::label(c) };
            self.label(message.as_deref(), screens, &to);
        }
        let reveal = announce && self.caption.is_some() && !self.reduced;
        if reveal {
            if let Some(label) = &mut self.caption {
                label.opacity(d, 0.)?;
            }
            if fresh {
                self.dart.opacity(d, 0.)?;
            }
        }
        self.asleep = false;
        self.hidden = false;
        self.place(d, screens, self.point.clone())?;
        if announce && self.caption.is_some() {
            d.sync()?;
            let start = Instant::now();
            if reveal {
                self.fade(d, true, fresh)?;
            }
            let hold = if opening {
                CURSOR_INTRO_HOLD_MS
            } else if c.is_travel() && narrated {
                CURSOR_ANNOUNCE_LEAD_MS
            } else {
                0
            };
            std::thread::sleep(Duration::from_millis(hold).saturating_sub(start.elapsed()));
        }
        if let Some(profile) = c.motion().filter(|_| c.is_travel() && !self.reduced) {
            let path = CursorMotion::shaped_for_displays(
                self.point.clone(),
                to,
                profile,
                self.index,
                screens,
            );
            self.index = self.index.wrapping_add(1);
            motion::frames(path.duration_ms(), |t| {
                self.place(d, screens, path.sample(t))
            })?;
            std::thread::sleep(Duration::from_millis(path.dwell_ms()));
        } else {
            self.place(d, screens, to)?;
        }
        let after = |ms| Instant::now() + Duration::from_millis(ms);
        if self.caption.is_some() {
            self.hide_label = Some(after(CURSOR_NARRATION_HOLD_MS));
        }
        self.rest = if c.session_id() == AMBIENT_CURSOR_ID {
            Some(after(CURSOR_IDLE_REST_MS))
        } else if quiet {
            Some(after(if c.is_travel() {
                2500
            } else {
                CURSOR_QUIET_REST_MS
            }))
        } else {
            None
        };
        Ok(())
    }
}

impl Scene {
    pub fn expire(&mut self, d: &mut Desktop, mut end: Instant) -> Result<Instant> {
        for cursor in self.0.values_mut() {
            if let Some(expiry) = cursor.hide_label {
                if Instant::now() >= expiry {
                    if !cursor.hidden {
                        cursor.fade(d, false, false)?;
                    }
                    cursor.caption = None;
                    cursor.hide_label = None;
                } else {
                    end = end.min(expiry);
                }
            }
            if let Some(rest) = cursor.rest {
                if Instant::now() >= rest {
                    if !cursor.hidden {
                        cursor.fade(d, false, true)?;
                    }
                    cursor.hide();
                    cursor.dart.opacity(d, 1.)?;
                    cursor.asleep = true;
                    cursor.rest = None;
                } else {
                    end = end.min(rest);
                }
            }
        }
        d.flush()?;
        Ok(end)
    }
    pub fn apply(
        &mut self,
        d: &mut Desktop,
        c: &CursorOverlayControl,
        quiet: bool,
        reduced: bool,
    ) -> Result<()> {
        let screens: Vec<_> = d.displays()?.into_iter().map(|(_, r)| r).collect();
        if c.is_disable() {
            if let Some(cursor) = self.0.values_mut().find(|p| !p.hidden && !p.asleep) {
                let session = c.session_id();
                let done = !quiet
                    && session != AMBIENT_CURSOR_ID
                    && agent_desktop_core::session::read_manifest(session)
                        .ok()
                        .flatten()
                        .is_some_and(|m| m.ended_at.is_some());
                cursor.reduced = reduced;
                cursor.label(
                    done.then_some(CURSOR_FAREWELL),
                    &screens,
                    &cursor.point.clone(),
                );
                if cursor.caption.is_some() {
                    cursor.place(d, &screens, cursor.point.clone())?;
                    std::thread::sleep(Duration::from_millis(CURSOR_FAREWELL_HOLD_MS));
                }
                cursor.fade(d, false, true)?;
            }
            self.0.clear();
            return Ok(());
        }
        if c.is_transient() {
            for (key, cursor) in &mut self.0 {
                if c.agent_id().is_some() && c.agent_id() != key.as_deref() {
                    continue;
                }
                cursor.hidden = c.is_hide();
                if cursor.hidden {
                    cursor.hide();
                } else {
                    cursor.place(d, &screens, cursor.point.clone())?;
                }
            }
            return Ok(());
        }
        if c.instruction()
            .is_some_and(|i| matches!(i.phase(), CursorPhase::Caret | CursorPhase::CaretFollow))
        {
            return Ok(());
        }
        let style = c.style().ok_or_else(unavailable)?;
        let key = c.agent_id().map(str::to_owned);
        let fresh = !self.0.contains_key(&key);
        let cursor = match self.0.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(Cursor::new(style, &screens[0])?)
            }
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
        };
        if cursor.style != *style {
            let (bitmap, inset) = pixels::dart(style)?;
            cursor.style = style.clone();
            cursor.dart = Sprite::new(bitmap);
            cursor.inset = inset;
        }
        cursor.reduced = reduced;
        cursor.present(d, &screens, c, quiet, fresh)
    }
}
