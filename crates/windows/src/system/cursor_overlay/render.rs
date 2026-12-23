//! One frame: where the follower surface sits, and what is on it.
//!
//! Pure apart from the label's text, which the caller measures beforehand
//! and draws afterwards onto the pill this composes. Keeping the composition itself free of
//! Win32 is what lets the whole visual layer be asserted without a desktop.

use agent_desktop_core::{CursorLook, CursorOverlayStyle, LabelPill, Point, Rect, place_label};

use super::raster::{self, Surface, SurfaceMapping};
use super::{cursor_image, geometry, rounded};

/// Everything a frame needs, resolved from the control and the clock before
/// any pixel is touched.
pub(crate) struct Frame<'a> {
    pub(crate) tip: Point,
    pub(crate) style: &'a CursorOverlayStyle,
    pub(crate) ripple_phase: f64,
    pub(crate) target: Option<Rect>,
    pub(crate) highlight_opacity: f64,
    /// The label's pill, sized to its measured text, when there is a label.
    pub(crate) label: Option<LabelPill>,
    pub(crate) screen: Rect,
}

pub(crate) struct Composed {
    pub(crate) origin: Point,
    pub(crate) surface: Surface,
    /// Where the label's text goes, in surface coordinates, when there is
    /// one. The caller draws into it and then forces it opaque, which is the
    /// only region GDI is allowed to touch.
    pub(crate) text_rect: Option<Rect>,
    /// The whole card and its shadow, in surface coordinates, when there is
    /// one. The text rectangle above is only its interior; a caller fading
    /// the card in has to dim the pill and its shadow with the text, or the
    /// card arrives already drawn with only its writing catching up.
    pub(crate) card_rect: Option<Rect>,
}

/// How far the text rectangle stays inside the pill's top and bottom edges.
/// GDI's text is copied in at full opacity across that whole rectangle, so it
/// has to lie where the rounded body is already opaque.
const TEXT_VERTICAL_INSET: f64 = 2.0;

pub(crate) fn compose(frame: &Frame<'_>) -> Composed {
    compose_at(frame, super::codex::Heading::default().degrees(), 0.0, None)
}

/// Keep the offset chosen at the destination for the whole glide when it
/// fits. Pin the card to the work area during crossings and clear the tip.
fn card_position(frame: &Frame<'_>, size: (f64, f64), route: Option<&(Point, Point)>) -> Rect {
    let tip = &frame.tip;
    let area = &frame.screen;
    let Some((from, to)) = route else {
        return place_label(tip, size, area);
    };
    let mut card = place_label(to, size, area);
    let right = area.x + area.width;
    let bottom = area.y + area.height;
    let gap = 30.0_f64.max(18.0 * frame.style.size());
    let before = from.y.min(to.y) - gap - card.height >= area.y;
    let after = from.y.max(to.y) + gap + card.height <= bottom;
    let prefer_above = (before || card.y < to.y) && !after;
    let above = tip.y - gap - card.height;
    let below = tip.y + gap;
    card.x = (card.x + tip.x - to.x).clamp(area.x, (right - card.width).max(area.x));
    card.y = if above >= area.y && (prefer_above || below + card.height > bottom) {
        above
    } else {
        below.clamp(area.y, (bottom - card.height).max(area.y))
    };
    card
}

pub(super) fn compose_at(
    frame: &Frame<'_>,
    heading: f64,
    text_height: f64,
    route: Option<&(Point, Point)>,
) -> Composed {
    let scale = frame.style.size();
    let image = frame.style.image().and_then(|image| {
        let decoded = cursor_image::decoded(image)?;
        let rect = cursor_image::image_rect(&frame.tip, image, &decoded, scale);
        Some((decoded, rect))
    });
    let label_rect = frame.label.map(|pill| {
        let (width, height) = pill.size();
        card_position(frame, (width, height.max(text_height + 8.0 * scale)), route)
    });
    let card_bounds = label_rect
        .map(|rect| geometry::union_of(&rect, &geometry::label_shadow_rect(&rect, scale)));
    let highlighted = frame
        .target
        .as_ref()
        .filter(|_| frame.style.highlight() && frame.highlight_opacity > 0.0);
    let highlight_rect = highlighted.map(|target| geometry::highlight_rect(target, scale));

    let mut bounds = geometry::follower_rect(
        &frame.tip,
        scale,
        card_bounds.as_ref(),
        highlight_rect.as_ref(),
    );
    if let Some((_, rect)) = &image {
        bounds = geometry::union_of(&bounds, rect);
    }
    let mapping = SurfaceMapping {
        origin: Point {
            x: bounds.x.floor(),
            y: bounds.y.floor(),
        },
        scale,
    };
    let Some(mut surface) =
        surface_extent(&bounds).and_then(|(width, height)| Surface::try_transparent(width, height))
    else {
        return Composed {
            origin: mapping.origin,
            surface: Surface::empty(),
            text_rect: None,
            card_rect: None,
        };
    };

    if let Some(highlight) = highlighted {
        rounded::draw_highlight(
            &mut surface,
            &mapping,
            highlight,
            frame.highlight_opacity,
            frame.style.accent_rgb(),
        );
    }
    let codex = image.is_none() && frame.style.look() == CursorLook::Codex;
    if frame.style.ripple() && !codex {
        raster::draw_ripple(
            &mut surface,
            &mapping,
            &frame.tip,
            frame.ripple_phase,
            frame.style.accent_rgb(),
        );
    }

    let card_rect = card_bounds.map(|card| mapping.to_local(&card));
    let text_rect = label_rect.zip(frame.label).map(|(rect, pill)| {
        let local = mapping.to_local(&rect);
        rounded::draw_label_pill(&mut surface, &local, scale);
        let available = (local.height - TEXT_VERTICAL_INSET * 2.0 * scale).max(0.0);
        let block = if text_height > 0.0 {
            text_height.min(available)
        } else {
            available
        };
        let line = pill.within(local.width).text_frame(block);
        Rect {
            x: local.x + line.x,
            y: local.y + (local.height - block) * 0.5,
            ..line
        }
    });

    match &image {
        Some((decoded, rect)) => cursor_image::draw_image(&mut surface, &mapping, rect, decoded),
        None if codex => super::codex::draw(
            &mut surface,
            &mapping,
            &frame.tip,
            heading,
            if frame.style.ripple() {
                frame.ripple_phase
            } else {
                0.0
            },
        ),
        None => raster::draw_glyph(
            &mut surface,
            &mapping,
            &frame.tip,
            frame.style.fill_rgb(),
            frame.style.rim_rgb(),
        ),
    }

    Composed {
        origin: mapping.origin,
        surface,
        text_rect,
        card_rect,
    }
}

fn surface_extent(bounds: &Rect) -> Option<(i32, i32)> {
    let extent = |value: f64| {
        let pixels = value.ceil();
        (pixels.is_finite() && (0.0..f64::from(i32::MAX)).contains(&pixels))
            .then(|| pixels as i32 + 1)
    };
    Some((extent(bounds.width)?, extent(bounds.height)?))
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
