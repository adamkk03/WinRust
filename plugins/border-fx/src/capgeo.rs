//! Where a window's standard (system-drawn) title bar and caption buttons are, from what Windows reports. Pure, tested.
//!
//! A standard title bar is non-client area: the client area starts below it (or below the menu bar). An app that draws
//! its own top bar (Chrome, Terminal, VS Code, Paint.NET) extends its client area to the top of the frame, so the gap is
//! about 0 px and BorderFX leaves it alone.

use crate::geometry::Rect;

const WS_CAPTION: u32 = 0x00C0_0000;

/// A standard title bar is 16..64 logical px tall; anything else is not one.
const MIN_HEIGHT: f32 = 16.0;
const MAX_HEIGHT: f32 = 64.0;

/// What Windows reports about a window's frame, all in screen px.
#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub style: u32,
    /// The visible frame (DWMWA_EXTENDED_FRAME_BOUNDS).
    pub frame: Rect,
    /// The top of the client area.
    pub client_top: i32,
    /// The top of the menu bar, when the window has one (it sits between the title bar and the client area).
    pub menu_top: Option<i32>,
    /// The minimize, maximize and close buttons (WM_GETTITLEBARINFOEX); empty = the window has no such button.
    pub buttons: [Rect; 3],
    /// Monitor DPI / 96.
    pub scale: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Geo {
    /// The title bar, screen px: inside the 1 px the border ring covers, from the frame top to the client (or menu) top.
    pub bar: Rect,
    /// The right part of the bar that holds the caption buttons, screen px.
    pub buttons: Rect,
    /// Each button's x range relative to `buttons.left`, in the order minimize, maximize, close.
    pub slots: [Option<(i32, i32)>; 3],
}

impl Geo {
    /// The bar without the buttons part: what the click-through title layer covers.
    pub fn title(&self) -> Rect {
        Rect { right: self.buttons.left, ..self.bar }
    }

    /// Which button (0 minimize, 1 maximize, 2 close) is at `x` px from `buttons.left`.
    pub fn slot_at(&self, x: i32) -> Option<usize> {
        self.slots.iter().position(|s| s.is_some_and(|(a, b)| x >= a && x < b))
    }

    /// The same geometry moved by `dx`, `dy` (a window that moved without changing size).
    pub fn shifted(&self, dx: i32, dy: i32) -> Geo {
        let m = |r: Rect| Rect { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
        Geo { bar: m(self.bar), buttons: m(self.buttons), slots: self.slots }
    }

    /// This title bar recomputed for a new frame WITHOUT asking the app again. The caption buttons stay the same size,
    /// pinned to the right edge (as every standard title bar lays them out), and the title fills the rest. Used during
    /// a resize so a blocking WM_GETTITLEBARINFOEX is not sent on every size change -- only the height change (rare
    /// during a drag) forces a real re-query by the caller.
    pub fn for_frame(&self, frame: Rect) -> Geo {
        let dy = frame.top + 1 - self.bar.top;
        let group_w = self.bar.right - self.buttons.left; // buttons' total width, kept constant
        let bar = Rect { left: frame.left + 1, top: frame.top + 1, right: frame.right - 1, bottom: self.bar.bottom + dy };
        let buttons = Rect { left: (bar.right - group_w).max(bar.left), ..bar };
        Geo { bar, buttons, slots: self.slots }
    }
}

/// The title bar of a window with a standard one, `None` for an app that draws its own (or has none).
pub fn geo(i: &Inputs) -> Option<Geo> {
    let [min, max, close] = i.buttons;
    if i.style & WS_CAPTION != WS_CAPTION || close.is_empty() {
        return None;
    }
    let top = i.frame.top + 1;
    let bottom = i.menu_top.unwrap_or(i.client_top);
    let h = (bottom - top) as f32;
    if h < MIN_HEIGHT * i.scale || h > MAX_HEIGHT * i.scale {
        return None;
    }
    let bar = Rect { left: i.frame.left + 1, top, right: i.frame.right - 1, bottom };
    // the close button must be at the frame's right edge: otherwise this is not the system-drawn caption
    if (close.right - i.frame.right).abs() > (4.0 * i.scale) as i32 {
        return None;
    }
    let left = [min, max, close].iter().filter(|r| !r.is_empty()).map(|r| r.left).min()?.max(bar.left);
    let buttons = Rect { left, ..bar };
    let slot = |r: Rect| (!r.is_empty()).then(|| (r.left.max(left) - left, r.right.min(bar.right) - left));
    Some(Geo { bar, buttons, slots: [slot(min), slot(max), slot(close)] })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// A WinForms window at 125 %, as measured on Windows 10 22H2.
    fn winforms() -> Inputs {
        Inputs {
            style: 0x16CF_0000,
            frame: r(384, 250, 1166, 691),
            client_top: 289,
            menu_top: None,
            buttons: [r(988, 251, 1048, 289), r(1048, 251, 1107, 289), r(1106, 251, 1166, 289)],
            scale: 1.25,
        }
    }

    #[test]
    fn a_standard_title_bar_is_found_with_its_buttons() {
        let g = geo(&winforms()).unwrap();
        assert_eq!(g.bar, r(385, 251, 1165, 289));
        assert_eq!(g.buttons, r(988, 251, 1165, 289));
        assert_eq!(g.slots, [Some((0, 60)), Some((60, 119)), Some((118, 177))]);
        assert_eq!(g.title(), r(385, 251, 988, 289));
        assert_eq!(g.slot_at(10), Some(0));
        assert_eq!(g.slot_at(130), Some(2));
        assert_eq!(g.slot_at(500), None);
    }

    #[test]
    fn an_app_that_draws_its_own_top_bar_is_left_alone() {
        // Paint.NET: the client area starts at the frame top, its tabs live in the title bar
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
    fn moving_keeps_the_shape() {
        let g = geo(&winforms()).unwrap();
        let m = g.shifted(10, -5);
        assert_eq!(m.bar, r(395, 246, 1175, 284));
        assert_eq!(m.slots, g.slots);
    }

    #[test]
    fn for_frame_keeps_the_buttons_at_the_right_edge_without_requerying() {
        let g = geo(&winforms()).unwrap();
        let group_w = g.bar.right - g.buttons.left;
        // the window is dragged wider and taller-at-the-bottom (same top): new frame right +200, bottom +100
        let wider = g.for_frame(r(384, 250, 1366, 791));
        assert_eq!(wider.bar.top, g.bar.top, "same title-bar top");
        assert_eq!(wider.bar.bottom, g.bar.bottom, "title-bar height unchanged");
        assert_eq!(wider.bar.right, 1365);
        assert_eq!(wider.bar.right - wider.buttons.left, group_w, "button group keeps its width");
        assert_eq!(wider.slots, g.slots, "slots are relative to buttons.left, so they stay");
    }

    #[test]
    fn for_frame_follows_a_move_too() {
        let g = geo(&winforms()).unwrap();
        let moved = g.for_frame(r(484, 350, 1266, 791));
        assert_eq!(moved.bar.left, 485);
        assert_eq!(moved.bar.top, 351);
    }
}
