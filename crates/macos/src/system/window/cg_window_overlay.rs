use super::{int_field, rect_field, window_dictionaries};
use agent_desktop_core::Rect;

/// On-screen surface geometry in front-to-back order, without window titles.
pub(in crate::system) struct SurfaceFrame {
    pub pid: i32,
    pub number: i64,
    pub bounds: Rect,
}

pub(in crate::system) fn overlay_surfaces(screen: Rect) -> Option<Vec<SurfaceFrame>> {
    use core_graphics::window::{
        kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly,
    };
    let own_pid = std::process::id() as i32;
    let mut surfaces = Vec::new();
    for window in
        window_dictionaries(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements)
            .ok()?
    {
        let pid = i32::try_from(int_field(&window, "kCGWindowOwnerPID")?).ok()?;
        if pid == own_pid || int_field(&window, "kCGWindowLayer")? < 0 {
            continue;
        }
        let bounds = rect_field(&window, "kCGWindowBounds")?.validate().ok()?;
        if crate::tree::element_bounds::intersect_rects(bounds, screen).is_some() {
            surfaces.push(SurfaceFrame {
                pid,
                number: int_field(&window, "kCGWindowNumber")?,
                bounds,
            });
        }
    }
    Some(surfaces)
}
