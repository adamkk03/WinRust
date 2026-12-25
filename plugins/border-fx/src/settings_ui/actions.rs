//! State transitions, live tracker snapshot, and config-file launch for the settings window.

use super::layout::{Hit, LiveInfo, StepperId, SwatchRole};
use crate::presets::PRESETS;
use crate::settings::{
    BLUR_RANGE, BTN_HEIGHT_RANGE, BTN_MARGIN_RANGE, BTN_RADIUS_RANGE, BTN_SPACING_RANGE, BTN_WIDTH_RANGE,
    RADIUS_RANGE, STRENGTH_RANGE, Settings, TOGGLES, WIDTH_RANGE,
};
use crate::store;
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Captures live tracked apps + hooked state from the tracker so the Injection card stays accurate in real time.
pub(super) fn snapshot_live(s: &Settings) -> LiveInfo {
    #[cfg(feature = "inject")]
    {
        let mut info = LiveInfo::default();
        crate::hook::with_tracker(|t| {
            let (dll_ok, hooked_count, running) = t.inject_snapshot();
            info.dll_ok = dll_ok;
            info.hooked_count = hooked_count;
            let mut apps: Vec<super::layout::AppRow> = running
                .into_iter()
                .map(|(exe, hooked, blocked)| {
                    let allowed = s.inject_allow_exe.iter().any(|a| a == &exe);
                    super::layout::AppRow { exe, hooked, allowed, blocked }
                })
                .collect();
            for exe in &s.inject_allow_exe {
                if !apps.iter().any(|a| &a.exe == exe) {
                    let blocked = crate::inject::protected::is_protected_exe(exe);
                    apps.push(super::layout::AppRow { exe: exe.clone(), hooked: false, allowed: true, blocked });
                }
            }
            apps.sort_by(|a, b| a.exe.cmp(&b.exe));
            info.apps = apps;
        });
        info
    }
    #[cfg(not(feature = "inject"))]
    {
        let _ = s;
        LiveInfo::default()
    }
}

pub(super) fn open_config_file(hwnd: HWND, s: &Settings) {
    store::save(s);
    if let Some(p) = store::path() {
        let verb = wide("open");
        let file = wide(&p.to_string_lossy());
        unsafe { ShellExecuteW(hwnd, verb.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    }
}

fn step_auto(cur: u32, delta: i32, min_nz: u32, max: u32, seed: u32, step: u32) -> u32 {
    if delta > 0 {
        if cur == 0 { seed } else { (cur + step).min(max) }
    } else if cur <= min_nz {
        0
    } else {
        cur.saturating_sub(step).max(min_nz)
    }
}

pub(super) fn apply_hit(s: &mut Settings, hit: Hit) {
    match hit {
        Hit::Toggle(i) => {
            let v = !TOGGLES[i].read(s);
            TOGGLES[i].write(s, v);
        }
        Hit::Step(id, d) => match id {
            StepperId::BorderWidth => s.width = (s.width as i32 + d).clamp(WIDTH_RANGE.0 as i32, WIDTH_RANGE.1 as i32) as u32,
            StepperId::BorderRadius => s.radius = (s.radius as i32 + d).clamp(RADIUS_RANGE.0 as i32, RADIUS_RANGE.1 as i32) as u32,
            StepperId::Blur => s.blur = (s.blur as i32 + d * 2).clamp(BLUR_RANGE.0 as i32, BLUR_RANGE.1 as i32) as u32,
            StepperId::Strength => s.strength = (s.strength as i32 + d * 10).clamp(STRENGTH_RANGE.0 as i32, STRENGTH_RANGE.1 as i32) as u32,
            StepperId::BtnWidth => s.btn.width = step_auto(s.btn.width, d, 16, BTN_WIDTH_RANGE.1, 28, 2),
            StepperId::BtnHeight => s.btn.height = step_auto(s.btn.height, d, 12, BTN_HEIGHT_RANGE.1, 20, 2),
            StepperId::BtnSpacing => s.btn.spacing = (s.btn.spacing as i32 + d).clamp(BTN_SPACING_RANGE.0 as i32, BTN_SPACING_RANGE.1 as i32) as u32,
            StepperId::BtnRadius => s.btn.radius = (s.btn.radius as i32 + d).clamp(BTN_RADIUS_RANGE.0 as i32, BTN_RADIUS_RANGE.1 as i32) as u32,
            StepperId::BtnMargin => s.btn.margin = (s.btn.margin as i32 + d).clamp(BTN_MARGIN_RANGE.0 as i32, BTN_MARGIN_RANGE.1 as i32) as u32,
        },
        Hit::Swatch(role, rgb) => match role {
            SwatchRole::Active => { s.active_color = rgb; s.follow_style = false; }
            SwatchRole::Secondary => { s.secondary_color = rgb; s.aurora = false; }
            SwatchRole::Inactive => { s.inactive_color = rgb; s.follow_style = false; }
        },
        Hit::Theme(i) => if let Some(&p) = PRESETS.get(i) { p.apply(s); },
        Hit::Effect(e) => {
            s.effect = e;
            if e != crate::config::Effect::Solid { s.follow_style = false; }
        }
        Hit::ButtonStyle(bs) => {
            s.button_style = bs;
            if bs == crate::config::ButtonStyle::Mac {
                s.btn = crate::config::ButtonMetrics { width: 14, height: 14, spacing: 8, radius: 7, margin: 11 };
            } else {
                s.btn = s.button_layout.preset();
            }
        }
        Hit::ButtonLayout(bl) => {
            s.button_layout = bl;
            s.btn = bl.preset();
        }
        Hit::SaveBtnPreset => s.saved_btn = Some(s.btn),
        Hit::LoadBtnPreset => if let Some(b) = s.saved_btn { s.btn = b; },
        #[cfg(feature = "inject")]
        Hit::AppToggle(exe) => s.toggle_inject_exe(&exe),
        Hit::Reset => *s = Settings::default(),
        Hit::OpenFile => {}
    }
}
