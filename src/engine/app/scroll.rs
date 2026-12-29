//! --scroll, and the keys that scroll: by UI Automation, which moves neither the focus nor the mouse. A window that offers nothing of that gets the
//! messages of its scroll bar, or of a wheel.

use super::desk::is_chrome;
use super::input::QUIET;
use super::place::{after, as_counted_by, middle, window_at};
use super::steps::in_use;
use super::uia::{all, found, uia, Control};
use super::{fail, App};
use crate::engine::run::Stop;
use crate::engine::text::{norm, quote};
use crate::engine::win;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GWL_STYLE, SB_BOTTOM, SB_ENDSCROLL, SB_PAGEDOWN, SB_PAGEUP, SB_TOP, WM_MOUSEWHEEL, WM_VSCROLL, WS_VSCROLL,
};

/// The ways, each with the key that does the same and with the message of a scroll bar.
const WAYS: [(&str, &str, i32); 4] =
    [("down", "pagedown", SB_PAGEDOWN), ("up", "pageup", SB_PAGEUP), ("top", "home", SB_TOP), ("bottom", "end", SB_BOTTOM)];

/// What scrolls comes before the label beside it.
const AREAS: &[&str] = &["List", "DataGrid", "Table", "Tree", "Document", "Pane", "Edit", "ListItem", "DataItem", "TreeItem"];

/// Three notches of a wheel.
const NOTCHES: i16 = 3 * 120;

/// What a control is in.
pub fn around(c: &Control) -> Result<Option<Control>, Stop> {
    let uia = uia()?;
    Ok(found(unsafe { uia.api.ControlViewWalker()?.GetParentElementBuildCache(&c.e, &uia.one) })?.map(|e| Control::new(e, c.window)))
}

fn scrolls(c: &Control) -> bool {
    c.now::<bool>(UIA_ScrollVerticallyScrollablePropertyId).is_ok_and(|yes| yes == Some(true))
}

impl App<'_, '_> {
    /// --scroll [NAME] WAY: what has this name, what is in it or what it is in. Without a name it is the largest part of the window that scrolls.
    pub fn scroll(&mut self, values: &[String]) -> Result<(), Stop> {
        let (name, way) = if let [name, way] = values { (Some(name).filter(|name| *name != "page"), way) } else { (None, &values[0]) };
        let Some((way, key, code)) = WAYS.into_iter().find(|(known, ..)| *known == norm(way)) else {
            return self.run.wrong(&format!("FAILED: --scroll takes down, up, top or bottom, not {}", quote(way, 90)));
        };
        let mut c = match name {
            Some(name) => Some(self.find(name, &|c| c.rect().is_some(), AREAS, 5.0)?),
            None => self.largest_area()?,
        };
        if let Some(c) = &c {
            self.reveal(c);
            if self.scroll_area(c, key)? {
                return Ok(());
            }
        }
        // No control tells of scrolling. A row that has scrolled away can still tell a place, and something else stands there now.
        while let Some(at) = c.as_ref().filter(|c| c.kind != "Window" && (c.offscreen() || c.is_row())) {
            c = around(at)?;
        }
        let Some(window) = c.as_ref().map(|c| c.window).or(self.top_window()?) else { return fail("FAILED: the window has closed") };
        let r = win::rect(window);
        let spot = middle(c.as_ref().and_then(Control::rect).unwrap_or([r.left, r.top, r.right, r.bottom]));
        let what = c.map_or("the window".into(), |c| c.line(60));
        let Some(target) = window_at(window, spot).filter(|_| !is_chrome(window)) else {
            return fail(format!("FAILED: nothing scrolls in {what} or around it"));
        };
        let bar = unsafe { GetWindowLongW(target as HWND, GWL_STYLE) } as u32 & WS_VSCROLL != 0;
        if !bar && !matches!(way, "down" | "up") {
            return fail(format!("FAILED: {what} does not tell where its ends are, so nothing was scrolled; use down or up"));
        }
        let there = |[left, top, right, bottom]: [i32; 4]| (left..right).contains(&spot[0]) && (top..bottom).contains(&spot[1]);
        let value = |c: &Control| matches!(c.kind, "ComboBox" | "Slider" | "Spinner") && !c.offscreen() && c.rect().is_some_and(there);
        let uia = uia()?;
        let every = if bar { Vec::new() } else { self.each_root(false, |root| uia.everything(root))? };
        if let Some(c) = every.iter().find(|c| value(c)) {
            return fail(format!("FAILED: {} stands in the middle there, and a wheel would change it, so nothing was scrolled; give the name of what is to scroll", c.line(90)));
        }
        if !bar && self.s.missed {
            return fail(
                "FAILED: the window does not say what is there, and a wheel can change a value, so nothing was scrolled; try again",
            );
        }
        self.free(window)?;
        let restless = self.is_restless(window)?;
        let (before, windows) = (self.picture_of(window)?, self.windows()?);
        self.mark(QUIET);
        self.still_free(window)?;
        self.s.sent = true;
        if bar {
            self.post(target, WM_VSCROLL, code as usize, 0)?;
            self.post(target, WM_VSCROLL, SB_ENDSCROLL as usize, 0)?;
        } else {
            let turn = if way == "down" { -NOTCHES } else { NOTCHES };
            self.post(target, WM_MOUSEWHEEL, (turn as u16 as usize) << 16, as_counted_by(target, spot)[0])?;
        }
        let told = format!("{what} was told to scroll {way}");
        let Some(near) = after(&told, self.difference(window, &before, &windows, spot))? else {
            return fail(format!(
                "FAILED: {told}, but the window looks the same as before: it stands there already, or only the real mouse scrolls it (offhandy hands)"
            ));
        };
        self.settle()?;
        self.run.say(&if near && !restless {
            format!("scrolled {what} {way}; --look shows where it is now")
        } else {
            format!("{told}, and the window looks different now, but it can have changed by itself, so --look whether it has scrolled")
        });
        Ok(())
    }

    /// The largest part of the window that scrolls, as far as it is in sight.
    fn largest_area(&mut self) -> Result<Option<Control>, Stop> {
        let uia = uia()?;
        let wanted = uia.is(UIA_ScrollVerticallyScrollablePropertyId, true)?;
        let every = self.each_root(true, |root| all(&unsafe { root.FindAllBuildCache(TreeScope_Subtree, &wanted, &uia.one)? }))?;
        let size = |c: &Control| c.rect().map_or(0, |[left, top, right, bottom]| (right - left) as i64 * (bottom - top) as i64);
        Ok(every.into_iter().filter(|c| !c.offscreen() && in_use(c.window)).max_by_key(size))
        // a dialog can block the window behind it
    }

    /// Scrolls as this key does: the control, what is in it, or what it is in. False when nothing there scrolls.
    pub fn scroll_area(&mut self, c: &Control, key: &str) -> Result<bool, Stop> {
        let uia = uia()?;
        let mut at = Some(c.clone()).filter(scrolls);
        if at.is_none() {
            at = uia.first(&c.e, &uia.is(UIA_ScrollVerticallyScrollablePropertyId, true)?)?.map(|e| Control::new(e, c.window));
        }
        let mut next = c.clone();
        while at.is_none() {
            let Some(parent) = around(&next)? else { return Ok(false) };
            at = Some(parent.clone()).filter(scrolls);
            next = parent;
        }
        let Some(area) = at else { return Ok(false) };
        let place = |c: &Control| c.now::<f64>(UIA_ScrollVerticalScrollPercentPropertyId).ok().flatten().unwrap_or(-1.0);
        let before = place(&area);
        let p = area.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?;
        self.free(area.window)?; // a list in a program where the user works stays as they see it
        let named = key.to_string();
        self.act(&area, move || unsafe {
            match &*named {
                "pagedown" => p.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
                "pageup" => p.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
                "home" => p.SetScrollPercent(UIA_ScrollPatternNoScroll, 0.0),
                _ => p.SetScrollPercent(UIA_ScrollPatternNoScroll, 100.0),
            }
        })?;
        let at_end = if matches!(key, "pagedown" | "end") { before > 99.9 } else { (0.0..0.1).contains(&before) };
        self.until(if at_end { 0.3 } else { 1.0 }, 0.02, |_| Ok(place(&area) != before))?;
        let (now, area) = (place(&area), area.line(60));
        if now < 0.0 || now == before && !at_end {
            return fail(format!("FAILED: {area} was told to scroll, but it does not show that it has moved; look before you repeat it"));
        }
        let what = if now == before { "it stood there already".into() } else { format!("it was at {before:.0} %") };
        self.run.say(&format!("scrolled {area} to {now:.0} %; {what}"));
        Ok(true)
    }
}
