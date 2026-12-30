//! What a key does, done another way where a window in the background does not hear the key: Enter on an entry, scrolling, and the shortcuts of
//! menus.

use super::desk::{class, exists, is_chromium, owner, queue_of, title, windows};
use super::files::{is_explorer, may_open};
use super::input::{function_key, QUIET};
use super::menu::program_windows;
use super::place::is_wpf;
use super::steps::behind;
use super::uia::{uia, Control};
use super::{fail, seconds, App};
use crate::engine::page::Key;
use crate::engine::run::Stop;
use crate::engine::text::{norm, quote};
use crate::engine::win;
use crate::refuse;
use crate::start::wide;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindow, GW_CHILD};

/// The class of the windows in which WinUI hears keys. They must come as posted messages: it takes them in the message loop of the program.
pub const SITE: &str = "InputSiteWindowClass";

pub const NO_KEYS: &str = "FAILED: keys do not work in this app; use --set and then --click a button";

/// The keys that scroll.
pub const SCROLLS: [&str; 4] = ["pageup", "pagedown", "home", "end"];

/// What these keys do in nearly every program, in the words of its buttons.
const USUAL: [(&str, &str); 15] = [
    ("ctrl+a", "Select All"),
    ("ctrl+b", "Bold"),
    ("ctrl+c", "Copy"),
    ("ctrl+f", "Find"),
    ("ctrl+h", "Replace"),
    ("ctrl+i", "Italic"),
    ("ctrl+n", "New"),
    ("ctrl+o", "Open"),
    ("ctrl+p", "Print"),
    ("ctrl+s", "Save"),
    ("ctrl+u", "Underline"),
    ("ctrl+v", "Paste"),
    ("ctrl+x", "Cut"),
    ("ctrl+y", "Redo"),
    ("ctrl+z", "Undo"),
];

/// The window in this one that hears the keys: the first one of WinUI, else itself.
pub fn site_in(window: isize) -> isize {
    let site = wide(SITE.as_ref());
    let inner = |of: isize| unsafe { FindWindowExW(of as HWND, std::ptr::null_mut(), site.as_ptr(), std::ptr::null()) } as isize;
    match inner(window) {
        0 => window,
        site => site,
    }
}

/// The window that hears the keys for a control. WinUI has one for each part of a window, and takes keys only there.
pub fn window_for_keys(c: &Control) -> isize {
    let (bridge, site) = (wide("Microsoft.UI.Content.DesktopChildSiteBridge".as_ref()), wide(SITE.as_ref()));
    let inner = |window: isize, after: isize, class: &[u16]| unsafe {
        FindWindowExW(window as HWND, after as HWND, class.as_ptr(), std::ptr::null()) as isize
    };
    let Some([left, top, right, bottom]) = c.rect().filter(|_| c.framework() == "XAML") else { return c.window };
    let (x, y, mut part) = ((left + right) / 2, (top + bottom) / 2, inner(c.window, 0, &bridge));
    while part != 0 {
        let r = win::rect(part);
        if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) {
            break;
        }
        part = inner(c.window, part, &bridge);
    }
    match inner(if part != 0 { part } else { c.window }, 0, &site) {
        0 => c.window,
        site => site,
    }
}

/// The names of the keys that scroll a page step by step, so that it needs longer to stand still.
fn pause_after(key: &str) -> f64 {
    if SCROLLS.contains(&key) {
        0.15
    } else {
        QUIET
    }
}

/// The names of a combination in one order, also those of menus in other languages.
fn sorted(keys: &str) -> Vec<String> {
    let one = |key: &str| match key.trim().to_lowercase().as_str() {
        "strg" | "control" => "ctrl".into(),
        "del" => "delete".into(),
        "umschalt" | "maj" | "mayús" | "maiusc" => "shift".into(),
        key => key.into(),
    };
    let mut keys: Vec<String> = keys.split('+').map(one).collect();
    keys.sort();
    keys
}

impl App<'_, '_> {
    /// The window that hears the keys for the control with the focus. A classic control has its own.
    pub fn ear(&self, c: &Control) -> Result<isize, Stop> {
        if c.framework() == "Qt" {
            return fail(NO_KEYS);
        }
        Ok(self.classic(c)?.map_or_else(|| window_for_keys(c), |(window, _)| window))
    }

    /// Sends the keys one by one. Each can move the focus, so the next one waits for that, and none goes to a password field after it.
    /// A key that has no effect is no fault, except for Tab. So the others have the long wait only where they can lead to a password field:
    /// in a window that has one, and Enter and space in a field or on a button, which can bring one. Games and lists stay fast.
    /// `c`: the control that the first key is for.
    pub fn send_keys(&mut self, c: &Control, mut ear: isize, keys: &[String]) -> Result<(), Stop> {
        let (top, tab) = (c.window, |key: &String| key == "tab");
        let own = ear != top && class(ear) != SITE; // a classic control hears its keys without the focus
        if own && keys.iter().any(tab) {
            // only the message loop of its program does that, and it never sees this key
            return fail("FAILED: the Tab key does not move the focus in this window while it is in the background, so nothing was sent; use the name of the next control");
        }
        // a classic control has worked through its key when the message comes back
        let late = keys.len() > 1 && (is_chromium(top) || class(ear) == SITE);
        let secret = late && self.has_secret(top)?;
        let mut idle = Vec::new(); // the keys that had no effect in the long wait: the same one again, as in a game, does not wait so long
        let mut known = program_windows(top); // the caller has looked at the control with the focus
        for (i, key) in keys.iter().enumerate() {
            let (sent, next) = (keys[..=i].join(" "), keys[i + 1..].join(" "));
            let (mut before, mut still) = (None, None);
            let leads = |c: &Control| !matches!(c.kind, "Document" | "Pane" | "Group" | "Image" | "Custom") || c.can_type();
            let presses = |key: &str| matches!(key, "enter" | "space");
            let waits = tab(key)
                || late
                    && !next.is_empty()
                    && !idle.contains(&key)
                    && (secret || presses(&keys[i + 1]) || presses(key) && self.focus_in(top)?.is_some_and(|c| leads(&c)));
            if waits {
                // what an earlier step has changed must not count as an effect of this key
                self.until(0.5, 0.005, |app| Ok(app.last_change().is_none_or(|t| t.elapsed() > seconds(0.1))))?;
                before = self.focus_and_text(top)?;
                // Nothing tells that the focus has moved between controls that are only drawn, but then the window looks different.
                let unnamed = self.named_focus(top)?.is_none_or(|c| matches!(c.kind, "Table" | "DataGrid"));
                if tab(key) && unnamed && self.draws_focus(top)? {
                    still = Some(self.quiet_picture(top)?);
                }
            }
            if presses(key) {
                // the keys before it can have gone to another control
                let hears = if own { None } else { self.focus_in(top)? }.map_or_else(|| c.fresh(), Ok)?;
                self.may_use(&hears)?;
                if key == "enter" {
                    self.stays_here(&hears)?;
                    may_open(&hears, true)?;
                    // after other keys the field can still tell its old text
                    refuse::address_bar(&hears, &if i == 0 { hears.state() } else { sent.clone() }).map_or(Ok(()), fail)?;
                }
                self.may_press(top, &known)?;
            }
            known.retain(|window| *window != top);
            self.mark(pause_after(key));
            self.key(ear, key)?;
            if waits {
                // A busy page moves the focus late, and until then the next key would go where nobody knows. An editor writes the tab.
                let at = Instant::now();
                let done = self.until(3.0, 0.01, |app| {
                    if !exists(top) {
                        return Ok(true);
                    }
                    if let Some(still) = &still {
                        return app.has_heard(top, still);
                    }
                    let now = app.focus_and_text(top)?;
                    // what changes elsewhere in a page is no effect of Tab when its field shows that it still has the focus
                    let kept = tab(key) && now.is_some() && now == before;
                    Ok(now.is_some() && now != before || !kept && app.changed() && at.elapsed() > seconds(0.4))
                })?;
                if done {
                    idle.clear();
                } else {
                    idle.push(key);
                }
                if !done && tab(key) {
                    let rest = if next.is_empty() { String::new() } else { format!(", so \"{next}\" was not sent") };
                    return fail(format!("FAILED: the focus has not moved after \"{sent}\"{rest}; look before you repeat"));
                }
            }
            if next.is_empty() || !exists(top) {
                continue;
            }
            self.settle()?;
            if exists(top) && self.secret_focus(top)? {
                return fail(format!("REFUSED: a password field has the focus after \"{sent}\", so \"{next}\" was not sent"));
            }
            if exists(top) && self.hears_itself(top) && self.named_focus(top)?.is_none() && self.has_secret(top)? {
                return fail(format!(
                    "REFUSED: the window names a password field after \"{sent}\", but not where the focus is, so \"{next}\" was not sent"
                ));
            }
            if let Some(c) = if tab(key) { self.focus_in(top)? } else { None } {
                ear = self.ear(&c)?; // each part of a WinUI window has its own
            }
        }
        Ok(())
    }

    /// The control that has the focus in this window. The window itself when none says so, but Windows does: the cells of a spreadsheet can be only
    /// a drawing, and then nothing names the one with the focus.
    pub fn focus_in(&self, window: isize) -> Result<Option<Control>, Stop> {
        let at = self.named_focus(window)?;
        Ok(if at.is_none() && self.draws_focus(window)? { Some(Control::new(uia()?.window(window)?, window).fresh()?) } else { at })
    }

    /// The control that says that it has the focus.
    pub fn named_focus(&self, window: isize) -> Result<Option<Control>, Stop> {
        let uia = uia()?;
        let at = uia.first(&uia.window(window)?, &uia.is(UIA_HasKeyboardFocusPropertyId, true)?)?;
        Ok(at.map(|e| Control::new(e, window)))
    }

    /// Whether the keys go to the window itself, which has no other window in it and draws its controls. Chromium and WPF always name theirs.
    fn hears_itself(&self, window: isize) -> bool {
        let whole = queue_of(window).hwndFocus as isize == window && unsafe { GetWindow(window as HWND, GW_CHILD) }.is_null();
        whole && !is_chromium(window) && !is_wpf(window)
    }

    /// The same, but not with a password field in it: that could be the one with the focus.
    fn draws_focus(&self, window: isize) -> Result<bool, Stop> {
        Ok(self.hears_itself(window) && !self.has_secret(window)?)
    }

    /// What a Tab key changes: the control with the focus, or its text.
    fn focus_and_text(&self, window: isize) -> Result<Option<(Arc<str>, String)>, Stop> {
        Ok(self.named_focus(window)?.map(|c| (c.runtime_id(), self.text_of(&c).unwrap_or_default())))
    }

    /// Enter on an entry of a list, a table or a tree opens it. False when its program gives UI Automation no way for that.
    pub fn open_entry(&mut self, c: &Control) -> Result<bool, Stop> {
        if is_chromium(c.window) || !c.invokable() || c.framework() == "WPF" || self.classic(c)?.is_some() {
            return Ok(false); // in WPF that begins to edit the row, and in a classic list Windows does it with the user's mouse
        }
        let own = self.run.own_chrome();
        let (before, name) = (windows(&own), title(c.window));
        let titles: Vec<(isize, String)> = before.iter().map(|window| (*window, title(*window))).collect();
        self.use_pattern(c, UIA_InvokePatternId, false, |p: IUIAutomationInvokePattern| unsafe { p.Invoke() })?;
        // a window that the user opens meanwhile is no sign that this has worked
        let file = Path::new(&c.name).file_stem().map_or(norm(&c.name), |file| norm(&file.to_string_lossy()));
        let named = |title: &&String| norm(title).contains(&file);
        // in a new window, or in one that its program had already
        let shows =
            || windows(&own).into_iter().map(|w| (w, title(w))).any(|one| one.0 != c.window && named(&&one.1) && !titles.contains(&one));
        let mut new: Vec<String> = Vec::new();
        // in File Explorer the change can be only the row, which is chosen now
        let sure = !is_explorer(c.window);
        let opened = self.until(2.0, 0.03, |app| {
            new = windows(&own).into_iter().filter(|w| !before.contains(w)).map(title).filter(|title| !title.is_empty()).collect();
            Ok(shows() || !exists(c.window) || title(c.window) != name || sure && app.changed())
        })?;
        let new = new
            .iter()
            .find(named)
            .or(new.first())
            .map_or(String::new(), |title| format!("the window {} has opened since then", quote(title, 90)));
        if !opened && self.changed() {
            self.run.say(&format!(
                "{} was told to open, but no window of it has come yet{}, so look whether it did",
                c.line(120),
                if new.is_empty() { new } else { format!("; {new}") }
            ));
            return Ok(true);
        }
        if !opened {
            let but = if new.is_empty() { "nothing has changed".into() } else { format!("only {new}, and it can be another one") };
            return fail(format!("FAILED: {} was opened as the Enter key does it, but {but}; look before you repeat it", c.line(120)));
        }
        let new = if new.is_empty() { new } else { format!("; {new}") };
        self.run.say(&format!("opened {}{new}", c.line(120)));
        Ok(true)
    }

    /// Posts a function key to the window itself: most programs take it in their message loop. It goes to the main window and not to a panel that
    /// belongs to it, unless a dialog has taken that out of use.
    pub fn press_in_window(&mut self, key: &str) -> Result<(), Stop> {
        let Some(top) = self.top_window()? else { return fail("FAILED: the window has closed") };
        let every = self.windows()?;
        let window = Some(owner(top)).filter(|main| !behind(*main) && every.contains(main)).unwrap_or(top);
        self.free(window)?;
        // UI Automation does not tell the focus of every window in the background, but Windows knows its classic control
        let field = Some(queue_of(window).hwndFocus as isize).filter(|field| *field != 0);
        let field = field.map(|field| Ok::<_, Stop>(Control::new(uia()?.window(field)?, window))).transpose()?;
        if field.is_some_and(|c| c.secret()) || self.focus_in(window)?.is_some_and(|c| c.secret()) {
            return fail("REFUSED: a password field has the focus");
        }
        let (before, windows) = (self.picture_of(window)?, self.windows()?);
        self.mark(QUIET);
        self.key(site_in(window), key)?;
        let changed = self.difference(window, &before, &windows, [0; 2])?.is_some();
        self.run.say(&format!("pressed {key}; the window looks {}", if changed { "different now" } else { "the same as before" }));
        Ok(())
    }

    /// A combination of keys, or a function key, in an app: a menu can say what it does there. False for keys that are none of these, and for a
    /// function key that is in no menu.
    pub fn shortcut(&mut self, keys: &str) -> Result<bool, Stop> {
        if Key::of(keys).is_none() {
            return Ok(false);
        }
        let real = format!("only the real keyboard can press \"{keys}\" in an app (offhandy hands)");
        let Some(window) = self.windows()?.first().copied().filter(|window| !is_chromium(*window)) else {
            return fail(format!("FAILED: {real}, so nothing was sent"));
        };
        let wanted = sorted(keys);
        let with_keys = |app: &mut Self| -> Result<Vec<String>, Stop> {
            Ok(app.keys_of_menus()?.into_iter().filter(|(_, known)| sorted(known) == wanted).map(|(path, _)| path).collect())
        };
        let mut paths = with_keys(self)?;
        if paths.is_empty() {
            self.settle()?;
            self.free(window)?;
            let none = self.just_read().is_some_and(|(every, _)| !every.iter().any(|c| c.kind == "MenuItem"));
            for menu in if none { Vec::new() } else { self.unknown_menus()? } {
                if self.look_into(&menu).is_ok() {
                    paths = with_keys(self)?;
                }
                if !paths.is_empty() {
                    break;
                }
            }
        }
        match &paths[..] {
            [path] => self.menu(path),
            [] if function_key(keys).is_some() => Ok(false),
            [] => {
                let usual = USUAL.iter().find(|(known, _)| sorted(known) == wanted);
                // only one with these very words: "Gallery" would be the nearest one to "Select All"
                let has = |c: &Control, word: &str| c.name.split(|l: char| !l.is_alphanumeric()).any(|own| own.eq_ignore_ascii_case(word));
                let does = |name: &str, c: &Control| c.can_click() && name.split(' ').all(|word| has(c, word));
                let mut hint = usual.map_or(Ok(String::new()), |(_, name)| self.nearest(name, &|c| does(name, c)))?;
                if hint.is_empty() {
                    hint = self.closed_menus()?;
                }
                fail(format!("FAILED: no menu entry that is known has the keys \"{keys}\", and {real}, so nothing was sent{hint}"))
            }
            _ => fail(format!(
                "FAILED: more than one menu entry has the keys \"{keys}\": \"{}\"; --click the right one",
                paths.join("\", \"")
            )),
        }
    }
}
