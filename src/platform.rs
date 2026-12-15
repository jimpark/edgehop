//! Cursor position and desktop bounds: the only code that differs per OS.

use crate::config::Edge;

/// Bounding box of all displays. `right` and `bottom` are exclusive.
pub struct Desktop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Desktop {
    /// Whether the cursor is touching the outer `edge` of the desktop.
    /// The cursor can't leave the desktop, so on the right it stops at
    /// `right - 1`; allow one unit on every side.
    pub fn touches(&self, edge: Edge, (x, y): (f64, f64)) -> bool {
        match edge {
            Edge::Left => x < self.left + 1.0,
            Edge::Right => x >= self.right - 1.0,
            Edge::Top => y < self.top + 1.0,
            Edge::Bottom => y >= self.bottom - 1.0,
        }
    }
}

#[cfg(windows)]
pub fn cursor_and_desktop() -> Option<((f64, f64), Desktop)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    // SAFETY: plain Win32 queries with a valid out-pointer.
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN) as f64;
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN) as f64;
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f64;
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f64;
        Some((
            (p.x as f64, p.y as f64),
            Desktop {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
        ))
    }
}

#[cfg(target_os = "macos")]
pub fn cursor_and_desktop() -> Option<((f64, f64), Desktop)> {
    use core_graphics::display::CGDisplay;
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    // Global display coordinates: origin at the top left of the main display.
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let p = CGEvent::new(source).ok()?.location();

    let mut desktop: Option<Desktop> = None;
    for id in CGDisplay::active_displays().ok()? {
        let b = CGDisplay::new(id).bounds();
        let (l, t) = (b.origin.x, b.origin.y);
        let (r, bt) = (l + b.size.width, t + b.size.height);
        desktop = Some(match desktop {
            None => Desktop {
                left: l,
                top: t,
                right: r,
                bottom: bt,
            },
            Some(d) => Desktop {
                left: d.left.min(l),
                top: d.top.min(t),
                right: d.right.max(r),
                bottom: d.bottom.max(bt),
            },
        });
    }
    Some(((p.x, p.y), desktop?))
}

/// Keep macOS from slowing edgehop while its window is closed or covered.
///
/// App Nap throttles the timers of apps with no visible window, so the
/// watcher's 15 ms poll could stretch to seconds and miss the cursor at an
/// edge. An app bundle can turn App Nap off in Info.plist, but a program run
/// from Terminal has no Info.plist, so ask at run time. Idle sleep stays
/// allowed. The activity lasts until the process exits.
#[cfg(target_os = "macos")]
pub fn prevent_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Watching for the cursor at a screen edge"),
    );
    std::mem::forget(activity);
}

#[cfg(not(target_os = "macos"))]
pub fn prevent_app_nap() {}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn cursor_and_desktop() -> Option<((f64, f64), Desktop)> {
    None
}
