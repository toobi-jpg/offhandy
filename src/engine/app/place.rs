//! A click at a place in the picture of a window that is not Chromium: the messages of a mouse for the child window there. Not every program takes
//! them, so the step looks whether the window shows anything new.

use super::context::MOUSE_ORDER;
use super::desk::{class, exists, is_busy, is_chromium};
use super::drag::{captor, cursor_over};
use super::files::{is_explorer, may_open};
use super::input::{opens_with_one_click, QUIET};
use super::uia::{uia, Control};
use super::{fail, picture::Picture, App};
use crate::engine::page::Press;
use crate::engine::run::Stop;
use crate::engine::win;
use std::thread::sleep;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::HiDpi::{GetWindowDpiAwarenessContext, PhysicalToLogicalPointForPerMonitorDPI, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A place of the screen as a window counts it, on the screen and from its own corner: Windows enlarges the windows of old programs, and they
/// know nothing of it.
pub fn as_counted_by(window: isize, [x, y]: [i32; 2]) -> [isize; 2] {
    let pack = |p: POINT| ((p.y as u16 as isize) << 16) | p.x as u16 as isize;
    let mut p = POINT { x, y };
    unsafe {
        PhysicalToLogicalPointForPerMonitorDPI(window as HWND, &mut p);
        let screen = pack(p);
        let mine = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window as HWND));
        ScreenToClient(window as HWND, &mut p);
        SetThreadDpiAwarenessContext(mine);
        [screen, pack(p)]
    }
}

fn holds([left, top, right, bottom]: [i32; 4], [x, y]: [i32; 2]) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

pub fn middle([left, top, right, bottom]: [i32; 4]) -> [i32; 2] {
    [(left + right) / 2, (top + bottom) / 2]
}

/// What a window says is at that place, for example HTCLIENT. None without an answer.
pub fn part_at(window: isize, spot: [i32; 2]) -> Option<u32> {
    let mut part = 0;
    let place = as_counted_by(window, spot)[0];
    let answered = unsafe { SendMessageTimeoutW(window as HWND, WM_NCHITTEST, 0, place, SMTO_ABORTIFHUNG, 500, &mut part) };
    (answered != 0).then_some(part as i32 as u32)
}

/// The window that gets the mouse at that place when nothing covers this one: a child before its parent, and none that is only decoration there.
pub fn window_at(window: isize, [x, y]: [i32; 2]) -> Option<isize> {
    let r = win::rect(window);
    let usable = unsafe { IsWindowVisible(window as HWND) != 0 && IsWindowEnabled(window as HWND) != 0 };
    if !usable || !(r.left..r.right).contains(&x) || !(r.top..r.bottom).contains(&y) {
        return None;
    }
    let mut child = unsafe { GetWindow(window as HWND, GW_CHILD) };
    while !child.is_null() {
        if let Some(inner) = window_at(child as isize, [x, y]) {
            return Some(inner);
        }
        child = unsafe { GetWindow(child, GW_HWNDNEXT) };
    }
    (part_at(window, [x, y]) != Some(HTTRANSPARENT as u32)).then_some(window)
}

pub fn not_the_frame(target: isize, spot: [i32; 2], name: &str) -> Result<(), Stop> {
    if part_at(target, spot).is_some_and(|part| part != HTCLIENT) {
        return fail(format!(
            "FAILED: at {name} is the frame, the title or a scroll bar of the window, which take only the real mouse (offhandy hands), so nothing was clicked"
        ));
    }
    Ok(())
}

/// Whether a click at that place would reach the inside of the window.
pub fn takes_click(window: isize, spot: [i32; 2], name: &str) -> bool {
    window_at(window, spot).is_some_and(|target| not_the_frame(target, spot, name).is_ok())
}

/// An error that came when something was sent already, as from a window that is busy with it. `what`: that it was sent.
pub fn after<T>(what: &str, result: Result<T, Stop>) -> Result<T, Stop> {
    result.map_err(|stop| match stop {
        Stop::Fail(why) => {
            Stop::Fail(format!("FAILED: {what}, but then: {}; look before you repeat it", why.trim_start_matches("FAILED: ")))
        }
        stop => stop,
    })
}

/// Whether the window is there. A menu that closes often hides at once and goes later.
fn is_open(window: isize) -> bool {
    unsafe { IsWindowVisible(window as HWND) != 0 }
}

/// Whether WPF draws this window. It asks Windows where the mouse is, so no message of a click reaches a place in it.
pub fn is_wpf(window: isize) -> bool {
    class(window).starts_with("HwndWrapper[")
}

/// The messages of a double click. Windows calls the second press so only for a window whose class asks for that.
pub fn twice(window: isize) -> [u32; 4] {
    let asks = unsafe { GetClassLongW(window as HWND, GCL_STYLE) } & CS_DBLCLKS != 0;
    [WM_LBUTTONDOWN, WM_LBUTTONUP, if asks { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN }, WM_LBUTTONUP]
}

impl App<'_, '_> {
    /// `name`: the place as the step has it. `double`: with two clicks.
    pub fn click_place(&mut self, name: &str, window: isize, spot: [i32; 2], double: bool) -> Result<(), Stop> {
        self.free(window)?;
        if is_explorer(window) && opens_with_one_click() {
            return fail("REFUSED: one click opens files here, so a click at a place can run a program, and nothing was sent; use the name of the file");
        }
        let Some(target) = window_at(window, spot) else {
            return fail(format!(
                "FAILED: the window takes no click at {name} now, for example because a dialog of it is open, so nothing was clicked"
            ));
        };
        not_the_frame(target, spot, name)?;
        let restless = self.is_restless(window)?;
        let (messages, what) =
            if double { (twice(target).to_vec(), "double-click") } else { (vec![WM_LBUTTONDOWN, WM_LBUTTONUP], "click") };
        let Some(near) = self.mouse(window, target, spot, &messages, &format!("the {what} at {name} was sent"))? else {
            self.run.say(&format!(
                "{what}ed at {name}; the window took the click, but looks the same as before, as when what is there was chosen already"
            ));
            return Ok(());
        };
        self.run.say(&format!(
            "{what}ed at {name}; the window looks different {}",
            match near {
                _ if !is_open(window) =>
                    "now: it has closed. A menu can do that also when it ignores the click, so --look whether it worked",
                _ if restless => "now, but it also changes by itself, so --look whether it took the click",
                true => "there now",
                false => "now, but not at this place, so --look",
            }
        ));
        Ok(())
    }

    /// Whether the window changes by itself, as with a clock or a film: what looks different after a step is a sign that the window took it then, and
    /// no proof.
    pub fn is_restless(&mut self, window: isize) -> Result<bool, Stop> {
        let calm = self.picture_of(window)?;
        self.until(0.25, 0.04, |app| Ok(app.picture_of(window)?.changes(&calm).is_some()))
    }

    /// Posts messages of the mouse, because a control that waits for the end of a click reads them from its queue. Returns whether the window then
    /// looks different near that place, and fails when it looks the same. `what`: that they were sent, for the error. None after one click that
    /// the program took without another look, as on the cell of a table that was chosen already: it held the mouse, and the focus is there. The
    /// window itself is no proof of that: it holds every place.
    fn mouse(&mut self, window: isize, target: isize, spot: [i32; 2], messages: &[u32], what: &str) -> Result<Option<bool>, Stop> {
        let place = as_counted_by(target, spot)[1];
        self.post(target, WM_MOUSEMOVE, 0, place)?;
        sleep(super::seconds(0.08)); // what lights up under the mouse is no effect of a click
        let (before, windows) = (self.picture_of(window)?, self.windows()?);
        self.mark(QUIET);
        self.still_free(window)?;
        let mut held = false;
        for (i, message) in messages.iter().enumerate() {
            if i == 2 {
                sleep(super::seconds(0.05)); // Qt takes two clicks at the same moment for two single ones
                if is_busy(window) {
                    return fail("FAILED: the user has come to this program after the first of the two clicks, so the second one was not sent; look before you repeat");
                }
            }
            match self.post(target, *message, usize::from(*message != WM_LBUTTONUP), place) {
                Err(_) if i > 0 && !exists(target) && messages.len() > 2 && i < 3 => return fail(
                    "FAILED: the first of the two clicks has closed what it hit, so the second one was not sent; look before you repeat",
                ),
                Err(_) if self.s.sent && !exists(target) => {} // the click has closed it
                result => result?,
            }
            self.s.sent = true;
            // while the button is down, a move of the user's mouse over the program can begin a drag and drop, so then it goes up at once
            if i == 0 && messages.len() == 2 && cursor_over([window, target]).is_none() {
                held = self.until(0.05, 0.002, |_| Ok(captor(target) != 0))?;
            }
        }
        match after(what, self.difference(window, &before, &windows, spot))? {
            Some(near) => {
                self.settle()?; // not every window reports a change, and what is seen must not end as "nothing has changed"
                Ok(Some(near))
            }
            None if held && self.named_focus(window)?.and_then(|c| c.rect()).is_some_and(|r| holds(r, spot)) => Ok(None),
            None if messages.len() == 2 && cursor_over([window, target]).is_some() => fail(format!("FAILED: {what}, but the window looks the same as before. The mouse of the user is over this program, so nobody can tell whether the program took the click: what is there can have been chosen already. --look before you repeat it")),
            None => fail(format!("FAILED: {what}, but the window looks the same as before. Perhaps the place is not right: --look before you repeat it, and take the middle of it. A program that ignores every click needs the real mouse (offhandy hands)")),
        }
    }

    /// Whether the window looks different near that place than before, or only elsewhere. None when it looks the same.
    pub fn difference(&mut self, window: isize, before: &Picture, windows: &[isize], spot: [i32; 2]) -> Result<Option<bool>, Stop> {
        let mut near = true;
        let changed = self.until(1.0, 0.05, |app| {
            if !is_open(window) || app.windows()? != windows {
                return Ok(true);
            }
            let changes = match app.picture_of(window) {
                Err(_) if !is_open(window) => return Ok(true), // a menu that has closed just now
                picture => picture?.changes(before),
            };
            near = changes.is_none_or(|part| before.near(part, spot));
            Ok(changes.is_some())
        })?;
        Ok(changed.then_some(near))
    }

    /// Where the mouse hits a control, when it is in sight: for a row its text, because it can begin with a box to check.
    fn spot_of(&self, c: &Control) -> Result<Option<[i32; 2]>, Stop> {
        let part =
            |kind: UIA_CONTROLTYPE_ID| -> Result<_, Stop> { Ok(uia()?.first(&c.e, &uia()?.is(UIA_ControlTypePropertyId, kind.0)?)?) };
        // in a classic list whose entries can be renamed the name is an Edit, and the first text is in the next column, where many take no click
        let text = match c.is_row() {
            true if c.framework() == "Win32" => {
                part(UIA_EditControlTypeId)?.map_or_else(|| part(UIA_TextControlTypeId), |e| Ok(Some(e)))?
            }
            true => part(UIA_TextControlTypeId)?,
            false => None,
        };
        let r = text.and_then(|e| Control::new(e, c.window).rect()).or(c.rect());
        Ok(r.map(|r| [if c.is_row() { r[0] + ((r[2] - r[0]) / 2).min(20) } else { (r[0] + r[2]) / 2 }, (r[1] + r[3]) / 2]))
    }

    /// Whether it is in the tree of folders of Windows, at the left of File Explorer and of its dialogs: a folder that is chosen there opens.
    pub fn in_folder_tree(&self, c: &Control) -> Result<bool, Stop> {
        let parent = |own: isize| class(unsafe { GetParent(own as HWND) } as isize);
        Ok(c.kind == "TreeItem" && self.classic(c)?.is_some_and(|(own, _)| parent(own) == "NamespaceTreeControl"))
    }

    /// The same, after it has come into sight. A row is chosen then, as by a right click of the user.
    pub fn ready_for_mouse(&mut self, c: &Control) -> Result<Option<[i32; 2]>, Stop> {
        if let Some(row) = if c.is_row() { Some(c.clone()) } else { c.row() } {
            if !row.fresh()?.selected() && !self.in_folder_tree(&row)? {
                self.select(&row)?;
            }
        }
        if c.offscreen() {
            if let Ok(p) = c.pattern::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) {
                self.act(c, move || unsafe { p.ScrollIntoView() })?;
            }
        }
        let own = self.classic(c)?.map(|(own, _)| own);
        let mine = |spot: &[i32; 2]| {
            window_at(c.window, *spot).is_some_and(|at| own.is_none_or(|own| at == own || unsafe { IsChild(own as HWND, at as HWND) } != 0))
        };
        Ok(self.spot_of(&c.fresh()?)?.filter(mine))
    }

    /// A right click as messages. Windows makes the message for a context menu of it. `at_place`: it is for a place in a picture.
    pub fn right_click(&mut self, window: isize, spot: [i32; 2], what: &str, at_place: bool) -> Result<(), Stop> {
        let Some(target) = window_at(window, spot) else {
            return fail(format!(
                "FAILED: the window takes no click at {what} now, for example because a dialog of it is open, so nothing was clicked"
            ));
        };
        if at_place {
            not_the_frame(target, spot, what)?;
        }
        let place = as_counted_by(target, spot)[1];
        self.post(target, WM_MOUSEMOVE, 0, place)?;
        self.still_free(window)?;
        self.s.sent = true;
        self.post(target, WM_RBUTTONDOWN, 2, place)?;
        self.post(target, WM_RBUTTONUP, 0, place)
    }

    /// The message for a context menu alone, for a classic control. False when the window there is the whole one: it has got the click.
    pub fn ask_for_menu(&mut self, window: isize, spot: [i32; 2]) -> Result<bool, Stop> {
        let Some(target) = window_at(window, spot).filter(|target| *target != window) else { return Ok(false) };
        self.post(target, WM_CONTEXTMENU, target as usize, as_counted_by(target, spot)[0])?;
        Ok(true)
    }

    /// A double click on any control. In a list it opens the entry.
    pub fn double(&mut self, name: &str) -> Result<(), Stop> {
        if let Some((window, spot)) = self.picture_place(name)? {
            let name = &self.place_name(name);
            if is_wpf(window) {
                return fail("FAILED: a WPF app takes a double click only from the real mouse (offhandy hands), so nothing was sent");
            }
            if is_explorer(window) {
                return fail("REFUSED: a double click at a place can run a program here, so nothing was sent; use the name of the file");
            }
            if !is_chromium(window) {
                return self.click_place(name, window, spot, true);
            }
            self.press_mouse(window, spot, Press::Double)?;
            self.run.say(&format!("double-clicked at {name}"));
            return Ok(());
        }
        let Some(c) = self.find_or_text(name, &|c| c.enabled() && c.rect().is_some(), MOUSE_ORDER)? else { return self.double(name) };
        self.stays_here(&c)?;
        self.may_use(&c)?;
        // in the middle of a list or a group stands a file that nobody has named
        if is_explorer(c.window) && !c.is_row() && c.row().is_none() && !c.can_type() && !c.invokable() {
            return fail(format!(
                "REFUSED: a double click in the middle of {} can run a program, so nothing was sent; use the name of the file",
                c.line(120)
            ));
        }
        may_open(&c, false)?;
        self.free(c.window)?;
        if c.framework() == "WPF" {
            return fail(format!(
                "FAILED: {} is in a WPF app, which takes a double click only from the real mouse (offhandy hands), so nothing was sent. --key NAME enter opens an entry in many lists",
                c.line(120)
            ));
        }
        if c.framework() == "DirectUI" && self.open_entry(&c)? || self.double_click(&c)? {
            return Ok(());
        }
        if is_chromium(c.window) {
            self.press_on(&c, Press::Double)?;
        } else {
            let Some(spot) = self.ready_for_mouse(&c)? else {
                return fail(format!("FAILED: {} is not in sight in its window, so it was not double-clicked", c.line(120)));
            };
            let target = window_at(c.window, spot).unwrap_or(c.window);
            self.mouse(c.window, target, spot, &twice(target), &format!("{} was double-clicked", c.line(120)))?;
        }
        self.run.say(&format!("double-clicked {}", c.line(120)));
        Ok(())
    }

    /// Opens an entry of a classic list or tree with a double click: only that brings the entry its focus too, which the program asks for. False
    /// if the control is none.
    pub fn double_click(&mut self, c: &Control) -> Result<bool, Stop> {
        let Some((list, class)) = self.classic(c)? else { return Ok(false) };
        if list == c.window || !["syslistview32", "systreeview32", "listbox"].iter().any(|name| class.contains(name)) {
            return Ok(false);
        }
        self.free(c.window)?;
        let in_list = |spot: &[i32; 2]| window_at(c.window, *spot) == Some(list);
        let mut at = self.spot_of(c)?.filter(in_list);
        if at.is_none() {
            // only then: Windows can take ten seconds for it
            let p = c.pattern::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)?;
            self.act(c, move || unsafe { p.ScrollIntoView() })?;
            self.s.sent = false; // nothing was clicked by that
            at = self.spot_of(&c.fresh()?)?.filter(in_list);
        }
        let Some(spot) = at else { return fail(format!("FAILED: {} is not in sight in its list, so nothing was sent", c.line(120))) };
        self.mouse(c.window, list, spot, &twice(list), &format!("{} was double-clicked", c.line(120)))?;
        self.run.say(&format!("double-clicked {}", c.line(120)));
        Ok(true)
    }
}
