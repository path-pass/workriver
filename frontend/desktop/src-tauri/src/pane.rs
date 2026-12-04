//! Where the window's views are (client.md 2, decision 146): the page above, the terminal's
//! pane docked along the window's bottom edge, full width. Collapsed, the pane is a bar; open,
//! it has the height it was given, clamped to the window so that the page keeps some room.

/// The collapsed pane's height, in logical pixels: the bar with the button that opens it.
pub const BAR: f64 = 28.0;
/// The least height the page keeps above an open pane.
pub const LEAST_PAGE: f64 = 120.0;

/// The pane: collapsed to its bar, or open at a height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pane {
    Collapsed,
    Open(f64),
}

/// A view's frame in the window, in logical pixels from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The frames of the page (or the `service` view in its place) and of the terminal's pane in
/// a window of `w` by `h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frames {
    pub page: Rect,
    pub terminal: Rect,
}

/// The two frames for `pane` in a window of `w` by `h`: an open pane is at least the bar and
/// leaves the page [`LEAST_PAGE`] when the window has it; nothing is ever taller than the
/// window.
pub fn frames(w: f64, h: f64, pane: Pane) -> Frames {
    let (w, h) = (w.max(0.0), h.max(0.0));
    let wanted = match pane {
        Pane::Collapsed => BAR,
        Pane::Open(t) if t.is_finite() => t.clamp(BAR, (h - LEAST_PAGE).max(BAR)),
        Pane::Open(_) => BAR,
    };
    let t = wanted.min(h);
    Frames { page: Rect { x: 0.0, y: 0.0, w, h: h - t }, terminal: Rect { x: 0.0, y: h - t, w, h: t } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collapsed_pane_is_the_bar_at_the_bottom() {
        let f = frames(1000.0, 700.0, Pane::Collapsed);
        assert_eq!(f.page, Rect { x: 0.0, y: 0.0, w: 1000.0, h: 700.0 - BAR });
        assert_eq!(f.terminal, Rect { x: 0.0, y: 700.0 - BAR, w: 1000.0, h: BAR });
    }

    #[test]
    fn an_open_pane_is_clamped_to_the_window() {
        assert_eq!(frames(1000.0, 700.0, Pane::Open(300.0)).terminal.h, 300.0);
        assert_eq!(frames(1000.0, 700.0, Pane::Open(5000.0)).terminal.h, 700.0 - LEAST_PAGE);
        assert_eq!(frames(1000.0, 700.0, Pane::Open(1.0)).terminal.h, BAR);
        assert_eq!(frames(1000.0, 700.0, Pane::Open(f64::NAN)).terminal.h, BAR);
        // A window lower than the bar: nothing is taller than the window.
        let f = frames(1000.0, 10.0, Pane::Open(300.0));
        assert_eq!((f.page.h, f.terminal.h), (0.0, 10.0));
    }
}
