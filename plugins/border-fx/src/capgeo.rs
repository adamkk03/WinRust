//! Where a window's standard (system-drawn) title bar and caption buttons are, from what Windows reports. Pure, tested.
//!
//! A standard title bar is non-client area: the client area starts below it (or below the menu bar). An app that draws
//! its own top bar (Chrome, Terminal, VS Code, Paint.NET, Steam, Discord, WinRust Settings) extends its client area to
//! the top of the frame, so the gap is ~0 px and BorderFX leaves its title bar alone.

use crate::geometry::Rect;

const WS_CAPTION: u32 = 0x00C0_0000;
const MIN_HEIGHT: f32 = 16.0;
const MAX_HEIGHT: f32 = 64.0;

/// What Windows reports about a window's frame, all in screen px.
#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub style: u32,
    pub frame: Rect,
    pub client_top: i32,
    pub menu_top: Option<i32>,
    pub buttons: [Rect; 3],
    pub scale: f32,
    pub maximized: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Geo {
    /// The title bar, screen px: flush on maximized windows, or 1 px inset on top/left/right (inside border overlap) when bordered.
    pub bar: Rect,
    /// The right part of the bar that holds the caption buttons, screen px.
    pub buttons: Rect,
    /// Each button's x range relative to `buttons.left`, in the order minimize, maximize, close.
    pub slots: [Option<(i32, i32)>; 3],
    /// Side/top inset from `frame` (1 when bordered, 0 when maximized).
    pub side_inset: i32,
    /// Original measured total width of the button group, preserved across thin-then-wide resizes so buttons never
    /// stay permanently truncated after shrinking a window narrow.
    pub group_w: i32,
}

impl Geo {
    /// The bar without the buttons part: where title icon + text live.
    pub fn title(&self) -> Rect {
        Rect { right: self.buttons.left, ..self.bar }
    }

    /// Which button (0 minimize, 1 maximize, 2 close) is at `x` px from `buttons.left`.
    pub fn slot_at(&self, x: i32) -> Option<usize> {
        self.slots.iter().position(|s| s.is_some_and(|(a, b)| x >= a && x < b))
    }

    /// Recomputes the title bar for a new frame arithmetically without sending `WM_GETTITLEBARINFOEX`.
    pub fn for_frame(&self, frame: Rect) -> Geo {
        let s = self.side_inset;
        let top = frame.top + s;
        let dy = top - self.bar.top;
        let bar = Rect { left: frame.left + s, top, right: frame.right - s, bottom: self.bar.bottom + dy };
        let buttons = Rect { left: (bar.right - self.group_w).max(bar.left), ..bar };
        Geo { bar, buttons, slots: self.slots, side_inset: s, group_w: self.group_w }
    }
}

/// The title bar of a window with a standard one, `None` for an app that draws its own (or has none).
pub fn geo(i: &Inputs) -> Option<Geo> {
    let [min, max, close] = i.buttons;
    if i.style & WS_CAPTION != WS_CAPTION || close.is_empty() {
        return None;
    }
    let side = if i.maximized { 0 } else { 1 };
    let top = i.frame.top + side;
    let bottom = i.menu_top.unwrap_or(i.client_top);
    let h = (bottom - top) as f32;
    if h < MIN_HEIGHT * i.scale || h > MAX_HEIGHT * i.scale {
        return None;
    }
    let bar = Rect { left: i.frame.left + side, top, right: i.frame.right - side, bottom };
    // Maximized Win10 frames can report close.right shifted by the ~8px off-screen resize border.
    let tol = (if i.maximized { 12.0 } else { 4.0 } * i.scale) as i32;
    if (close.right - i.frame.right).abs() > tol {
        return None;
    }
    let left = [min, max, close].iter().filter(|r| !r.is_empty()).map(|r| r.left).min()?.max(bar.left);
    let buttons = Rect { left, ..bar };
    let group_w = (bar.right - left).max(1);
    let slot = |r: Rect| (!r.is_empty()).then(|| (r.left.max(left) - left, r.right.min(bar.right) - left));
    Some(Geo { bar, buttons, slots: [slot(min), slot(max), slot(close)], side_inset: side, group_w })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    fn winforms() -> Inputs {
        Inputs {
            style: 0x16CF_0000,
            frame: r(384, 250, 1166, 691),
            client_top: 289,
            menu_top: None,
            buttons: [r(988, 251, 1048, 289), r(1048, 251, 1107, 289), r(1106, 251, 1166, 289)],
            scale: 1.25,
            maximized: false,
        }
    }

    #[test]
    fn a_standard_title_bar_is_found_with_its_buttons() {
        let g = geo(&winforms()).unwrap();
        assert_eq!(g.bar, r(385, 251, 1165, 289));
        assert_eq!(g.buttons, r(988, 251, 1165, 289));
        assert_eq!(g.group_w, 177);
        assert_eq!(g.slots, [Some((0, 60)), Some((60, 119)), Some((118, 177))]);
        assert_eq!(g.title(), r(385, 251, 988, 289));
        assert_eq!(g.slot_at(10), Some(0));
        assert_eq!(g.slot_at(130), Some(2));
        assert_eq!(g.slot_at(500), None);
    }

    #[test]
    fn shrinking_very_thin_and_growing_back_restores_full_buttons() {
        let g = geo(&winforms()).unwrap();
        let thin = g.for_frame(r(384, 250, 480, 691)); // bar width 94 < group_w 177
        assert_eq!(thin.buttons.width(), 94);
        assert_eq!(thin.group_w, 177, "original group_w preserved");
        let back = thin.for_frame(r(384, 250, 1166, 691));
        assert_eq!(back.buttons, g.buttons, "buttons restore full width when widened back");
    }

    #[test]
    fn maximized_window_title_bar_is_flush_with_screen_edges() {
        let i = Inputs {
            frame: r(0, 0, 1920, 1200),
            client_top: 38,
            buttons: [r(1736, 0, 1796, 38), r(1796, 0, 1855, 38), r(1855, 0, 1912, 38)],
            maximized: true,
            ..winforms()
        };
        let g = geo(&i).unwrap();
        assert_eq!(g.bar, r(0, 0, 1920, 38));
        assert_eq!(g.side_inset, 0);
    }

    #[test]
    fn an_app_that_draws_its_own_top_bar_is_left_alone() {
        let i = Inputs { frame: r(377, 153, 1607, 1133), client_top: 153, buttons: [r(1428, 154, 1488, 191), r(1488, 154, 1547, 191), r(1547, 154, 1607, 191)], ..winforms() };
        assert_eq!(geo(&i), None);
    }

    #[test]
    fn the_menu_bar_stays_visible() {
        let i = Inputs { client_top: 310, menu_top: Some(289), ..winforms() };
        assert_eq!(geo(&i).unwrap().bar.bottom, 289);
    }

    #[test]
    fn no_caption_style_or_no_close_button_means_no_title_bar() {
        assert_eq!(geo(&Inputs { style: 0x8000_0000, ..winforms() }), None);
        let mut i = winforms();
        i.buttons[2] = Rect::default();
        assert_eq!(geo(&i), None);
    }

    #[test]
    fn a_close_only_dialog_has_one_slot() {
        let mut i = winforms();
        i.buttons[0] = Rect::default();
        i.buttons[1] = Rect::default();
        let g = geo(&i).unwrap();
        assert_eq!(g.slots, [None, None, Some((0, 59))]);
    }

    #[test]
    fn for_frame_keeps_the_buttons_at_the_right_edge_without_requerying() {
        let g = geo(&winforms()).unwrap();
        let wider = g.for_frame(r(384, 250, 1366, 791));
        assert_eq!(wider.bar.top, g.bar.top);
        assert_eq!(wider.bar.bottom, g.bar.bottom);
        assert_eq!(wider.bar.right, 1365);
        assert_eq!(wider.bar.right - wider.buttons.left, g.group_w);
        assert_eq!(wider.slots, g.slots);
    }

    #[test]
    fn for_frame_follows_a_move_too() {
        let g = geo(&winforms()).unwrap();
        let moved = g.for_frame(r(484, 350, 1266, 791));
        assert_eq!(moved.bar.left, 485);
        assert_eq!(moved.bar.top, 351);
    }
}
