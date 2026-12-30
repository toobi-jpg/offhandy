//! Clicks, keys and texts as messages to a window. Windows leaves the front, the mouse and the keyboard with the user.
//!
//! A window that is not in front has no focus, so typed text and menus fail in Chromium. WM_NCACTIVATE and WM_ACTIVATE, sent as
//! messages, make it act as the active one. SEND them, and the keys too: posted keys pass TranslateMessage, which puts the letter of
//! Enter behind the letters after it. A key that is sent has no letter, so `key` sends that one for Enter, space and backspace.

use super::close::visible;
use super::desk::{
    activated, answers, class, exists, has_bar, is_busy, is_chromium, last_change, owner, pid_of, queue_of, real_class, root, seen_at,
    shares_front, title,
};
use super::keys::{window_for_keys, SITE};
use super::menu::{program_windows, windows_of};
use super::picture::Picture;
use super::place::{as_counted_by, is_wpf, twice};
use super::rows::paths_of;
use super::steps::in_use;
use super::uia::{all, found, replies, uia, Control, GONE, PATIENCE, SILENT};
use super::{fail, seconds, App};
use crate::engine::page::Press;
use crate::engine::run::Stop;
use crate::engine::text::{cut, digits, plain, quote};
use crate::engine::theirs::asks_user;
use crate::engine::{watch, win};
use crate::refuse;
use std::iter;
use std::ptr;
use std::sync::mpsc::channel;
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::System::Com::IDispatch;
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows_sys::w;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, HWND};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetSetSettings, SHELLSTATEA, SHFILEINFOW, SHGFI_DISPLAYNAME, SHGFI_USEFILEATTRIBUTES, SSF_DOUBLECLICKINWEBVIEW,
    SSF_MASK, SSF_SHOWEXTENSIONS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const BUSY: &str =
    "FAILED: the user is working in this program, and this step could take their keyboard; try again when they have left it";
const TYPES: &str = "FAILED: the user is typing in this program, and this step could take their keyboard; try again when they pause";
/// What a window has shown before a key: when, which windows its program had, its picture, and whether it stood still.
pub type Still = (Instant, Vec<isize>, Option<Picture>, bool);
/// The seconds that a program gets for a call of UI Automation.
const CALL: f64 = 25.0;
/// The seconds that a step waits in all until the user has stopped typing.
const PAUSE: f64 = 10.0;
pub const MAY_WAIT: &str = "note: this app may use the text only after its field loses the focus, so check the result";
pub const REFUSED: &str = "FAILED: Windows lets nothing from Offhandy into this window, because its program has more rights";

/// The name, the key and its scan code.
pub const KEYS: [(&str, usize, isize); 14] = [
    ("enter", 13, 0x1C),
    ("space", 32, 0x39),
    ("tab", 9, 0x0F),
    ("esc", 27, 0x01),
    ("backspace", 8, 0x0E),
    ("delete", 46, 0x153),
    ("up", 38, 0x148),
    ("down", 40, 0x150),
    ("left", 37, 0x14B),
    ("right", 39, 0x14D),
    ("home", 36, 0x147),
    ("end", 35, 0x14F),
    ("pageup", 33, 0x149),
    ("pagedown", 34, 0x151),
];

/// The key and its scan code for "f1" to "f12".
pub fn function_key(name: &str) -> Option<(usize, isize)> {
    let n = name.strip_prefix('f').and_then(digits).filter(|n| (1..=12).contains(n))?;
    Some((0x6F + n, if n > 10 { 0x4C } else { 0x3A } + n as isize))
}

impl Control {
    fn take_focus(&self) {
        if let Ok(p) = self.pattern::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) {
            let _ = unsafe { p.Select(1) }; // SELFLAG_TAKEFOCUS; SetFocus() blocks for 2 s in the background
        }
    }

    /// A button near the control that can have the focus.
    fn button_beside(&self) -> Result<Option<Control>, Stop> {
        let uia = uia()?;
        let button = unsafe {
            let usable =
                uia.api.CreateAndCondition(&uia.is(UIA_IsKeyboardFocusablePropertyId, true)?, &uia.is(UIA_IsEnabledPropertyId, true)?)?;
            uia.api.CreateAndCondition(&uia.is(UIA_ControlTypePropertyId, UIA_ButtonControlTypeId.0)?, &usable)?
        };
        let (walker, mut around) = (unsafe { uia.api.ControlViewWalker()? }, self.e.clone());
        for _ in 0..4 {
            let Some(parent) = found(unsafe { walker.GetParentElement(&around) })? else { break };
            if let Some(button) = uia.first(&parent, &button)? {
                return Ok(Some(Control::new(button, self.window)));
            }
            around = parent;
        }
        Ok(None)
    }
}

/// The command "Rename" of the view of files. It has had this number in every Windows. F2 is not heard while nothing in a new window has the focus.
const RENAME: usize = 0x7012;

/// The view of files of File Explorer, or of a dialog for files, that this window is in.
fn file_view(window: isize) -> Option<isize> {
    let up = |window: &isize| Some(unsafe { GetAncestor(*window as HWND, GA_PARENT) } as isize).filter(|up| *up != 0);
    iter::successors(Some(window), up).take(5).find(|window| class(*window) == "SHELLDLL_DefView")
}

/// Whether the middle of this open field lies in the row: it is the field of the file that the row shows, and not of another one.
fn lies_in(field: isize, row: &Control) -> bool {
    let (r, row) = (win::rect(field), row.rect());
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    exists(field) && row.is_some_and(|[left, top, right, bottom]| (left..right).contains(&x) && (top..bottom).contains(&y))
}

/// The open field for the new name of the file in this row of the list.
fn edit_in(list: isize, row: &Control) -> Option<isize> {
    let next =
        |of: isize, after: isize, class: *const u16| unsafe { FindWindowExW(of as HWND, after as HWND, class, ptr::null()) } as isize;
    let frames = iter::successors(Some(next(list, 0, w!("CtrlNotifySink"))), |last| Some(next(list, *last, w!("CtrlNotifySink"))));
    let mut fields = frames.take_while(|frame| *frame != 0).map(|frame| next(frame, 0, w!("Edit")));
    let visible = |field: &isize| *field != 0 && unsafe { IsWindowVisible(*field as HWND) } != 0;
    fields.find(|field| visible(field) && row.fresh().is_ok_and(|row| lies_in(*field, &row)))
}

fn folder_options(which: SSF_MASK) -> i32 {
    let mut state: SHELLSTATEA = unsafe { std::mem::zeroed() };
    unsafe { SHGetSetSettings(&mut state, which, 0) };
    state._bitfield1
}

/// Whether Windows hides the endings of known file types, as it does until the user wants to see them.
fn hides_endings() -> bool {
    folder_options(SSF_SHOWEXTENSIONS) & 2 == 0 // fShowExtensions
}

/// Whether the user has chosen that one click opens a file.
pub fn opens_with_one_click() -> bool {
    folder_options(SSF_DOUBLECLICKINWEBVIEW) & 0x20 == 0 // fDoubleClickInWebView
}

/// Fails when the new name has an ending that Windows would hide, and the shown name does not: File Explorer puts the hidden ending behind it.
fn no_second_ending(shown: &str, name: &str) -> Result<(), Stop> {
    let Some((_, ending)) = name.trim().rsplit_once('.') else { return Ok(()) };
    let file: Vec<u16> = format!("x.{ending}").encode_utf16().chain([0]).collect();
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let (size, asked) = (size_of::<SHFILEINFOW>() as u32, SHGFI_USEFILEATTRIBUTES | SHGFI_DISPLAYNAME);
    let answered = unsafe { SHGetFileInfoW(file.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut info, size, asked) } != 0;
    let hidden = answered && info.szDisplayName[..2] == [b'x' as u16, 0];
    if hidden && hides_endings() && !shown.to_lowercase().ends_with(&format!(".{ending}").to_lowercase()) {
        return fail(format!(
            "FAILED: Windows hides the endings of known file types here and keeps them, so a hidden ending would stay behind \"{name}\", and this name was not entered; give the new name without \".{ending}\""
        ));
    }
    Ok(())
}

impl App<'_, '_> {
    /// The error for a window that is no more. A classic control is a window of its own, and it can go alone, as the field for the new name of a
    /// file does. When nothing was sent to it, the step can look for the name once more.
    fn has_gone<T>(&self) -> Result<T, Stop> {
        if self.s.seen.first().is_some_and(|window| exists(*window)) {
            Err(Stop::Lost("the control has gone, and its window is still open; --list shows what is there now".into()))
        } else {
            fail("FAILED: the window has closed")
        }
    }

    /// Sends a message that does something, and does not wait for it: the answer can be a dialog that stays open.
    pub fn post(&self, window: isize, message: u32, w: usize, l: isize) -> Result<(), Stop> {
        self.unasked(window)?;
        let _acts = watch::acts(window);
        if unsafe { PostMessageW(window as HWND, message, w, l) } != 0 {
            return Ok(());
        }
        let refused = unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        match exists(window) {
            false => self.has_gone(),
            true if refused => fail(REFUSED),
            true => fail("FAILED: 10,000 messages wait for this window already, so Windows takes no more; its program hangs or is busy"),
        }
    }

    /// Sends a message that does something, and waits for the answer.
    pub fn send(&mut self, window: isize, message: u32, w: usize, l: isize) -> Result<isize, Stop> {
        self.unasked(window)?;
        let _acts = watch::acts(window);
        let mut answer = 0;
        if unsafe { SendMessageTimeoutW(window as HWND, message, w, l, SMTO_ABORTIFHUNG, 2000, &mut answer) } != 0 {
            return Ok(answer as isize);
        }
        let refused = unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        match (exists(window), self.s.sent) {
            (false, _) => self.has_gone(),
            _ if refused => fail(REFUSED),
            (_, false) => fail("FAILED: the window does not answer, and nothing was done; the program hangs or is busy"),
            _ => fail("FAILED: the window does not answer any more, and the step was sent before that; look before you repeat"),
        }
    }

    /// Waits while the user types in the window of the step, and fails when they go on or work in another window of its program. It stands before
    /// every action that needs the focus, a key or a click, or that can open a window there: a new window would take the letters of the user.
    /// When something was sent already, it does not wait: their keys can have changed what the step goes on with.
    pub fn free(&mut self, window: isize) -> Result<(), Stop> {
        if self.s.sent {
            self.still_free(window)
        } else {
            self.pause(window)
        }
    }

    fn pause(&mut self, window: isize) -> Result<(), Stop> {
        let (start, main) = (Instant::now(), self.opener(window));
        if is_busy(main) && shares_front(main) {
            let left = (PAUSE - self.s.waited.as_secs_f64()).max(0.0);
            self.until(left, 0.02, |app| app.run.alive().map(|()| !is_busy(main)))?;
            let waited = start.elapsed();
            self.s.waited += waited;
            (self.run.began, self.run.looked) = (self.run.began + waited, self.run.looked + waited);
            // that does not make it a slow step
        }
        self.still_free(window)
    }

    /// The same without the wait, where the step goes on with what it has just seen: a place, or the control with the focus.
    pub fn still_free(&self, window: isize) -> Result<(), Stop> {
        let main = self.opener(window);
        if !is_busy(main) {
            return Ok(());
        }
        let why = if shares_front(main) { TYPES } else { BUSY };
        fail(if self.s.sent { format!("{why}. The step had begun already, so look before you repeat it") } else { why.into() })
    }

    /// Fails while the browser of this window asks the user whether Offhandy may connect. The question can come at any moment of a step, also while
    /// that waits for a button with the name "Allow", so all that a step sends goes through here.
    pub fn unasked(&self, window: isize) -> Result<(), Stop> {
        if !asks_user(window) {
            return Ok(());
        }
        let more = if self.s.sent { ". The step had begun already, so look before you repeat it" } else { "" };
        fail(format!("{}{more}", refuse::ALLOW))
    }

    /// The window that has opened the menu in which the step works: the menu itself need not belong to any.
    fn opener(&self, window: isize) -> isize {
        let context = self.s.context.as_ref().map(|context| context.window);
        context.or(self.s.menus.first().map(|menu| menu.of.window)).unwrap_or(window)
    }

    /// Makes the window act as the active one, so that its page has the focus. The one in front is that already.
    pub fn activate(&mut self, window: isize) -> Result<(), Stop> {
        self.until(0.4, 0.004, |_| Ok(!watch::passes_on(window)))?;
        self.free(window)?;
        if win::front() == window {
            return Ok(());
        }
        activated(window, &self.run.caller.session);
        self.send(window, WM_NCACTIVATE, 1, 0)?;
        self.send(window, WM_ACTIVATE, 1, 0)?;
        Ok(())
    }

    /// A browser drops keys and mouse clicks without a word until it has drawn the first text or image of a page, and only Offhandy's own Chrome has
    /// the switch against that. So the first one waits for a text or an image, and `more` seconds for the drawing. A page can have none.
    pub fn drawn(&mut self, window: isize, more: f64) -> Result<(), Stop> {
        let Some(page) = (if is_chromium(window) { self.page_of(window)? } else { None }) else { return Ok(()) };
        let id = page.runtime_id();
        if self.run.session.app.drawn.get(&window) == Some(&id) {
            return Ok(());
        }
        let uia = uia()?;
        let kind = |kind: UIA_CONTROLTYPE_ID| uia.is(UIA_ControlTypePropertyId, kind.0);
        let content = unsafe { uia.api.CreateOrCondition(&kind(UIA_TextControlTypeId)?, &kind(UIA_ImageControlTypeId)?)? };
        self.until(3.0, 0.02, |_| Ok(!exists(window) || uia.first(&page.e, &content)?.is_some()))?;
        sleep(seconds(more));
        self.run.session.app.drawn.insert(window, id);
        Ok(())
    }

    // ---------------------------------------------------------------- mouse

    /// Whether that point of the screen belongs to the control: itself, a part of it, or a frame that it fills. Windows can say it
    /// only where the user sees the window; for the rest the page is asked. None without an answer.
    fn is_at(&self, c: &Control, [x, y]: [i32; 2]) -> Option<bool> {
        if !seen_at(c.window, x, y) {
            let holds = |part: &isize| {
                let r = win::rect(*part);
                (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
            };
            let part = if c.in_web_toolbar() {
                win::pages_in(c.window).into_iter().find(holds)
            } else {
                win::page_window(c.window).filter(|_| c.in_page())
            };
            let (page, r) = (part?, c.fresh().ok()?.rect()?);
            let name = unsafe { c.e.CurrentName() }.ok()?.to_string();
            return win::limited(2, move || page_has_at(page, name, r, x, y)).flatten();
        }
        let mine = c.runtime_id();
        let look = || -> windows::core::Result<bool> {
            let api = &uia().map_err(|_| windows::core::Error::empty())?.api;
            unsafe {
                let walker = api.RawViewWalker()?;
                let mut e = found(api.ElementFromPoint(windows::Win32::Foundation::POINT { x, y }))?;
                for _ in 0..8 {
                    let Some(at) = e else { return Ok(false) };
                    if Control::new(at.clone(), c.window).runtime_id() == mine {
                        return Ok(true);
                    }
                    e = found(walker.GetParentElement(&at))?;
                }
            }
            Ok(false)
        };
        look().ok()
    }

    /// The place where the mouse hits the control. Until then no click is sent.
    pub fn aim(&mut self, c: &Control) -> Result<[i32; 2], Stop> {
        if !is_chromium(c.window) {
            return fail(format!("FAILED: {} needs the real mouse here (offhandy hands)", c.line(120)));
        }
        let page = if c.in_page() { self.page_of(c.window)?.and_then(|page| page.rect()) } else { None };
        let [left, top, right, bottom] = page.unwrap_or({
            let r = win::rect(c.window);
            [r.left, r.top, r.right, r.bottom]
        });
        let middle = |r: [i32; 4]| [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2];
        let inside = || -> Result<Option<[i32; 4]>, Stop> {
            let r = c.fresh()?.rect();
            Ok(r.filter(|r| r[0] >= left && r[1] >= top && middle(*r)[0] < right && middle(*r)[1] < bottom))
        };
        let (mut r, mut scrolled) = (inside()?, false);
        if r.is_none_or(|r| self.is_at(c, middle(r)) == Some(false)) {
            scrolled = true;
            if let Ok(p) = c.pattern::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) {
                let _ = unsafe { p.ScrollIntoView() }; // what the control's place is then shows whether it worked
            }
            let mut before = None;
            r = None;
            self.until(0.6, 0.03, |_| {
                let now = inside()?;
                r = now.filter(|_| now == before); // the page stands still
                before = now;
                Ok(r.is_some())
            })?;
        }
        let Some(mut r) = r else { return fail(format!("FAILED: {} is not in the visible part of the page", c.line(120))) };
        // what covers it can be on its way out, a new frame does not know at first where its controls are, and what loads above it moves it
        let mut free = None;
        self.until(1.0, 0.05, |app| {
            r = inside()?.unwrap_or(r);
            let [x, y] = middle(r);
            let spots = [[x, y], [r[0] + 12.min((r[2] - r[0]) / 4), y], [x, r[3] - 6.min((r[3] - r[1]) / 4)]];
            free = spots.into_iter().find(|spot| app.is_at(c, *spot) != Some(false));
            Ok(free.is_some())
        })?;
        let Some(spot) = free else { return fail(format!("FAILED: something covers {}; close it first", c.line(120))) };
        self.show_rect(r, scrolled);
        Ok(spot)
    }

    /// A real mouse click on the control: the page gets pointer, mouse, focus and click events.
    pub fn tap(&mut self, c: &Control) -> Result<(), Stop> {
        self.press_on(c, Press::Left)
    }

    /// Presses the mouse on a control of Chromium. The page can move it at any moment, so all that takes time comes before the look at its place.
    pub fn press_on(&mut self, c: &Control, press: Press) -> Result<(), Stop> {
        self.free(c.window)?;
        self.drawn(c.window, 0.15)?;
        loop {
            self.activate(c.window)?;
            let spot = self.aim(c)?;
            // the aim can take a second, and the user can have come meanwhile
            if self.still_free(c.window).is_ok() {
                return self.press_at(c.window, spot, press);
            }
        }
    }

    pub fn press_mouse(&mut self, window: isize, spot: [i32; 2], press: Press) -> Result<(), Stop> {
        self.drawn(window, 0.15)?;
        self.activate(window)?;
        self.press_at(window, spot, press)
    }

    pub fn press_at(&mut self, window: isize, spot: [i32; 2], press: Press) -> Result<(), Stop> {
        let place = as_counted_by(window, spot)[1];
        self.mark(QUIET);
        self.send(window, WM_MOUSEMOVE, 0, place)?;
        self.still_free(window)?;
        self.s.sent = true;
        let messages = match press {
            Press::Left => vec![WM_LBUTTONDOWN, WM_LBUTTONUP],
            Press::Right => vec![WM_RBUTTONDOWN, WM_RBUTTONUP],
            Press::Double => twice(window).to_vec(),
        };
        for message in messages {
            let held = match message {
                WM_LBUTTONUP | WM_RBUTTONUP => 0,
                WM_RBUTTONDOWN => 2,
                _ => 1,
            };
            match self.send(window, message, held, place) {
                Err(_) if !exists(window) => return Ok(()), // the click has closed it
                result => result?,
            };
        }
        Ok(())
    }

    // ---------------------------------------------------------------- focus and keys

    pub fn focused(&self, c: &Control) -> bool {
        self.has_focus(c).unwrap_or(false)
    }

    fn has_focus(&self, c: &Control) -> Result<bool, Stop> {
        if c.own_window() == c.window {
            return Ok(self.focus_in(c.window)?.is_some_and(|at| !at.secret()));
        }
        let uia = uia()?;
        let inner = uia.is(UIA_HasKeyboardFocusPropertyId, true)?;
        if c.now(UIA_HasKeyboardFocusPropertyId)? == Some(true) || uia.first(&c.e, &inner)?.is_some() {
            return Ok(true);
        }
        if c.kind != "ComboBox" || c.now(UIA_ExpandCollapseExpandCollapseStatePropertyId)? != Some(1) {
            return Ok(false);
        }
        // while the list of the field is open, Chrome calls the marked entry focused
        let Some(page) = self.page_of(c.window)? else { return Ok(false) };
        let entry = uia.first(&page.e, &inner)?.map(|e| Control::new(e, c.window));
        Ok(entry.is_some_and(|e| matches!(e.kind, "ListItem" | "TreeItem" | "DataItem" | "MenuItem")))
    }

    /// The focus inside the window, by the way that a screen reader uses, else by a click if that only moves the text cursor.
    pub fn focus(&mut self, c: &Control) -> Result<(), Stop> {
        self.activate(c.window)?;
        if self.focused(c) {
            return Ok(());
        }
        self.mark(QUIET);
        // For classic controls Windows itself would answer here, and it takes the front and clicks with the user's mouse.
        if !matches!(c.framework().as_str(), "" | "Win32" | "WinForm") {
            c.take_focus();
            let mut has = self.until(0.4, 0.008, |app| Ok(app.focused(c)))?;
            if watch::passes_on(c.window) {
                self.activate(c.window)?; // when nobody is at the PC, the app has taken the front with its focus, and loses both again
                has = self.until(0.4, 0.008, |app| Ok(app.focused(c)))?;
            }
            if has {
                return Ok(());
            }
            if c.framework() == "XAML" {
                // WinUI does nothing when it believes that the control has the focus already, although it went to another part of the window
                if let Some(other) = c.button_beside()? {
                    other.take_focus();
                    c.take_focus();
                    if self.until(0.4, 0.008, |app| Ok(app.focused(c)))? {
                        return Ok(());
                    }
                }
            }
            if is_chromium(c.window) && c.can_type() {
                self.tap(c)?;
                if self.until(0.6, 0.008, |app| Ok(app.focused(c)))? {
                    return Ok(());
                }
                return fail(format!("FAILED: {} was clicked, but does not take the focus, so nothing was typed", c.line(120)));
            }
        }
        let paths = c.row().map_or(Ok(Vec::new()), |row| paths_of(&row))?;
        fail(match paths.first() {
            Some((_, path)) => format!("FAILED: {} does not take the focus. --set {path} TEXT changes that cell without it", c.line(120)),
            None => format!("FAILED: {} does not take the focus; --click a button instead", c.line(120)),
        })
    }

    pub fn key(&mut self, window: isize, name: &str) -> Result<(), Stop> {
        let known = KEYS.iter().find(|key| key.0 == name).map(|key| (key.1, key.2));
        let Some((code, scan)) = known.or_else(|| function_key(name)) else { return Ok(()) };
        // A window that draws its own controls can act on Enter and on its letter, and would do it twice.
        let both = name != "enter" || root(window) != window || is_chromium(window) || is_wpf(window);
        let before = if both { None } else { Some(self.quiet_picture(window)?) };
        self.still_free(window)?;
        self.s.sent = true;
        if class(window) == SITE || function_key(name).is_some() {
            self.post(window, WM_KEYDOWN, code, scan << 16 | 1)?;
            return self.post(window, WM_KEYUP, code, scan << 16 | 0xC0000001);
        }
        self.send(window, WM_KEYDOWN, code, scan << 16 | 1)?;
        let heard = before.as_ref().map_or(Ok(false), |before| self.has_heard(window, before))?;
        if matches!(name, "enter" | "space" | "backspace") && !heard && exists(window) {
            self.send(window, WM_CHAR, code, scan << 16 | 1)?;
        }
        // the letter is not sent all the same: a program that has taken the key would do it twice
        if heard && exists(window) && before.is_some_and(|before| !before.3 || self.goes_on_changing(window, before.0)) {
            self.run.say("note: the window changes by itself, so it is not known whether it took Enter; --look");
        }
        match self.send(window, WM_KEYUP, code, scan << 16 | 0xC0000001) {
            Err(_) if !exists(window) => Ok(()), // the key has closed it
            result => result.map(|_| ()),
        }
    }

    /// What a window shows before a key, as soon as it stands still: what an earlier step has changed must not count as an effect of this key.
    pub fn quiet_picture(&mut self, window: isize) -> Result<Still, Stop> {
        self.listen(window)?;
        let quiet = self.until(0.5, 0.005, |app| Ok(last_change(&app.s.seen).is_none_or(|t| t.elapsed() > seconds(QUIET))))?;
        let (picture, windows) = (self.picture_of(window).ok(), self.windows()?);
        Ok((Instant::now(), windows, picture, quiet))
    }

    /// Whether a window that has reported no change since then looks different from one moment to the next.
    fn goes_on_changing(&mut self, window: isize, since: Instant) -> bool {
        if last_change(&self.s.seen).is_some_and(|t| t > since) {
            return false;
        }
        let Ok(now) = self.picture_of(window) else { return false };
        sleep(seconds(0.05));
        self.picture_of(window).is_ok_and(|next| next.changes(&now).is_some())
    }

    /// Whether the window has acted on the key since then: it says so, or it looks different. Not every program reports what it draws.
    pub fn has_heard(&mut self, window: isize, (since, windows, picture, _): &Still) -> Result<bool, Stop> {
        let told = self.until(0.13, 0.004, |app| Ok(last_change(&app.s.seen).is_some_and(|t| t > *since)))?;
        if told || !exists(window) || self.windows()? != *windows {
            return Ok(true);
        }
        Ok(picture.as_ref().is_some_and(|before| self.picture_of(window).is_ok_and(|now| now.changes(before).is_some())))
    }

    /// Sends a text to the field that has the focus, a few letters at a time. A browser tells where the focus is only when its page has worked
    /// through the letters, so the next ones wait until the field shows those before them and still has the focus. False when the field does not
    /// show all of the last ones.
    pub fn send_text(&mut self, field: &Control, text: &str) -> Result<bool, Stop> {
        let (letters, window, ear) = (text.chars().collect::<Vec<_>>(), field.window, self.ear(field)?);
        let (mut field, mut shown) = (field.clone(), self.text_of(field).unwrap_or_default());
        // A field with a value shows its letters, or its page stands still. What has none never shows them, as a game or the cells that an app draws
        // itself. A page can still be slow with them, and move the focus after that.
        let mut tells = match field.takes_value() {
            true => Some(true),
            false if is_chromium(window) => None,
            false => Some(false),
        };
        let (mut typed, mut took, mut all) = (0, true, true);
        self.mark(QUIET);
        while typed < letters.len() {
            // A field that shows only a part can make something shorter of the letters, or its page stands still. The next letter tells which.
            let one = took && !all;
            let mut piece: String = letters[typed..].iter().take(if one { 1 } else { PIECE }).collect();
            let blank = piece.trim().is_empty();
            if !blank && typed + piece.chars().count() < letters.len() {
                piece.truncate(piece.trim_end().len()); // nothing tells whether spaces at the end have come, so they go with the next letters
            }
            let there = self.stays_in(&field, typed)?;
            if !took {
                if tells == Some(true) && there.runtime_id() == field.runtime_id() {
                    return fail(format!(
                        "FAILED: {} {} takes no more letters after {typed}, so the rest was not typed; look before you repeat",
                        field.kind,
                        field.quoted()
                    ));
                }
                tells = tells.or(Some(false));
                shown = self.text_of(&there).unwrap_or_default();
                self.mark(QUIET);
            }
            field = there;
            let before = shown.clone();
            for (at, letter) in piece.char_indices() {
                // they can come at any letter
                if self.still_free(window).is_err() && !self.goes_on(&field, &before, &piece[..at], typed)? {
                    let typed = typed + piece[..at].chars().count();
                    return fail(format!(
                        "FAILED: the user has come to {} {} after {typed} letters, so the rest was not typed; look before you repeat",
                        field.kind,
                        field.quoted()
                    ));
                }
                self.s.sent = true;
                for unit in letter.encode_utf16(&mut [0; 2]) {
                    if class(ear) == SITE {
                        self.post(ear, WM_CHAR, *unit as usize, 1)?;
                    } else {
                        self.send(ear, WM_CHAR, *unit as usize, 1)?;
                    }
                }
            }
            let count = piece.chars().count();
            typed += count;
            let (last, start) = (typed == letters.len(), Instant::now());
            let mut since = start;
            let have_come = |shown: &str| {
                if blank && !last {
                    shown.chars().count() >= before.chars().count() + count
                } else {
                    new_letters(&before, shown) >= plain(&piece).chars().count()
                }
            };
            // on a busy PC a page can need seconds for them, and before the next ones the wait can be long: nothing is sent in it
            let limit = seconds(match tells {
                Some(false) => 0.1,
                Some(true) if !last => 5.0,
                _ => 2.0,
            });
            took = loop {
                let new = self.text_of(&field).unwrap_or_default();
                if new != shown {
                    (shown, since) = (new, Instant::now());
                }
                let part = shown != before;
                all = part && have_come(&shown);
                // after a part of a piece the rest of it can still come, and one new letter can be of that
                if all && !one || part && since.elapsed() > seconds(if last && !all { 2.0 } else { 0.4 }) {
                    break true;
                }
                let left = start.elapsed() > seconds(0.3) && !self.focused(&field);
                if left || tells == Some(false) && self.changed() || start.elapsed() > limit {
                    break part;
                }
                sleep(seconds(0.002));
            };
            if took {
                tells = Some(true);
            }
            if last && !all && self.secret_focus(window)? {
                return fail(
                    "FAILED: the focus has gone to a password field, which can have some of the last letters; look before you repeat",
                );
            }
        }
        Ok(all)
    }

    /// The user types while a text goes into a field: waits until they stop. False when they go on, or when the field has lost the focus or shows
    /// anything else than its text from before and the letters of this piece, so that the rest would mix with theirs.
    fn goes_on(&mut self, field: &Control, before: &str, sent: &str, typed: usize) -> Result<bool, Stop> {
        if !self.s.sent {
            self.pause(field.window)?;
        }
        if self.pause(field.window).is_err() || !self.focused(field) {
            return Ok(false);
        }
        if !field.takes_value() {
            return Ok(typed + sent.len() == 0); // it does not tell its text
        }
        self.until(1.0, 0.02, |app| Ok(has_only(before, sent, &app.text_of(field).unwrap_or_default())))
    }

    /// Whether the window has a password field.
    pub fn has_secret(&self, window: isize) -> Result<bool, Stop> {
        let uia = uia()?;
        Ok(uia.first(&uia.window(window)?, &uia.is(UIA_IsPasswordPropertyId, true)?)?.is_some())
    }

    /// Whether a password field has the focus.
    pub fn secret_focus(&self, window: isize) -> Result<bool, Stop> {
        let uia = uia()?;
        let secret = unsafe {
            uia.api.CreateAndCondition(&uia.is(UIA_HasKeyboardFocusPropertyId, true)?, &uia.is(UIA_IsPasswordPropertyId, true)?)?
        };
        Ok(uia.first(&uia.window(window)?, &secret)?.is_some())
    }

    /// Fails when the focus has gone to another control: the rest of a text would go there, also when that is a field for a password. A page
    /// can also put the same field anew, and Chrome says of the marked entry in the list of a field that it has the focus. Returns the field that
    /// has it now.
    fn stays_in(&mut self, field: &Control, typed: usize) -> Result<Control, Stop> {
        let (mut there, mut secret) = (None, false);
        self.until(0.15, 0.01, |app| {
            if app.focused(field) {
                there = Some(field.clone());
                return Ok(true);
            }
            let Some(at) = app.focus_in(field.window).ok().flatten() else { return Ok(false) };
            secret = at.secret();
            if at.own_window() == at.window && !field.takes_value() {
                there = Some(at); // the letters went to the window, and now it names no control with the focus
            } else if matches!(at.kind, "ListItem" | "TreeItem" | "DataItem" | "MenuItem") {
                there = Some(field.clone());
            } else if (at.kind, &at.name) == (field.kind, &field.name) && !secret {
                there = Some(at);
            }
            Ok(there.is_some())
        })?;
        match there {
            Some(there) => Ok(there),
            None => fail(format!(
                "FAILED: the focus has left {} {} after {typed} letters, so the rest was not typed{}; look before you repeat",
                field.kind,
                field.quoted(),
                if secret { ". It went to a password field, which can have some of the last letters" } else { "" }
            )),
        }
    }

    /// Fails for a text with a line break where that would be the Enter key, which in a chat sends the text: a message to a window cannot hold the
    /// Shift key. Only --enter and --key press Enter.
    pub fn no_line_break(&self, field: &Control, text: &str) -> Result<(), Stop> {
        if !text.contains('\n') {
            return Ok(());
        }
        let page = !field.can_type(); // --type and --enter do not take a table or a window by its name
        let name = match field.named {
            _ if page => "page".into(),
            true => format!("\"{}\"", cut(&field.name, 90)),
            false => "\"NAME\"".into(),
        };
        let lines = if field.several_lines() {
            format!(
                ". When Enter begins a new line there, go line by line: --type {name} \"line 1\" --key page enter --type page \"line 2\""
            )
        } else {
            String::new()
        };
        let enter = if page {
            "To press Enter".into()
        } else {
            format!("To press Enter after the text: --enter {name} \"the text\"; without a text")
        };
        fail(format!(
            "FAILED: a line break in a text can only be the Enter key in this field, and in a chat that sends the text, so nothing was typed. {enter}: --key {name} enter{lines}"
        ))
    }

    pub fn text_of(&self, c: &Control) -> Result<String, Stop> {
        Ok(c.now::<windows::core::BSTR>(UIA_ValueValuePropertyId)?.unwrap_or_default().to_string())
    }

    /// Selects the old text, so that the first letter replaces it.
    pub fn select_all(&mut self, c: &Control) -> Result<(), Stop> {
        if c.text_in().is_empty() {
            return Ok(());
        }
        let p = c.pattern::<IUIAutomationTextPattern>(UIA_TextPatternId)?;
        let whole = unsafe { p.DocumentRange()? };
        unsafe { whole.Select()? };
        self.until(0.4, 0.004, |_| {
            let length = |range: IUIAutomationTextRange| unsafe { range.GetText(-1) }.map(|text| text.to_string().trim().chars().count());
            let chosen = unsafe { p.GetSelection()?.GetElement(0) };
            Ok(chosen.and_then(length).is_ok_and(|n| length(whole.clone()).is_ok_and(|all| n >= all)))
        })?;
        Ok(())
    }

    /// Replaces the text of a field in a page letter by letter, as a person would. Editors often keep only such text.
    pub fn type_keys(&mut self, c: &Control, text: &str) -> Result<(), Stop> {
        let text = lines(text);
        let several = text.contains('\n');
        // an editor has parts, unless it is empty
        let is_editor =
            || -> Result<bool, Stop> { Ok(found(unsafe { uia()?.api.RawViewWalker()?.GetFirstChildElement(&c.e) })?.is_some()) };
        // Letter by letter a long text takes seconds. A field that is no editor takes all of it at once too, wherever the focus is.
        let at_once = several || text.len() > LONG && c.kind == "Edit" && c.takes_value();
        if several && (!c.several_lines() || is_editor()?) {
            return self.no_line_break(c, &text);
        }
        self.drawn(c.window, 0.15)?;
        self.focus(c)?;
        let lost = || fail(format!("FAILED: the page took the focus away from {}, so nothing was typed", c.line(120)));
        let hint = plain(&c.name); // an empty editor can show its own name as a hint
        let empty = |app: &mut Self| {
            let shows = plain(&app.text_of(c)?);
            Ok(shows.is_empty() || shows == hint && is_editor()?)
        };
        let mut cleared = false;
        for pause in [0.0, 0.2, 0.5] {
            // some editors notice the selection only a moment later
            cleared = empty(self)?;
            if cleared {
                break;
            }
            self.select_all(c)?;
            sleep(seconds(pause));
            if !self.focused(c) {
                return lost();
            }
            self.mark(QUIET);
            self.key(c.window, "backspace")?;
            self.until(0.15, 0.008, empty)?;
        }
        if !cleared && !empty(self)? {
            self.select_all(c)?; // a field that is never empty
        }
        if !self.focused(c) {
            return lost();
        }
        // a new page can still drop letters, so the rest waits for the first one
        let mut rest = &text[..];
        if let Some(first) = text.chars().next().filter(|c| !c.is_whitespace()) {
            if empty(self)? {
                let first = &text[..first.len_utf8()];
                let mut shows = self.send_text(c, first)? || !empty(self)?;
                if !shows && self.unchanged() {
                    self.focus(c)?; // the browser has dropped it
                    self.key(c.window, "end")?;
                    self.key(c.window, "backspace")?; // a letter that is only late stands before this key
                    shows = self.send_text(c, first)? || !empty(self)?;
                }
                if !shows {
                    return fail(format!(
                        "FAILED: {} {} shows \"\" after the typing of the first letter, so the rest was not typed; look before you repeat",
                        c.kind,
                        c.quoted()
                    ));
                }
                rest = &text[first.len()..];
            }
        }
        if at_once && (several || !is_editor()?) {
            if is_editor()? {
                self.key(c.window, "end")?;
                self.key(c.window, "backspace")?;
                return self.no_line_break(c, &text);
            }
            // As a value a text gets past the longest length that a page allows. A field that is full takes no key, so the last letter comes as one.
            let value = c.pattern::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
            let set = |app: &mut Self, text: &str| {
                let (value, text) = (value.clone(), text.into());
                app.act(c, move || unsafe { value.SetValue(&text) })
            };
            let (most, end) = text.split_at(text.trim_end().char_indices().last().map_or(0, |(i, _)| i));
            let end = end.split('\n').next().unwrap_or_default(); // a line break would be the Enter key
            set(self, most)?;
            self.until(2.0, 0.004, |app| Ok(plain(&app.text_of(c)?) == plain(most)))?;
            if !self.send_text(c, end)? {
                return fail(format!(
                    "FAILED: {} {} does not take the end of the text, so the text can be longer than the field allows; look before you repeat",
                    c.kind,
                    c.quoted()
                ));
            }
            return if most.len() + end.len() < text.len() { set(self, &text) } else { Ok(()) };
        }
        self.send_text(c, rest)?;
        Ok(())
    }

    /// Before keys for "whatever has the focus": makes the window the active one, which can also bring the focus back to a control,
    /// and fails when no control says that it has it, or when that is a password field. Returns the control.
    pub fn activate_focus(&mut self, window: isize) -> Result<Control, Stop> {
        self.activate(window)?;
        let mut at = None;
        self.until(0.4, 0.02, |app| {
            at = app.focus_in(window)?;
            Ok(at.is_some())
        })?;
        let Some(at) = at else {
            return fail("FAILED: no control in this window has the focus, so no key was sent; use the name of a control instead of page");
        };
        if at.secret() || self.secret_focus(window)? {
            return fail("REFUSED: a password field has the focus");
        }
        Ok(at)
    }

    // ---------------------------------------------------------------- controls that the app notices only another way

    /// Does something to a control by UI Automation.
    pub fn act(&mut self, c: &Control, action: impl FnOnce() -> windows::core::Result<()> + 'static) -> Result<(), Stop> {
        self.mark(QUIET);
        let result = self.apart(c.window, CALL, action)?;
        if let Some(e) = result.as_ref().err().filter(|e| e.code().0 == GONE && is_chromium(c.window)) {
            return Err(e.clone().into()); // Chromium looks for the control before it does anything with it
        }
        self.s.sent = true;
        match result {
            Err(e) if exists(c.window) => fail(format!(
                "FAILED: {} was used, but the program did not answer ({:#x}); look before you repeat",
                c.line(120),
                e.code().0
            )),
            _ => Ok(()), // an error of a window that the action has closed is none
        }
    }

    /// Works in a thread of its own, because some programs come back only when the dialog has closed that they open. So it is enough when a window
    /// has opened and the program works through its messages. A window that has nothing to do with this one, as a reminder, says nothing about
    /// the action: only one with the same main window counts, or any when this one is out of use or has gone. One without a title bar always counts,
    /// because a menu of Qt belongs to no window. `limit`: the seconds without such a window.
    pub fn apart(
        &mut self,
        window: isize,
        limit: f64,
        action: impl FnOnce() -> windows::core::Result<()> + 'static,
    ) -> Result<windows::core::Result<()>, Stop> {
        self.unasked(window)?;
        struct Moved<T>(T);
        unsafe impl<T> Send for Moved<T> {} // all threads are in the multi-threaded apartment
        let (program, before, action, (done, answer)) = (pid_of(window), program_windows(window), Moved(action), channel());
        let (acts, (works, ended)) = (watch::acts(window), channel::<()>());
        let began = Instant::now();
        thread::spawn(move || {
            let (action, _works) = (action, works); // all of it, and not only what is in it
            _ = done.send((action.0)());
        });
        // the program can open a window in front long after this step, so the guard stays until the call has come back
        thread::spawn(move || {
            let _acts = acts;
            _ = ended.recv_timeout(seconds(CALL));
        });
        let counts = |w: &isize| !before.contains(w) && (!has_bar(*w) || owner(*w) == owner(window) || !visible(window) || !in_use(window));
        let (opened, result) = loop {
            if let Ok(result) = answer.recv_timeout(Duration::from_millis(20)) {
                break (None, result);
            }
            let new = if began.elapsed() > PATIENCE { windows_of(program).into_iter().find(counts) } else { None };
            if new.is_some_and(answers) {
                break (new, Ok(()));
            }
            if began.elapsed() > seconds(limit) {
                break (None, Err(SILENT.into()));
            }
            if let Err(gone) = self.run.alive() {
                self.s.sent = true;
                return Err(gone); // the next run of the session waits for this one
            }
        };
        if opened.is_some() || result.as_ref().is_err_and(|e| e.code() == SILENT) {
            replies(opened.filter(|_| !exists(window)).unwrap_or(window)); // the next look has to know whether it still answers
        }
        Ok(result)
    }

    /// The window of the classic control that this control is or belongs to, and its class.
    pub fn classic(&self, c: &Control) -> Result<Option<(isize, String)>, Stop> {
        if is_chromium(c.window) || !matches!(c.framework().as_str(), "" | "Win32" | "WinForm") {
            return Ok(None);
        }
        let walker = unsafe { uia()?.api.ControlViewWalker()? };
        let mut e = Some(c.e.clone());
        while let Some(at) = e {
            let window = unsafe { at.CurrentNativeWindowHandle()? }.0 as isize;
            if window != 0 {
                return Ok(Some((window, format!("{} {}", class(window), real_class(window)).to_lowercase())));
            }
            e = found(unsafe { walker.GetParentElement(&at) })?;
        }
        Ok(None)
    }

    /// Chooses a classic radio button, tab, list entry or drop-down entry with the messages of a real click: UI Automation only
    /// changes the screen there, and the app never hears of it. False if it is not one of these.
    pub fn classic_select(&mut self, c: &Control, entry: &str) -> Result<bool, Stop> {
        // the drop-downs in the dialogs for files are classic ones in a window of another kind
        let inside = || Some((c.own_window(), "combobox".to_string())).filter(|(own, _)| c.kind == "ComboBox" && class(*own) == "ComboBox");
        let Some((window, class)) = self.classic(c)?.or_else(inside) else { return Ok(false) };
        if c.kind == "RadioButton" && class.contains("button") {
            if is_busy(window) {
                return self.quiet_click(c); // the message would bring the focus with it
            }
            self.s.sent = true;
            self.send(window, BM_CLICK, 0, 0)?;
            return Ok(true);
        }
        if c.kind == "TabItem" && class.contains("systabcontrol32") {
            let Some(index) = place_in(window, UIA_TabItemControlTypeId, c)? else { return Ok(false) };
            self.s.sent = true;
            self.send(window, 0x1330, index, 0)?; // TCM_SETCURFOCUS
            return Ok(true);
        }
        let (look_up, choose, notices): (_, _, &[usize]) = if class.contains("combobox") {
            (CB_FINDSTRINGEXACT, CB_SETCURSEL, &[9, 1]) // CBN_SELENDOK, CBN_SELCHANGE
        } else if class.contains("listbox") {
            (LB_FINDSTRINGEXACT, LB_SETCURSEL, &[1]) // LBN_SELCHANGE
        } else {
            return Ok(false);
        };
        let entry = crate::start::wide(entry.as_ref());
        let mut index = self.send(window, look_up, usize::MAX, entry.as_ptr() as isize)?;
        if index < 0 {
            return Ok(false);
        }
        if c.kind == "ListItem" && self.send(window, look_up, index as usize, entry.as_ptr() as isize)? != index {
            // another one has this text too
            let Some(place) = place_in(window, UIA_ListItemControlTypeId, c)? else { return Ok(false) };
            index = place as isize;
        }
        self.s.sent = true;
        self.send(window, choose, index as usize, 0)?;
        for code in notices {
            let (parent, command) = parent(window, *code);
            self.send(parent, WM_COMMAND, command, window)?;
        }
        Ok(true)
    }

    /// The first entries of a classic drop-down in which nobody can type, read while it is closed. None when it has this value, for any other
    /// control, and for a box that draws its entries itself: it has no texts for them.
    pub fn box_entries(&mut self, c: &Control, value: &str) -> Result<Option<Vec<String>>, Stop> {
        let window = c.own_window();
        let style = unsafe { GetWindowLongW(window as HWND, GWL_STYLE) };
        let drawn = style & (CBS_OWNERDRAWFIXED | CBS_OWNERDRAWVARIABLE) != 0 && style & CBS_HASSTRINGS == 0;
        if c.kind != "ComboBox" || window == 0 || real_class(window) != "ComboBox" || style & 3 != CBS_DROPDOWNLIST || drawn {
            return Ok(None);
        }
        let value = crate::start::wide(value.as_ref());
        if self.send(window, CB_FINDSTRINGEXACT, usize::MAX, value.as_ptr() as isize)? >= 0 {
            return Ok(None);
        }
        let mut entries = Vec::new();
        for i in 0..self.send(window, CB_GETCOUNT, 0, 0)?.clamp(0, 40) as usize {
            let mut text = vec![0u16; self.send(window, CB_GETLBTEXTLEN, i, 0)?.max(0) as usize + 1];
            let length = self.send(window, CB_GETLBTEXT, i, text.as_mut_ptr() as isize)?.max(0) as usize;
            entries.push(quote(&String::from_utf16_lossy(&text[..length.min(text.len())]), 90));
        }
        Ok(Some(entries))
    }

    /// A click on a classic checkbox or radio button while the user types in this program: what the app hears of a click, without the
    /// focus that comes with a real one. False if the control is not one of these.
    pub fn quiet_click(&mut self, c: &Control) -> Result<bool, Stop> {
        let Some((window, _)) = self.classic(c)?.filter(|(window, class)| *window == c.own_window() && class.contains("button")) else {
            return Ok(false);
        };
        match unsafe { GetWindowLongW(window as HWND, GWL_STYLE) } & BS_TYPEMASK {
            BS_CHECKBOX | BS_3STATE | BS_RADIOBUTTON | BS_OWNERDRAW => {} // the app itself changes it
            BS_AUTOCHECKBOX | BS_AUTO3STATE => {
                let on = self.send(window, BM_GETCHECK, 0, 0)?;
                self.s.sent = true;
                self.send(window, BM_SETCHECK, (on == 0) as usize, 0)?;
            }
            BS_AUTORADIOBUTTON => {
                self.s.sent = true;
                for other in group(window) {
                    self.send(other, BM_SETCHECK, 0, 0)?;
                }
                self.send(window, BM_SETCHECK, 1, 0)?;
            }
            _ => return fail(BUSY),
        }
        self.s.sent = true;
        let (parent, command) = parent(window, BN_CLICKED as usize);
        self.post(parent, WM_COMMAND, command, window)?;
        Ok(true)
    }

    /// UI Automation waits for the end of a click in Windows Forms, so for the end of a dialog that it opens. A posted click does
    /// not. False if the control is no push button of Windows Forms.
    pub fn forms_click(&mut self, c: &Control) -> Result<bool, Stop> {
        let button = c.invokable()
            && !c.toggles()
            && !c.selectable()
            && c.own_window() != 0
            && c.framework() == "WinForm"
            && class(c.own_window()).contains(".BUTTON.");
        if button {
            self.mark(QUIET);
            self.free(c.window)?;
            self.s.sent = true;
            self.post(c.own_window(), BM_CLICK, 0, 0)?;
        }
        Ok(button)
    }

    /// For many classic controls UI Automation clicks with the user's mouse. It may click only those that are known to do without, and what
    /// Windows Forms draws itself; for the others the step fails.
    pub fn without_mouse(&self, c: &Control) -> Result<(), Stop> {
        const SAFE: [&str; 7] = ["button", "toolbarwindow32", "msctls_updown32", "scrollbar", "combobox", "listbox", "sysdatetimepick32"];
        let Some((window, class)) = self.classic(c)? else { return Ok(()) };
        let in_bar = window == c.window && c.kind == "MenuItem";
        if !in_bar && (SAFE.iter().any(|name| class.contains(name)) || class.starts_with("windowsforms10.window.") && window != c.window) {
            return Ok(());
        }
        fail(format!("FAILED: {} works only with the real mouse, which stays with the user (offhandy hands)", c.line(120)))
    }

    /// Sets the text of a field in a desktop app and takes the focus away from it, because many apps use a text only then.
    /// Messages make the app believe that. The window in front keeps the real focus. False when the app may still wait for that.
    pub fn put_text(&mut self, c: &Control, text: &str) -> Result<bool, Stop> {
        let (own, framework) = (c.own_window(), c.framework());
        let (qt, window) = (framework == "Qt", if own != 0 { own } else { c.window });
        let value = c.pattern::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
        let text = text.into();
        let set = move || unsafe { value.SetValue(&text) };
        let mut here = is_busy(c.window);
        let list = text_box(c);
        if here && (qt || list.is_some() || self.has_focus(c)?) {
            self.free(c.window)?; // a program that hears of the text of such a box can open its list
            here = false;
        }
        if here || own == 0 && !qt {
            self.act(c, set)?;
            return Ok(framework == "Chrome" || is_chromium(c.window));
        }
        self.post(window, WM_SETFOCUS, 0, 0)?;
        let mut result = Ok(());
        if qt {
            // the Tab key moves the text cursor to the field
            let mut tabs = 0;
            let at = |app: &Self| app.focus_in(c.window).ok().flatten().map(|c| c.runtime_id());
            while !self.focused(c) {
                let before = at(self);
                if tabs == 150 {
                    result =
                        fail(format!("FAILED: the Tab key does not reach {}, so it needs the real keyboard (offhandy hands)", c.line(120)));
                    break;
                }
                result = self
                    .free(c.window)
                    .and_then(|()| self.post(window, WM_KEYDOWN, 9, 0x000F0001))
                    .and_then(|()| self.post(window, WM_KEYUP, 9, 0xC00F0001));
                if result.is_err() {
                    break;
                }
                tabs += 1;
                sleep(seconds(0.03));
                // a field for several lines keeps the focus and writes the tab into its text: then that is the only one
                if before.is_some() && !self.until(0.3, 0.01, |app| Ok(at(app) != before))? {
                    result = fail(format!(
                        "FAILED: the Tab key does not leave the control that has the focus, and can stand in its text now, so {} was not set; look at the window",
                        c.line(120)
                    ));
                    break;
                }
            }
        }
        if result.is_ok() {
            result = self.free(c.window).and_then(|()| self.act(c, set));
            if let (Ok(()), Some(list)) = (&result, list) {
                result = self.tell_edited(list); // before the focus goes: many programs take a changed text over at that moment
            }
        }
        if !is_busy(c.window) {
            // else the focus there is theirs by now
            self.post(window, WM_KILLFOCUS, 0, 0)?;
        }
        sleep(seconds(0.1));
        let focus = queue_of(c.window).hwndFocus;
        if shares_front(c.window) && (focus as isize == window || unsafe { IsChild(window as HWND, focus) } != 0) {
            self.post(window, WM_SETFOCUS, 0, 0)?; // it really has the focus, and the user can go on there
        }
        result?;
        Ok(true)
    }

    /// A text that is set in a classic box with a list changes the screen only, and its program does not hear of it: it would go on with
    /// the old one. So the box says what it says when a user types. A list that the program opens then would stay over the windows of the user.
    fn tell_edited(&mut self, window: isize) -> Result<(), Stop> {
        let open = self.send(window, CB_GETDROPPEDSTATE, 0, 0)? != 0;
        for code in [CBN_EDITUPDATE, CBN_EDITCHANGE] {
            self.free(window)?;
            let (parent, command) = parent(window, code as usize);
            self.send(parent, WM_COMMAND, command, window)?;
        }
        if !open && exists(window) && self.send(window, CB_GETDROPPEDSTATE, 0, 0)? != 0 {
            self.send(window, CB_SHOWDROPDOWN, 0, 0)?;
        }
        Ok(())
    }

    /// The field in a box that shows no text itself, as in the older dialogs for a file and in those that open one.
    pub fn field_in(&self, c: &Control) -> Result<Option<Control>, Stop> {
        let silent = |window: isize| [window, parent(window, 0).0].iter().any(|w| real_class(*w) == "ComboBoxEx32");
        if c.kind != "ComboBox" || !self.classic(c)?.is_some_and(|(window, _)| silent(window)) {
            return Ok(None);
        }
        let uia = uia()?;
        Ok(uia.first(&c.e, &uia.is(UIA_ControlTypePropertyId, UIA_EditControlTypeId.0)?)?.map(|e| Control::new(e, c.window)))
    }

    /// The open field for the new name of a file, when this is that field or the cell with the name in the list of File Explorer.
    pub fn name_field(&mut self, c: &Control, name: &str) -> Result<Option<isize>, Stop> {
        let own = c.own_window();
        if own != 0 {
            if class(own) != "Edit" || file_view(own).is_none() {
                return Ok(None);
            }
            no_second_ending(&c.state(), name)?;
            return Ok(Some(own));
        }
        if c.framework() != "DirectUI" || c.id() != "System.ItemNameDisplay" {
            return Ok(None);
        }
        let Some(row) = c.row() else { return Ok(None) };
        let list = unsafe { row.pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.CurrentSelectionContainer()? };
        let window = unsafe { list.CurrentNativeWindowHandle()? }.0 as isize;
        let Some(view) = file_view(window) else { return Ok(None) };
        no_second_ending(&c.state(), name)?;
        // Not by the value of the cell: a question of Explorer about the name would hold that call, and nobody could read the question.
        self.free(c.window)?;
        self.select(&row)?;
        let alone = |_: &mut Self| {
            let chosen =
                unsafe { list.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)?.GetCurrentSelection()? };
            Ok(unsafe { chosen.Length()? == 1 } && row.fresh()?.selected())
        };
        if !self.until(2.0, 0.02, alone)? {
            return fail(format!("FAILED: {} is not the only chosen row, and all of them would get the new name", row.line(120)));
        }
        self.free(c.window)?;
        self.s.sent = true;
        self.post(view, WM_COMMAND, RENAME, 0)?;
        let mut field = None;
        self.until(3.0, 0.02, |_| {
            field = edit_in(window, &row); // not one that is still open on another file
            Ok(field.is_some())
        })?;
        if field.is_none() {
            return fail(format!("FAILED: {} opens no field for a new name; it may be one that cannot be renamed", row.line(120)));
        }
        Ok(field)
    }

    /// Writes the new name of a file into its open field and presses Enter. The field closes without the new name when it is told of a focus that
    /// its window does not have, so it is not. The key is posted, because a question of Explorer about the name would hold it.
    pub fn rename(&mut self, c: &Control, field: isize, name: &str) -> Result<(), Stop> {
        let (was, open) = (quote(&c.state(), 300), program_windows(c.window));
        let names = [name.trim()];
        // The rows with this name, without that of the field: another file can have the name already, and its row proves nothing.
        let others = |app: &mut Self| {
            let rows = app.called(&names, false, false, false)?;
            Ok::<_, Stop>(rows.iter().filter(|c| c.kind == "ListItem" && c.name == names[0] && !lies_in(field, c)).count())
        };
        let before = others(self)?;
        let text: Vec<u16> = name.encode_utf16().chain([0]).collect();
        self.free(c.window)?;
        self.mark(QUIET);
        self.s.sent = true;
        self.send(field, WM_SETTEXT, 0, text.as_ptr() as isize)?;
        self.free(c.window)?;
        self.post(field, WM_KEYDOWN, 13, 0x1C << 16 | 1)?;
        self.s.entered = true;
        let (uia, mut asks) = (uia()?, None);
        let done = self.until(5.0, 0.03, |app| {
            let done = !exists(field) && others(app)? > before;
            // after the look at the list, because the question can open during it
            asks = program_windows(c.window).into_iter().find(|w| !open.contains(w) && !title(*w).is_empty());
            Ok(asks.is_some() || done)
        })?;
        if let Some(window) = asks {
            let is_text = uia.is(UIA_ControlTypePropertyId, UIA_TextControlTypeId.0)?;
            let mut words = String::new();
            self.until(1.0, 0.03, |_| {
                let texts = all(&unsafe { uia.window(window)?.FindAllBuildCache(TreeScope_Subtree, &is_text, &uia.one)? })?;
                words = texts.into_iter().map(|e| Control::new(e, window).name).collect::<Vec<_>>().join(" ");
                Ok(!words.is_empty())
            })?;
            let (title, words) = (quote(&title(window), 90), quote(&words, 300));
            return fail(format!(
                "FAILED: the file does not have the name \"{name}\" yet: the window {title} has opened and says {words}. Answer it first"
            ));
        }
        if !done {
            return fail(format!(
                "FAILED: \"{name}\" was entered as the new name, but the list does not show that the file has it; look before you repeat"
            ));
        }
        let shown = if hides_endings() {
            "; this is the name that File Explorer shows: Windows hides and keeps the ending of a known file type"
        } else {
            ""
        };
        self.run.say(&format!("set the name of the file to \"{name}\", was {was}{shown}"));
        Ok(())
    }

    /// Whether this field can have the focus and lose it again without a sign for the user. Where Windows itself answers for a control, it would
    /// take the front window for that, so only WPF and WinUI count. The suggestions under a search field would close when it loses the focus, and
    /// the next step can want one of them.
    pub fn can_leave(&self, c: &Control) -> bool {
        let own_way = matches!(c.framework().as_str(), "WPF" | "XAML") && c.own_window() == 0;
        let focusable = || unsafe { c.e.CurrentIsKeyboardFocusable() }.is_ok_and(|yes| yes.as_bool());
        let suggests = || c.around().is_some_and(|field| field.class() == "AutoSuggestBox");
        own_way && matches!(c.kind, "Edit" | "ComboBox" | "Spinner") && !is_busy(c.window) && focusable() && !suggests()
    }

    /// Leaves a filled field with the Tab key, and returns what it is then. None when it has gone.
    pub fn leave(&mut self, c: &Control, text: &str) -> Result<Option<Control>, Stop> {
        let shown = c.fresh().map(|c| c.state()).unwrap_or_default();
        let left = self.focused(c) && self.key(window_for_keys(c), "tab").is_ok() && self.until(0.4, 0.01, |app| Ok(!app.focused(c)))?;
        self.settle()?;
        if !left {
            if c.fresh().is_ok_and(|now| now.state() != shown) {
                self.put_text(c, text)?; // the field has taken the key as a letter
            }
            self.run.say(MAY_WAIT);
        }
        Ok(c.fresh().ok())
    }
}

/// A text with one sign for each line break.
pub fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// At least so many letters have come into a field: those between the parts that both texts have at their beginning and at their end.
fn new_letters(before: &str, now: &str) -> usize {
    let [before, now] = [before, now].map(|text| plain(text).chars().collect::<Vec<_>>());
    let start = before.iter().zip(&now).take_while(|(a, b)| a == b).count();
    let end = before[start..].iter().rev().zip(now[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    now.len() - start - end
}

/// Whether a field shows its text from before with these letters somewhere in it, and nothing else.
fn has_only(before: &str, letters: &str, now: &str) -> bool {
    let [before, letters, now] = [before, letters, now].map(|text| text.chars().collect::<Vec<_>>());
    let fits = |at: usize| now[at..].starts_with(&letters) && now[at + letters.len()..] == before[at..] && now[..at] == before[..at];
    now.len() == before.len() + letters.len() && (0..=before.len()).rev().any(fits)
}

/// The window around a classic control, and the WM_COMMAND with which the control tells it something.
fn parent(window: isize, code: usize) -> (isize, usize) {
    let (parent, id) = unsafe { (GetAncestor(window as HWND, GA_PARENT) as isize, GetDlgCtrlID(window as HWND)) };
    (parent, code << 16 | id as u16 as usize)
}

/// The window of a classic box with a list in which someone can type, also when the control is the field in it.
fn text_box(c: &Control) -> Option<isize> {
    let mut window = c.own_window(); // not classic(): the box in a dialog for a file names another framework
    if window != 0 && real_class(window) == "Edit" {
        window = parent(window, 0).0;
    }
    let takes_text = || unsafe { GetWindowLongW(window as HWND, GWL_STYLE) } & 3 != CBS_DROPDOWNLIST;
    (window != 0 && real_class(window).to_lowercase().contains("combobox") && takes_text()).then_some(window)
}

/// The other classic radio buttons that go off when this one goes on: up to the next control that begins a group.
fn group(window: isize) -> Vec<isize> {
    let style = |w: isize| unsafe { GetWindowLongW(w as HWND, GWL_STYLE) };
    let next = |w: isize, way| unsafe { GetWindow(w as HWND, way) } as isize;
    let (mut out, mut at) = (Vec::new(), window);
    while style(at) as u32 & WS_GROUP == 0 {
        at = next(at, GW_HWNDPREV);
        if at == 0 {
            break;
        }
        out.push(at);
    }
    at = next(window, GW_HWNDNEXT);
    while at != 0 && style(at) as u32 & WS_GROUP == 0 {
        out.push(at);
        at = next(at, GW_HWNDNEXT);
    }
    out.retain(|w| class(*w).to_lowercase().contains("button") && style(*w) & BS_TYPEMASK == BS_AUTORADIOBUTTON);
    out
}

/// Whether the page has a control with this name and these edges at that point. Its first answer can be a guess from the edges of all controls,
/// without what lies over what: the right one comes a moment later.
fn page_has_at(page: isize, name: String, edges: [i32; 4], x: i32, y: i32) -> Option<bool> {
    unsafe {
        let mut root = std::ptr::null_mut();
        AccessibleObjectFromWindow(windows::Win32::Foundation::HWND(page as _), OBJID_CLIENT as u32, &IAccessible::IID, &mut root).ok()?;
        let root = IAccessible::from_raw(root);
        root.accHitTest(x, y).ok()?;
        sleep(seconds(0.1));
        let at = root.accHitTest(x, y).ok()?;
        // a number stands for the page itself: no control is there
        let mut at = if at.vt() == VT_I4 { root } else { IDispatch::try_from(&at).ok()?.cast::<IAccessible>().ok()? };
        for _ in 0..8 {
            let (mut left, mut top, mut w, mut h) = (0, 0, 0, 0);
            at.accLocation(&mut left, &mut top, &mut w, &mut h, &VARIANT::from(0)).ok()?;
            if [left, top, left + w, top + h].iter().zip(edges).all(|(a, b)| a.abs_diff(b) < 3)
                && at.get_accName(&VARIANT::from(0)).unwrap_or_default() == name
            {
                return Some(true);
            }
            let Some(parent) = at.accParent().ok().and_then(|parent| parent.cast().ok()) else { break };
            at = parent;
        }
        Some(false)
    }
}

/// The control in the older interface for screen readers. Inside a call of UI Automation Qt works on some clicks until the dialog that they open
/// has closed, and answers nothing meanwhile. By this way it goes on answering. None: it is not of Qt, or nothing there is the same for sure.
fn older(c: &Control) -> Option<IAccessible> {
    let button = c.framework() == "Qt" && !c.toggles() && !c.selectable() && !c.expands();
    let r = c.rect().filter(|_| button)?;
    unsafe {
        let (name, mut root) = (c.e.CurrentName().ok()?, ptr::null_mut());
        AccessibleObjectFromWindow(windows::Win32::Foundation::HWND(c.window as _), OBJID_CLIENT as u32, &IAccessible::IID, &mut root)
            .ok()?;
        let hit = IAccessible::from_raw(root).accHitTest((r[0] + r[2]) / 2, (r[1] + r[3]) / 2).ok()?;
        let at = IDispatch::try_from(&hit).ok()?.cast::<IAccessible>().ok()?;
        let (mut left, mut top, mut w, mut h) = (0, 0, 0, 0);
        at.accLocation(&mut left, &mut top, &mut w, &mut h, &VARIANT::from(0)).ok()?;
        let same = [left, top, left + w, top + h].iter().zip(r).all(|(a, b)| a.abs_diff(b) < 3);
        (same && at.get_accName(&VARIANT::from(0)).ok()? == name).then_some(at)
    }
}

/// Clicks a control without the mouse. The way is chosen before anything is sent.
pub fn invoke(c: &Control, p: &IUIAutomationInvokePattern) -> windows::core::Result<()> {
    match older(c) {
        Some(older) => unsafe { older.accDoDefaultAction(&VARIANT::from(0)) },
        None => unsafe { p.Invoke() },
    }
}

/// The place of an entry among those of its kind in a classic list or row of tabs.
fn place_in(window: isize, kind: UIA_CONTROLTYPE_ID, c: &Control) -> Result<Option<usize>, Stop> {
    let uia = uia()?;
    let entries = all(&unsafe { uia.window(window)?.FindAll(TreeScope_Children, &uia.is(UIA_ControlTypePropertyId, kind.0)?)? })?;
    Ok(entries.iter().position(|entry| unsafe { uia.api.CompareElements(entry, &c.e) }.is_ok_and(|same| same.as_bool())))
}

/// So many letters can be on their way at the same time: no more than these reach another control when the page moves the focus.
const PIECE: usize = 10;

/// The length from which a text goes into a plain field at once.
const LONG: usize = 300;

/// Seconds without a change after which a window counts as quiet.
pub const QUIET: f64 = 0.045;

#[cfg(test)]
mod tests {
    use super::{has_only, new_letters};

    #[test]
    fn letters_of_the_user_are_noticed() {
        for (before, letters, now, only) in [
            ("", "Hel", "Hel", true),
            ("Dear ", "Ann", "Dear Ann", true),
            ("ad", "bc", "abcd", true),
            ("abb", "ba", "ababb", true),
            ("same", "", "same", true),
            ("", "Hel", "Helx", false),
            ("", "Hel", "He", false),
            ("", "Hel", "Hex", false),
            ("same", "", "same ", false),
            ("ad", "bc", "abcx", false),
        ] {
            assert_eq!(has_only(before, letters, now), only, "{before} {letters} {now}");
        }
    }

    #[test]
    fn letters_count_when_they_have_come() {
        // a part of a text that repeats itself, spaces, a text in the middle, a hint and an old text that go away
        for (before, now, n) in [
            ("word word w", "word word word w", 4),
            ("ab", "ab  ", 0),
            ("ad", "abcd", 2),
            ("Message to all", "Hello", 5),
            ("old text", "a new one", 7),
            ("aaa", "aaaa", 1),
            ("", "", 0),
        ] {
            assert_eq!(new_letters(before, now), n, "{before} {now}");
        }
    }
}
