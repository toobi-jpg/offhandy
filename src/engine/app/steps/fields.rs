//! The steps that fill in a window: --set, --type and --key.

use super::behind;
use super::find::{said, Usable, CLOSED, KEY_ORDER, SET_ORDER, TYPE_ORDER};
use crate::engine::app::desk::{answers, exists, is_busy, is_chromium, owner, title};
use crate::engine::app::files::may_open;
use crate::engine::app::input::{function_key, lines, KEYS, MAY_WAIT, QUIET};
use crate::engine::app::keys::{window_for_keys, NO_KEYS, SCROLLS};
use crate::engine::app::menu::program_windows;
use crate::engine::app::uia::{all, found, uia, Control};
use crate::engine::app::{fail, App};
use crate::engine::args;
use crate::engine::run::{Stop, ENTRIES};
use crate::engine::text::{has, norm, number_text, on_or_off, plain, quote, same_number};
use crate::refuse;
use std::collections::{HashMap, HashSet};
use std::mem::replace;
use std::sync::Arc;
use windows::core::BSTR;
use windows::Win32::UI::Accessibility::*;

/// What --set and --enter look for. A button that stays on takes only on and off: any other value is for a field with a longer name.
pub(super) fn takes(c: &Control, value: &str) -> bool {
    (c.can_set() || is_chromium(c.window) && c.can_type()) && (c.kind != "Button" || on_or_off(value).is_some())
}

/// Whether an entry is in the list of this field, as far as the app says so.
fn is_entry_of(field: &Control, entry: &Control) -> bool {
    let look = || -> windows::core::Result<bool> {
        let api = &uia().map_err(|_| windows::core::Error::empty())?.api;
        unsafe {
            let mut lists = vec![field.e.clone()];
            if let Some(more) = found(field.e.CurrentControllerFor())? {
                lists.extend(all(&more)?);
            }
            let walker = api.RawViewWalker()?;
            let mut e = Some(entry.e.clone());
            for _ in 0..12 {
                let Some(at) = e else { break };
                if lists.iter().any(|list| api.CompareElements(list, &at).is_ok_and(|same| same.as_bool())) {
                    return Ok(true);
                }
                e = found(walker.GetParentElement(&at))?;
            }
        }
        Ok(false)
    };
    look().unwrap_or(false)
}

/// Those of these entries that the user could see: they belong to other lists than the one that a field opens next.
fn in_sight(entries: Vec<Control>) -> HashSet<Arc<str>> {
    entries.iter().filter(|c| ENTRIES.contains(&c.kind) && !c.offscreen()).map(Control::runtime_id).collect()
}

fn no_entry(c: &Control, value: &str, entries: &str) -> Result<(), Stop> {
    fail(format!("FAILED: {} has no entry \"{value}\". The entries are: {entries}", c.quoted()))
}

/// What the error about this key says to someone who wants to choose several rows with it.
fn chooses_rows(key: &str) -> &'static str {
    if key.starts_with("shift+") || matches!(key, "ctrl+a" | "ctrl+space") {
        "; --set ROW on adds a row to the chosen ones"
    } else {
        ""
    }
}

impl App<'_, '_> {
    /// The entries with this text that are in sight before a field opens its list.
    fn others(&mut self, c: &Control, value: &str) -> Result<HashSet<Arc<str>>, Stop> {
        if c.open_state() == 1 {
            Ok(HashSet::new())
        } else {
            Ok(in_sight(self.called(&[value.trim()], false, false, false)?))
        }
    }

    /// The entry with exactly this text in the open list of this field.
    pub(super) fn entry(&mut self, c: &Control, value: &str, others: &HashSet<Arc<str>>, limit: f64) -> Result<Option<Control>, Stop> {
        let mut entry = None;
        self.until(limit, 0.02, |app| {
            for page in [true, false] {
                let named = app.called(&[value.trim()], false, page, false)?;
                let mine = |e: &Control| !others.contains(&e.runtime_id()) || is_entry_of(c, e);
                entry = named.into_iter().find(|e| ENTRIES.contains(&e.kind) && norm(&e.name) == norm(value) && e.enabled() && mine(e));
                if entry.is_some() {
                    break;
                }
            }
            Ok(entry.is_some())
        })?;
        Ok(entry)
    }

    /// Takes the entry from the list that a field opens while someone types. Lists differ: some want a click without a mouse,
    /// some a real mouse, some the Enter key. False when no list has this entry.
    fn take_entry(&mut self, c: &Control, value: &str, others: &HashSet<Arc<str>>) -> Result<bool, Stop> {
        // what the page shows with this text beside the entries of lists, and whether the list still has the entry
        let around = |app: &mut Self| -> Result<_, Stop> {
            let (entries, near): (Vec<_>, Vec<_>) =
                app.called(&[value.trim()], true, true, false)?.into_iter().partition(|e| ENTRIES.contains(&e.kind));
            let mut shown: HashMap<(&str, String), usize> = HashMap::new();
            for e in near.into_iter().filter(|e| has(value, &e.name)) {
                *shown.entry((e.kind, e.name)).or_default() += 1;
            }
            Ok((shown, entries.iter().any(|e| norm(&e.name) == norm(value) && (!others.contains(&e.runtime_id()) || is_entry_of(c, e)))))
        };
        let mut before = None;
        let mut tried = 0;
        for way in ["click", "mouse", "enter"] {
            if tried == 2 {
                break; // nothing has changed after the first way, so one other way was right, and no more
            }
            let Some(entry) = self.entry(c, value, others, 0.7)? else {
                return if way == "click" {
                    Ok(false)
                } else {
                    fail(format!("FAILED: the list of {} has closed, but nothing shows \"{value}\"; look at the page", c.quoted()))
                };
            };
            // only now, because the list can have come late
            let before = match &before {
                Some(before) => before,
                None => before.insert(around(self)?.0),
            };
            let sent = replace(&mut self.s.sent, false);
            let result = match way {
                "click" if entry.invokable() => self.invoke(&entry),
                "click" => self.select(&entry),
                "mouse" => self.tap(&entry),
                _ => {
                    self.mark(QUIET);
                    self.key(c.window, "enter")
                }
            };
            let used = self.s.sent;
            self.s.sent |= sent;
            tried += usize::from(used);
            match result {
                Err(_) if !used => continue, // the list has closed under it, or something covers it
                result => result?,
            }
            // something new on the page shows the entry, or the field does and its list has closed
            let taken = self.until(0.8, 0.02, |app| {
                let (after, still_open) = around(app)?;
                Ok(after.iter().any(|(what, n)| before.get(what).is_none_or(|old| n > old))
                    || norm(&app.text_of(c)?) == norm(value) && (c.only_list() || !still_open))
            })?;
            if taken {
                return Ok(true);
            }
            if !self.unchanged() {
                return fail(format!(
                    "FAILED: \"{value}\" was clicked in the list of {}, but nothing shows it; look before you repeat",
                    c.quoted()
                ));
            }
        }
        fail(format!("FAILED: the list of {} does not take \"{value}\"", c.quoted()))
    }

    /// An entry of a drop-down in which nobody can type. Its list lies over the windows of the user, so it never stays open.
    fn pick(&mut self, c: &Control, value: &str) -> Result<(), Stop> {
        let result = self.pick_entry(c, value);
        if result.is_err() && c.fresh().is_ok_and(|c| c.open_state() == 1) {
            let _ = self.expand(c, false);
        }
        result
    }

    fn pick_entry(&mut self, c: &Control, value: &str) -> Result<(), Stop> {
        if norm(&self.text_of(c)?) == norm(value) {
            self.run.say(&format!("{} shows \"{value}\" already", c.quoted()));
            return Ok(());
        }
        let is_open = |c: &Control| c.now(UIA_ExpandCollapseExpandCollapseStatePropertyId).is_ok_and(|state| state == Some(1));
        self.activate(c.window)?;
        let others = self.others(c, value)?;
        let _ = self.focus(c); // else the first opening only brings the focus, and the list closes at once
        let mut entries = String::new();
        for _ in 0..2 {
            // a list can close again at once, when the page wakes up only now
            if !is_open(c) {
                self.expand(c, true)?;
                if !self.until(0.4, 0.008, |_| Ok(is_open(c)))? && self.unchanged() {
                    self.tap(c)?; // some lists open only for the mouse
                }
            }
            if self.take_entry(c, value, &others)? {
                self.run.say(&format!("chose \"{value}\" in {}", c.quoted()));
                return Ok(());
            }
            entries = self.entries()?;
            if is_open(c) && !entries.is_empty() {
                break;
            }
        }
        no_entry(c, value, &entries)
    }

    pub fn set_value(&mut self, name: &str, value: &str, check: bool) -> Result<(), Stop> {
        if let Some(cell) = self.cell(name)? {
            return self.set_control(cell, name, value, check);
        }
        // a text for a row is for its only cell, and only with the whole name of the row: the text can be the new name of a file
        let (number, whole) = (name.trim().starts_with('@'), said(name).map(norm));
        let named = |c: &Control| number || whole.contains(&norm(&c.name));
        let row = |c: &Control| check && c.enabled() && c.is_row() && !is_chromium(c.window) && named(c);
        let c = self.find(name, &|c| takes(c, value) || Self::row_takes(c, value) || row(c), SET_ORDER, 5.0)?;
        if !takes(&c, value) {
            self.reveal(&c);
            if !Self::row_takes(&c, value) {
                let cell = self.only_cell(&c)?;
                return self.set_control(cell, name, value, check);
            }
            return self.set_row(&c, value);
        }
        self.set_control(c, name, value, check)
    }

    fn set_control(&mut self, mut c: Control, name: &str, value: &str, check: bool) -> Result<(), Stop> {
        self.may_fill(&c)?;
        refuse::address_bar(&c, value).map_or(Ok(()), fail)?;
        if !check && c.is_browser_bar() {
            self.type_address(&c, c.in_web_toolbar(), value)?;
            self.s.entered = true;
            self.run.say(&format!("typed \"{value}\" and pressed enter in {}", c.quoted()));
            return Ok(());
        }
        self.reveal(&c);
        if let Some(field) = self.name_field(&c, value)? {
            return self.rename(&c, field, value);
        }
        let (mut wanted, was, mut before, here) = (value.to_string(), c.state(), c.shown(120), is_busy(c.window));
        let (mut waits, mut leaves, open) = (false, false, program_windows(c.window));
        self.mark(QUIET);
        if c.toggles() {
            if !check {
                return fail(format!("FAILED: the Enter key can turn {} back, so nothing was done; use --set", c.quoted()));
            }
            wanted = if self.on_or_off(&c, value)? { "On" } else { "Off" }.into();
            if was != wanted {
                // not in a row: the look for its place would choose the row
                if self.without_mouse(&c).is_err() && c.row().is_none() && self.ready_for_mouse(&c)?.is_some() {
                    return fail(format!("FAILED: {} cannot be set here; --click {} presses it at its place", c.line(120), c.quoted()));
                }
                self.toggle(&c)?;
            }
        } else if c.ranged() {
            let Some(number) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else {
                return fail(format!("FAILED: {} takes a number, not \"{value}\"", c.quoted()));
            };
            wanted = number_text(number);
            self.use_pattern(&c, UIA_RangeValuePatternId, true, move |p: IUIAutomationRangeValuePattern| unsafe { p.SetValue(number) })?;
        } else if c.kind == "RadioButton" {
            if norm(value) != norm(&c.name) && !self.on_or_off(&c, value)? {
                return fail(format!("FAILED: {} goes off only when another one of its group goes on, so set that one", c.quoted()));
            }
            wanted = "selected".into();
            if !self.classic_select(&c, &c.name)? {
                self.select(&c)?;
            }
        } else if c.only_list() {
            return self.pick(&c, value);
        } else if c.in_page()
            && matches!(c.kind, "Edit" | "Document" | "ComboBox")
            && c.can_type()
            && !(here && c.kind == "Edit" && c.takes_value())
        {
            let others = if c.kind == "ComboBox" && check { self.others(&c, value)? } else { HashSet::new() };
            self.type_keys(&c, value)?;
            if c.kind == "ComboBox" && check && self.take_entry(&c, value, &others)? {
                self.run.say(&format!("chose \"{value}\" in {}", c.quoted()));
                return Ok(());
            }
        } else if c.takes_value() {
            let field = self.field_in(&c)?;
            if let Some(field) = &field {
                before = field.shown(120);
            }
            let chosen = c.kind == "ComboBox" && self.classic_select(&c, value)?;
            c = field.unwrap_or(c);
            if !chosen {
                if c.framework() != "Qt" && self.classic(&c)?.is_none() {
                    // first, as with a user: the address bar of File Explorer writes its own text when it gets the focus
                    if !check {
                        self.focus(&c)?;
                    } else if self.can_leave(&c) {
                        leaves = self.focus(&c).is_ok();
                    }
                }
                waits = !self.put_text(&c, value)? && check;
            }
        } else if c.kind != "ComboBox" || !self.classic_select(&c, value)? {
            // a drop-down list without a text field. One of Windows chooses without opening: a dialog for files does not hear of an entry that
            // UI Automation has chosen in the open list
            let uia = uia()?;
            let entries = uia.is(UIA_ControlTypePropertyId, UIA_ListItemControlTypeId.0)?;
            let others =
                in_sight(self.each_root(false, |root| all(&unsafe { root.FindAllBuildCache(TreeScope_Subtree, &entries, &uia.one)? }))?);
            self.expand(&c, true)?;
            let entry = self.entry(&c, value, &others, 5.0);
            let result = match entry {
                Ok(Some(entry)) => self.select(&entry),
                Ok(None) => self.entries().and_then(|entries| no_entry(&c, value, &entries)),
                Err(stop) => Err(stop),
            };
            let closed = if c.fresh().is_ok_and(|c| c.open_state() == 1) { self.expand(&c, false) } else { Ok(()) };
            result.and(closed)?;
        }
        // before the Enter key of --enter a field can add the rest of an entry, and it need not be one of its list
        let typed = !check && c.kind == "ComboBox";
        let right = |n: &Control| {
            let shows = norm(&n.state());
            shows == norm(&wanted) || typed && shows.starts_with(&norm(&wanted)) || same_number(&wanted, &n.state())
        };
        let (mut new, done) = match self.read_until(&c, 2.0, &right) {
            Ok(answer) => answer,
            Err(_) => {
                let closed = self.until(0.3, 0.01, |_| Ok(!exists(c.window)))?; // its controls go first
                let why = match c.window {
                    _ if closed => "its window has closed",
                    window if !answers(window) => "the window does not answer",
                    _ => "the window has replaced the field",
                };
                self.run.say(&format!("set {} to \"{value}\"; {why}, so what it shows now is not checked", c.quoted()));
                return Ok(());
            }
        };
        if !done && !(is_chromium(c.window) && self.looked_up_again(&right, value, name, &|c| takes(c, value), SET_ORDER)?) {
            if let Some(entries) = self.box_entries(&c, value)? {
                return no_entry(&c, value, &entries.join(", "));
            }
            return fail(format!("FAILED: {} {} shows {} instead of \"{wanted}\"", c.kind, c.quoted(), quote(&new.state(), 300)));
        }
        if waits && leaves && program_windows(c.window) == open {
            let Some(now) = self.leave(&c, value)? else {
                self.run.say(&format!("set {} to \"{value}\"; the field has gone after that", c.quoted()));
                return Ok(());
            };
            let shows = now.state();
            if !right(&now) && (shows.is_empty() || shows == was) {
                let (kind, name) = (c.kind, c.quoted());
                return fail(format!(
                    "FAILED: {kind} {name} shows {} instead of \"{wanted}\" since it has lost the focus",
                    quote(&shows, 300)
                ));
            }
            new = now;
        } else if waits {
            self.run.say(MAY_WAIT);
        }
        if typed {
            self.run.say(&format!("typed \"{value}\" in {}", c.quoted()));
        } else {
            self.run.say(&format!("set {}, was {}", new.line(120), if before.is_empty() { "empty" } else { &before }));
        }
        Ok(())
    }

    /// What a value means for a control that is on or off. Nothing is guessed from another word.
    fn on_or_off(&self, c: &Control, value: &str) -> Result<bool, Stop> {
        on_or_off(value).map_or_else(|| fail(format!("FAILED: {} takes on or off, not \"{value}\"", c.quoted())), Ok)
    }

    /// What the open lists show, for the error about a missing entry.
    fn entries(&mut self) -> Result<String, Stop> {
        let names: Vec<String> =
            self.controls(false)?.into_iter().filter(|e| e.kind == "ListItem").take(40).map(|e| quote(&e.name, 90)).collect();
        Ok(names.join(", "))
    }

    /// A page can replace a field while someone types: the old one still answers, but with its old text. So the field is looked
    /// up anew before a step counts as failed. A heavy editor needs about 10 ms for each letter.
    fn looked_up_again(
        &mut self,
        right: &dyn Fn(&Control) -> bool,
        text: &str,
        name: &str,
        usable: Usable,
        order: &[&str],
    ) -> Result<bool, Stop> {
        self.until(2.5 + 0.025 * text.chars().count() as f64, 0.05, |app| {
            app.s.acted = None;
            Ok(app.find(name, usable, order, 0.2).is_ok_and(|c| right(&c)))
        })
    }

    /// The window that takes input now: the first one, or the dialog of it that waits for an answer. One with a title comes first, because a hint or
    /// a panel can stand there without one.
    pub fn top_window(&mut self) -> Result<Option<isize>, Stop> {
        let every = self.windows()?;
        let Some(main) = every.first().copied() else { return Ok(None) };
        let mut dialogs = every;
        dialogs.retain(|w| *w != main && owner(*w) == owner(main) && !behind(*w));
        let dialog = dialogs.iter().find(|w| !title(**w).is_empty()).or(dialogs.first());
        Ok(Some(*dialog.filter(|_| behind(main)).unwrap_or(&main)))
    }

    /// The control that has the focus, which the name "page" means in --type and --key.
    fn page_focus(&mut self) -> Result<Control, Stop> {
        let Some(window) = self.top_window()? else { return fail(CLOSED) };
        self.drawn(window, 0.15)?;
        self.activate_focus(window)
    }

    /// Refuses a password field and a page for signing in. The page can have become one while the step waited for its field, and a frame in it is a
    /// page too.
    fn may_fill(&mut self, c: &Control) -> Result<(), Stop> {
        if c.secret() {
            return fail("REFUSED: this is a password field");
        }
        self.no_sign_in("set")?;
        self.no_sign_in_around(c)
    }

    /// Types into the control that has the focus, where its text cursor stands.
    fn type_there(&mut self, field: &Control, text: &str) -> Result<(), Stop> {
        self.no_line_break(field, &lines(text))?;
        self.may_fill(field)?;
        refuse::address_bar(field, text).map_or(Ok(()), fail)?;
        let shown = self.send_text(field, text)?;
        if !shown && field.takes_value() {
            return fail(format!(
                "FAILED: \"{text}\" was sent, but {} {} does not show all of it; look before you repeat",
                field.kind,
                field.quoted()
            ));
        }
        self.run.say(&format!("typed \"{text}\"{}", if shown { "" } else { "; the field does not show all of it, so check the result" }));
        Ok(())
    }

    pub fn type_step(&mut self, name: &str, text: &str) -> Result<(), Stop> {
        if name == "page" {
            let field = self.page_focus()?;
            return self.type_there(&field, text);
        }
        // an editor that has no value, as one of WPF with letters in several styles
        let styled = |c: &Control| {
            let [value, letters] =
                [UIA_IsValuePatternAvailablePropertyId, UIA_IsTextPatternAvailablePropertyId].map(|pattern| c.is(pattern));
            c.kind == "Document" && c.enabled() && letters && !value && !is_chromium(c.window)
        };
        let usable = |c: &Control| c.can_type() || takes(c, text) || styled(c);
        let c = self.find(name, &usable, TYPE_ORDER, 5.0)?;
        self.may_fill(&c)?;
        if styled(&c) {
            self.no_line_break(&c, &lines(text))?;
            self.reveal(&c);
            self.focus(&c)?;
            self.select_all(&c)?;
            self.send_text(&c, text)?;
            if !self.until(2.0, 0.02, |_| Ok(plain(&c.text_in()) == plain(text)))? {
                return fail(format!("FAILED: \"{text}\" was sent, but {} shows another text; look before you repeat", c.line(120)));
            }
            self.run.say(&format!("typed \"{text}\" in {} {}", c.kind, c.quoted()));
            return Ok(());
        }
        if !c.in_page() || !c.can_type() {
            return self.set_control(c, name, text, true);
        }
        self.reveal(&c);
        self.type_keys(&c, text)?;
        let right = |shows: &str| plain(shows) == plain(text) || same_number(text, shows);
        let mut shows = String::new();
        let now = |c: &Control| c.now::<BSTR>(UIA_ValueValuePropertyId).ok().flatten().unwrap_or_default().to_string();
        let done = self.until(0.4, 0.008, |_| {
            shows = now(&c);
            Ok(right(&shows))
        })?;
        if !done && !self.looked_up_again(&|c| right(&now(c)), text, name, &usable, TYPE_ORDER)? {
            return fail(format!("FAILED: {} {} shows {} after the typing", c.kind, c.quoted(), quote(&shows, 300)));
        }
        let shown = if shows != text && same_number(text, &shows) { format!(", which shows {}", quote(&shows, 90)) } else { String::new() };
        self.run.say(&format!("typed \"{text}\" in {} {}{shown}", c.kind, c.quoted()));
        Ok(())
    }

    pub fn press(&mut self, name: &str, keys: &str, usable: Usable) -> Result<(), Stop> {
        let keys = args::keys(keys);
        if keys.is_empty() {
            return self.run.wrong(&format!("FAILED: --key {} names no key, so nothing was sent", quote(name, 90)));
        }
        if let Some(other) = keys.iter().find(|key| !KEYS.iter().any(|k| k.0 == *key)) {
            if keys.len() == 1 && self.s.browser.is_none() && ["alt+f4", "f4+alt"].contains(&other.as_str()) {
                return self.close_window();
            }
            let refused = |stop| match stop {
                Stop::Fail(why) => Stop::Fail(why + chooses_rows(other)),
                stop => stop,
            };
            if keys.len() == 1 && self.shortcut(other).map_err(refused)? {
                return Ok(());
            }
            if keys.len() > 1 || function_key(other).is_none() {
                return fail(format!(
                    "FAILED: the keys are {}, and one by one f1 to f12 and the keys of a menu entry, such as ctrl+s{}",
                    KEYS.map(|k| k.0).join(", "),
                    chooses_rows(other)
                ));
            }
            if name == "page" {
                return self.press_in_window(other);
            }
        }
        if name == "page" {
            // what has the focus now, for example after a --click in a canvas
            let c = self.page_focus()?;
            self.may_fill(&c)?;
            self.send_keys(&c, self.ear(&c)?, &keys)?;
            self.run.say(&format!("pressed {}", keys.join(" ")));
            return Ok(());
        }
        self.s.acted = None; // the same field as before
        let c = self.find(name, usable, KEY_ORDER, 5.0)?;
        if c.framework() == "Qt" {
            return fail(NO_KEYS);
        }
        self.may_fill(&c)?;
        self.may_use(&c)?;
        self.drawn(c.window, 0.15)?;
        self.reveal(&c);
        if keys == ["enter"] {
            may_open(&c, false)?;
        }
        if keys == ["enter"] && ENTRIES.contains(&c.kind) && (self.open_entry(&c)? || self.double_click(&c)?) {
            return Ok(());
        }
        let window = match self.classic(&c)? {
            Some((window, _)) if window != c.window => {
                self.free(c.window)?;
                window
            }
            // what cannot have the focus
            _ if keys.len() == 1
                && SCROLLS.contains(&&*keys[0])
                && !is_chromium(c.window)
                && !c.can_type()
                && self.scroll_area(&c, &keys[0])? =>
            {
                return Ok(());
            }
            _ => {
                // a page or a window that draws its own fields: the field must have the focus inside it
                self.focus(&c)?;
                window_for_keys(&c)
            }
        };
        self.send_keys(&c, window, &keys)?;
        self.run.say(&format!("pressed {} in {}", keys.join(" "), c.quoted()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::chooses_rows;

    #[test]
    fn a_key_for_more_rows_gets_the_way_there() {
        for key in ["shift+down", "ctrl+a", "ctrl+space"] {
            assert!(chooses_rows(key).contains("--set ROW on"), "{key}");
        }
        for key in ["ctrl+s", "f13", "alt+f4"] {
            assert_eq!(chooses_rows(key), "", "{key}");
        }
    }
}
