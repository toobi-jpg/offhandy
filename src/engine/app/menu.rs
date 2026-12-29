//! The menus of an app. A classic menu bar is read from its handle and stays closed: the app gets the messages that it gets when a user opens a
//! menu and takes an entry. Any other menu opens by UI Automation, and what a run has opened and left open closes at its end, because it lies
//! over the windows of the user.

use super::desk::{answers, class, exists, is_busy, is_chromium, pid_of, queue_of, title, windows};
use super::input::{invoke, QUIET};
use super::rows::outer;
use super::uia::{all, uia, Control, SILENT};
use super::{fail, App};
use crate::engine::run::Stop;
use crate::engine::text::{cut, norm, printed, quote, unprinted};
use crate::engine::win;
use std::mem;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// An entry of a classic menu bar.
struct Entry {
    path: String,
    name: String,
    keys: String,
    on: bool,
    enabled: bool,
    /// What the window gets when a user takes it.
    message: (u32, usize, isize),
    /// What is in the menu that it opens.
    inner: Option<Vec<Entry>>,
}

/// An entry of a classic menu as its handle tells it.
pub struct Item {
    pub at: i32,
    pub name: String,
    pub keys: String,
    pub on: bool,
    pub enabled: bool,
    id: u16,
    /// The menu that it opens, or 0.
    pub inner: isize,
}

/// A menu that a step has opened.
pub struct Open {
    pub of: Control,
    path: String,
    entries: Vec<Control>,
}

/// What opens a menu. `find` takes the first of these kinds that fits.
const OPENERS: &[&str] = &["MenuItem", "SplitButton", "Button"];

/// Menus in menus are read up to here, so that no menu can hold up the engine.
const DEPTH: usize = 5;

/// A name without the dots of an entry that opens a dialog.
pub fn bare(name: &str) -> String {
    norm(name.trim().trim_end_matches(['.', '…']))
}

/// The names in a path, also when each stands in quotation marks.
fn names(path: &str) -> impl Iterator<Item = &str> {
    path.split('>').map(|name| unprinted(name).trim())
}

pub fn parts(path: &str) -> Vec<String> {
    names(path).map(bare).collect()
}

/// The path of an entry, as the output shows it.
pub fn below(path: &str, name: &str) -> String {
    format!("{path} > {}", cut(name, 300))
}

/// An entry in the output. `notes`: its keys and what is special about it.
pub fn words(name: &str, notes: &[&str], after: &str) -> String {
    let notes: Vec<&str> = notes.iter().copied().filter(|note| !note.is_empty()).collect();
    let notes = if notes.is_empty() { String::new() } else { format!(" ({})", cut(&notes.join(", "), 60)) };
    format!("\"{}\"{notes}{after}", cut(name, 120))
}

/// `deep`: with what is in the menus that these entries open.
fn words_of(entries: &[Entry], deep: bool) -> String {
    let one = |e: &Entry| {
        let notes = [if e.on { "on" } else { "" }, &e.keys, if e.enabled { "" } else { "disabled" }];
        let inner = match &e.inner {
            Some(_) if !deep => " >".into(),
            Some(inner) if e.enabled => format!(" > [{}]", words_of(inner, true)),
            Some(inner) => format!(" > [{}]", inner.iter().map(|e| words(&e.name, &[], "")).collect::<Vec<_>>().join(", ")),
            None => String::new(),
        };
        words(&e.name, &notes, &inner)
    };
    entries.iter().take(40).map(one).collect::<Vec<_>>().join(", ")
}

/// The entries of a classic menu that have a name. A line between them has none, and neither has what the app draws itself.
pub fn items(menu: HMENU) -> Vec<Item> {
    let item = |at| {
        let mut text = [0u16; 300];
        let mut info = MENUITEMINFOW {
            cbSize: mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING,
            dwTypeData: text.as_mut_ptr(),
            cch: text.len() as u32 - 1,
            ..unsafe { mem::zeroed() }
        };
        if unsafe { GetMenuItemInfoW(menu, at as u32, 1, &mut info) } == 0 || info.fType & MFT_SEPARATOR != 0 {
            return None;
        }
        let text = String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default());
        let (name, keys) = text.split_once('\t').unwrap_or((&text, ""));
        let name = cut(&name.replace("&&", "\0").replace('&', "").replace('\0', "&"), 300);
        let (on, enabled) = (info.fState & MFS_CHECKED != 0, info.fState & MFS_DISABLED == 0);
        Some(Item { at, name, keys: keys.trim().into(), on, enabled, id: info.wID as u16, inner: info.hSubMenu as isize })
    };
    (0..unsafe { GetMenuItemCount(menu) }.max(0)).filter_map(item).filter(|item| !item.name.is_empty()).collect()
}

/// The entry of an open menu that is meant. Two with one name are not guessed.
fn the_one(entries: &[Control], menu: &str, meant: impl Fn(&Control) -> bool) -> Result<Option<Control>, Stop> {
    let mut these = outer(entries.iter().filter(|e| meant(e)).cloned().collect())?;
    if these.len() > 1 {
        let (n, name) = (these.len(), these[0].quoted());
        return fail(format!("FAILED: the menu \"{menu}\" has {n} entries {name}, and nothing tells them apart, so none was chosen; that needs the real mouse (offhandy hands)"));
    }
    Ok(these.pop())
}

/// Those of these entries whose path ends with these parts.
fn named<'e>(entries: &'e [Entry], wanted: &[String], out: &mut Vec<&'e Entry>) {
    for e in entries {
        if parts(&e.path).ends_with(wanted) {
            out.push(e);
        }
        named(e.inner.as_deref().unwrap_or_default(), wanted, out);
    }
}

/// Several windows of the program have the entry, and in each it does something else.
fn which_window<T>(name: &str, entries: &[(isize, &str)]) -> Result<T, Stop> {
    let places: Vec<String> =
        entries.iter().map(|(window, path)| format!("{} in {}", quote(path, 90), quote(&title(*window), 90))).collect();
    fail(format!(
        "FAILED: {} menu entries match {}: {}; take the whole title of the right window as WINDOW",
        places.len(),
        quote(name, 90),
        places.join(", ")
    ))
}

/// The windows of the program that this one belongs to. An open menu is one of them, often without an owner.
pub fn program_windows(window: isize) -> Vec<isize> {
    windows_of(pid_of(window))
}

pub fn windows_of(program: u32) -> Vec<isize> {
    windows(&[]).into_iter().filter(|w| pid_of(*w) == program && class(*w) != "SysShadow").collect()
}

impl Control {
    /// It opens a menu, and is no entry that does something itself.
    pub fn opens(&self) -> bool {
        self.expands() && self.open_state() != 3
    }

    fn use_entry(&self) -> windows::core::Result<()> {
        unsafe {
            if self.invokable() {
                invoke(self, &self.pattern(UIA_InvokePatternId)?)
            } else if self.toggles() {
                self.pattern::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?.Toggle()
            } else if self.selectable() {
                self.pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.Select()
            } else {
                self.pattern::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)?.DoDefaultAction()
            }
        }
    }

    /// Whether it opens the menu of the window itself, with "Move" and "Close": the bar around it has the same name.
    fn of_system_menu(&self) -> bool {
        self.around().is_some_and(|bar| bar.kind == "MenuBar" && bar.name == self.name)
    }

    pub fn entry_words(&self) -> String {
        let on = if self.toggles() && self.state() == "On" || self.selected() { "on" } else { "" };
        words(&self.name, &[on, &self.keys(), if self.enabled() { "" } else { "disabled" }], if self.opens() { " >" } else { "" })
    }

    /// The shortcut of an entry. WPF only shows it, as the last text in the entry.
    fn keys(&self) -> String {
        let keys = unsafe { self.e.CurrentAcceleratorKey() }.unwrap_or_default().to_string();
        if !keys.is_empty() || self.framework() != "WPF" {
            return if keys.chars().count() == 1 { String::new() } else { keys };
            // Chromium has the underlined letter there
        }
        let last = || unsafe {
            let uia = uia().ok()?;
            let last = uia.api.RawViewWalker().ok()?.GetLastChildElementBuildCache(&self.e, &uia.names).ok()?;
            Some(Control::new(last, self.window)).filter(|c| c.named && c.kind == "Text" && c.name.replacen('_', "", 1) != self.name)
        };
        last().map(|c| c.name).unwrap_or_default()
    }
}

impl App<'_, '_> {
    /// --click for an entry of a menu, by its name or by its path "File > Save". False when the name means something else: a control of the
    /// window with just this name comes first.
    pub fn menu(&mut self, said: &str) -> Result<bool, Stop> {
        let (kind, name) = printed(said).unwrap_or(("", said));
        let wanted = parts(name);
        if name.trim().starts_with('@')
            || !["", "Menu", "MenuItem"].iter().any(|of_menus| kind.eq_ignore_ascii_case(of_menus))
            || wanted.iter().any(String::is_empty)
            || self.windows()?.first().is_none_or(|w| is_chromium(*w))
        {
            return Ok(false);
        }
        // in a menu that this run has opened
        let mut open = None;
        for menu in self.s.menus.iter().rev() {
            let entry = the_one(&menu.entries, &menu.path, |e| parts(&below(&menu.path, &e.name)).ends_with(&wanted))?;
            if let Some(entry) = entry.and_then(|e| e.fresh().ok()).filter(|e| !e.offscreen()) {
                open = Some((entry, menu.path.clone()));
                break;
            }
        }
        if let Some((entry, path)) = open {
            let path = below(&path, &entry.name);
            return self.use_menu(entry, path, &[]).map(|()| true);
        }
        self.close_menus();
        // An entry of a menu can have the name of a button that is only a moment late, for example in a dialog that opens just now.
        let late = self.s.acted.is_some();
        self.settle()?;
        let (bars, windows) = (self.bars(), self.windows()?);
        let mut hits = Vec::new();
        for (window, entries) in &bars {
            let mut found = Vec::new();
            named(entries, &wanted, &mut found);
            hits.extend(found.into_iter().map(|e| (*window, e)));
        }
        if hits.iter().any(|(_, e)| parts(&e.path) == wanted) {
            hits.retain(|(_, e)| parts(&e.path) == wanted);
        }
        let known: Vec<String> = match &self.run.session.app {
            kept if hits.is_empty() => {
                let told = |window, path: &str| path.rsplit_once(" > ").is_some_and(|(menu, _)| kept.told.contains(&(window, menu.into())));
                let mut paths: Vec<String> = kept
                    .menus
                    .iter()
                    .filter(|(window, path, _)| {
                        windows.contains(window) && parts(path).ends_with(&wanted) && (wanted.len() > 1 || told(*window, path))
                    })
                    .map(|(_, path, _)| path.clone())
                    .collect();
                paths.dedup();
                paths
            }
            _ => Vec::new(),
        };
        if hits.is_empty() && known.is_empty() && wanted.len() == 1 {
            return Ok(false);
        }
        // nobody sees the entry of a closed menu, so a control that is disabled now is meant before it too
        let closed = !known.is_empty() && wanted.len() == 1;
        let has_control = |app: &mut Self| {
            let named = app.called(&[said.trim(), name.trim()], false, true, false)?;
            let meant = |c: &Control| c.can_click() || closed && c.named && bare(&c.name) == wanted[0];
            Ok(named.iter().any(|c| meant(c) && !app.in_classic_bar(c) && (kind.is_empty() || c.kind == "MenuItem")))
        };
        if wanted.len() == 1 && self.until(if late { 1.0 } else { 0.0 }, 0.05, has_control)? {
            return Ok(false);
        }
        // two menus can have the same entry, but in another window it does something else
        let same = |(window, e): &(isize, &Entry)| (*window, e.message) == (hits[0].0, hits[0].1.message);
        let several = if hits.is_empty() { known.len() > 1 } else { !hits.iter().all(same) };
        if several && hits.iter().any(|(window, _)| *window != hits[0].0) {
            return which_window(name, &hits.iter().map(|(window, e)| (*window, e.path.as_str())).collect::<Vec<_>>());
        }
        let paths: Vec<String> = if hits.is_empty() { known } else { hits.iter().map(|(_, e)| e.path.clone()).collect() };
        if several {
            let how = if paths.iter().all(|path| *path == paths[0]) {
                ", and nothing tells them apart, so none was chosen; that needs the real mouse (offhandy hands)".into()
            } else {
                format!("; take the path of the right one as the name: \"{}\"", paths.join("\", \""))
            };
            return fail(format!("FAILED: {} menu entries match \"{name}\"{how}", paths.len()));
        }
        if let Some((window, entry)) = hits.first() {
            return self.use_classic(*window, entry).map(|()| true);
        }
        let path = paths.first().cloned().unwrap_or(name.into());
        let mut names = names(&path);
        let first = names.next().unwrap_or_default();
        let tops = self.top_entries(first)?;
        if tops.iter().any(|c| c.window != tops[0].window) {
            return which_window(name, &tops.iter().map(|c| (c.window, c.name.as_str())).collect::<Vec<_>>());
        }
        let first = match tops.into_iter().next() {
            Some(first) => first,
            None if has_control(self)? => return Ok(false), // a control can have this sign in its name
            None => self.find(first, &|c| c.enabled() && (c.opens() || c.kind == "MenuItem"), OPENERS, 5.0)?,
        };
        let (rest, path) = (names.map(String::from).collect::<Vec<_>>(), cut(&first.name, 300));
        self.use_menu(first, path, &rest).map(|()| true)
    }

    /// The first entry of a menu with just this name in each window. Menus stand at the top of it, so this is much faster than a look at all of
    /// it.
    pub fn top_entries(&mut self, name: &str) -> Result<Vec<Control>, Stop> {
        let uia = uia()?;
        let wanted = unsafe {
            let named = uia.api.CreatePropertyConditionEx(UIA_NamePropertyId, &name.into(), PropertyConditionFlags_IgnoreCase)?;
            uia.api.CreateAndCondition(&uia.is(UIA_ControlTypePropertyId, UIA_MenuItemControlTypeId.0)?, &named)?
        };
        let mut entries = self.each_root(true, |root| Ok(uia.first(root, &wanted)?.into_iter().collect()))?;
        entries.retain(Control::enabled);
        Ok(entries)
    }

    /// The menus whose entries the window tells only while they are open, and which have not been open yet. Not those that only the real mouse
    /// opens.
    pub fn unknown_menus(&mut self) -> Result<Vec<Control>, Stop> {
        if self.windows()?.first().is_none_or(|window| is_chromium(*window)) {
            return Ok(Vec::new());
        }
        let uia = uia()?;
        let openers = unsafe {
            uia.api.CreateAndCondition(
                &uia.is(UIA_ControlTypePropertyId, UIA_MenuItemControlTypeId.0)?,
                &uia.is(UIA_IsExpandCollapsePatternAvailablePropertyId, true)?,
            )?
        };
        let every = self.each_root(true, |root| all(&unsafe { root.FindAllBuildCache(TreeScope_Descendants, &openers, &uia.one)? }))?;
        let (known, windows) = (self.run.session.app.menus.clone(), self.windows()?);
        let unknown =
            |c: &Control| !known.iter().any(|(w, path, _)| windows.contains(w) && path.split(" > ").next() == Some(&cut(&c.name, 300)));
        Ok(every
            .into_iter()
            .filter(|c| c.named && c.enabled() && c.opens() && unknown(c) && !self.in_classic_bar(c) && !c.of_system_menu())
            .filter(|c| self.without_mouse(c).is_ok())
            .take(8)
            .collect())
    }

    /// Opens a menu and closes it again. From then on its entries and their keys are known.
    pub fn look_into(&mut self, c: &Control) -> Result<(), Stop> {
        self.without_mouse(c)?;
        let entries = self.open_menu(c, &cut(&c.name, 300));
        self.close_menus();
        self.s.acted = None; // that is no change of the window
        entries.map(|_| ())
    }

    /// The same menus for the error when no control has a name.
    pub fn closed_menus(&mut self) -> Result<String, Stop> {
        let names: Vec<String> = self.unknown_menus()?.iter().map(|c| format!("\"{}\"", cut(&c.name, 40))).collect();
        Ok(match names.first() {
            Some(first) => format!(
                ". The list does not have the entries of closed menus: --click {first} shows what is in it (menus: {})",
                names.join(", ")
            ),
            None => String::new(),
        })
    }

    // ---------------------------------------------------------------- a classic menu bar

    /// The classic menu bars of the windows. One that a dialog has taken out of use does not count.
    fn bars(&mut self) -> Vec<(isize, Vec<Entry>)> {
        let mut out = Vec::new();
        for window in self.windows().unwrap_or_default() {
            let menu = unsafe { GetMenu(window as HWND) };
            if menu.is_null() || is_chromium(window) || unsafe { IsWindowEnabled(window as HWND) } == 0 || !answers(window) {
                continue;
            }
            // The app brings its menus up to date when it hears that they open. The user can have one open just now.
            let ask = !is_busy(window) && queue_of(window).flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE) == 0;
            if ask {
                _ = self.send(window, WM_INITMENU, menu as usize, 0);
            }
            let mut info = MENUINFO { cbSize: mem::size_of::<MENUINFO>() as u32, fMask: MIM_STYLE, ..unsafe { mem::zeroed() } };
            let by_place = unsafe { GetMenuInfo(menu, &mut info) } != 0 && info.dwStyle & MNS_NOTIFYBYPOS != 0;
            out.push((window, self.entries_of(window, menu, "", true, ask, by_place)));
        }
        out
    }

    fn entries_of(&mut self, window: isize, menu: HMENU, before: &str, usable: bool, ask: bool, by_place: bool) -> Vec<Entry> {
        let mut out = Vec::new();
        for Item { at, name, keys, on, enabled, id, inner } in items(menu) {
            let path = if before.is_empty() { name.clone() } else { below(before, &name) };
            let enabled = usable && enabled;
            let inner = (inner != 0 && path.matches(" > ").count() < DEPTH).then(|| {
                if ask {
                    _ = self.send(window, WM_INITMENUPOPUP, inner as usize, at as isize);
                }
                let sub = unsafe { GetSubMenu(menu, at) }; // the app can have made a new one just now
                let inner = self.entries_of(window, sub, &path, enabled, ask, by_place);
                if ask {
                    _ = self.send(window, WM_UNINITMENUPOPUP, sub as usize, 0);
                }
                inner
            });
            let message = if by_place { (WM_MENUCOMMAND, at as usize, menu as isize) } else { (WM_COMMAND, id as usize, 0) };
            out.push(Entry { path, name, keys, on, enabled, message, inner });
        }
        out
    }

    fn use_classic(&mut self, window: isize, entry: &Entry) -> Result<(), Stop> {
        self.run.uses("MenuItem", &entry.path);
        if let Some(inner) = &entry.inner {
            self.run.say(&format!("the menu \"{}\" has {}", entry.path, words_of(inner, true)));
            self.s.menu_told = true;
            return Ok(());
        }
        if !entry.enabled {
            return fail(format!("FAILED: the menu entry \"{}\" is disabled now", entry.path));
        }
        self.may_take(window, &entry.name, &entry.path)?;
        self.listen(window)?;
        let before = program_windows(window);
        self.mark(QUIET);
        self.free(window)?;
        self.s.sent = true;
        let (message, w, l) = entry.message;
        self.post(window, message, w, l)?;
        // the program gives no answer to it, so all that anybody can know is what its windows show
        let seen = self.until(0.13, 0.004, |app| Ok(app.changed() || program_windows(window) != before))?;
        self.say_clicked(&entry.path, seen);
        Ok(())
    }

    pub fn say_clicked(&mut self, path: &str, seen: bool) {
        let doubt = match () {
            () if seen => "",
            () if self.s.deaf => "; nothing tells whether that has changed something, so check what it did",
            () => "; no window of the program has changed since then, so check what it did",
        };
        self.run.say(&format!("clicked \"{path}\" in the menu{doubt}"));
    }

    /// A line for each classic menu, with all that is in it, and the same line without what is in its submenus.
    pub fn menu_lines(&mut self) -> Vec<(String, String)> {
        let line = |e: &Entry, deep| match &e.inner {
            Some(inner) => format!("Menu \"{}\": {}", cut(&e.name, 60), words_of(inner, deep)),
            None => format!("MenuItem {}", words_of(std::slice::from_ref(e), deep)),
        };
        let both = |e: &Entry| (line(e, true), line(e, false));
        self.bars().iter().flat_map(|(_, entries)| entries.iter().map(both).collect::<Vec<_>>()).collect()
    }

    /// The keys of the menu entries that are known: the path of each, and its keys.
    pub fn keys_of_menus(&mut self) -> Result<Vec<(String, String)>, Stop> {
        fn all_of(entries: &[Entry], out: &mut Vec<(String, String)>) {
            for e in entries {
                out.push((e.path.clone(), e.keys.clone()));
                all_of(e.inner.as_deref().unwrap_or_default(), out);
            }
        }
        let (mut out, windows) = (Vec::new(), self.windows()?);
        self.bars().iter().for_each(|(_, entries)| all_of(entries, &mut out));
        out.extend(
            self.run.session.app.menus.iter().filter(|(w, ..)| windows.contains(w)).map(|(_, path, keys)| (path.clone(), keys.clone())),
        );
        out.retain(|(_, keys)| !keys.is_empty());
        out.dedup();
        Ok(out)
    }

    /// Whether it stands in the classic menu bar of its window, which `menu_lines` shows.
    pub fn in_classic_bar(&self, c: &Control) -> bool {
        matches!(c.kind, "MenuItem" | "MenuBar")
            && !unsafe { GetMenu(c.window as HWND) }.is_null()
            && self.classic(c).is_ok_and(|own| own.is_some_and(|(window, _)| window == c.window))
    }

    // ---------------------------------------------------------------- every other menu

    /// Goes from this control through the menus with these names to the last one, and takes that entry or shows what is in that menu.
    pub fn use_menu(&mut self, mut c: Control, mut path: String, names: &[String]) -> Result<(), Stop> {
        if self.in_classic_bar(&c) {
            let bars = self.bars();
            let whole = if names.is_empty() { path.clone() } else { format!("{path} > {}", names.join(" > ")) };
            let (mut hits, mut menu) = (Vec::new(), Vec::new());
            for (_, entries) in bars.iter().filter(|(window, _)| *window == c.window) {
                named(entries, &parts(&whole), &mut hits);
                named(entries, &parts(&path), &mut menu);
            }
            if let Some(entry) = hits.first() {
                return self.use_classic(c.window, entry);
            }
            if let Some(there) = menu.first().and_then(|e| e.inner.as_ref()) {
                return fail(format!(
                    "FAILED: the menu \"{path}\" has no entry \"{}\". Its entries are {}",
                    names.join(" > "),
                    words_of(there, true)
                ));
            }
        }
        if self.windows()?.contains(&c.window) {
            self.without_mouse(&c)?;
        }
        for name in names {
            let entries = self.open_menu(&c, &path)?;
            let Some(next) = the_one(&entries, &path, |e| bare(&e.name) == bare(name))? else {
                let there: Vec<String> = entries.iter().map(Control::entry_words).collect();
                if let Some(menu) = self.s.menus.first() {
                    self.run.session.app.told.insert((menu.of.window, path.clone()));
                }
                self.close_menus();
                return fail(format!("FAILED: the menu \"{path}\" has no entry \"{name}\". Its entries are {}", there.join(", ")));
            };
            (path, c) = (below(&path, &next.name), next);
        }
        if !c.enabled() {
            self.close_menus();
            return fail(format!("FAILED: the menu entry \"{path}\" is disabled now"));
        }
        self.run.uses(c.kind, &path);
        if c.opens() || !entries_in(&c, &[])?.is_empty() {
            let there: Vec<String> = self.open_menu(&c, &path)?.iter().map(Control::entry_words).collect();
            self.run.say(&format!("the menu \"{path}\" has {}", there.join(", ")));
            if let Some(menu) = self.s.menus.first() {
                self.run.session.app.told.insert((menu.of.window, path));
            }
            self.s.acted = None; // it closes again, and that is no change of the window
            self.s.menu_told = true;
            return Ok(());
        }
        if let Err(refused) = self.may_take(c.window, &c.name, &path) {
            self.close_menus();
            return Err(refused);
        }
        self.choose(&c, &path)?;
        self.run.say(&format!("clicked \"{path}\" in the menu"));
        Ok(())
    }

    /// Opens a menu and returns its entries. It tries a second time only when nothing at all has opened.
    fn open_menu(&mut self, c: &Control, path: &str) -> Result<Vec<Control>, Stop> {
        let before = program_windows(c.window);
        let new = || program_windows(c.window).into_iter().filter(|w| !before.contains(w)).collect::<Vec<_>>();
        let mut entries = entries_in(c, &[])?; // it is open, or its program tells them also while it is closed
        for _ in 0..2 {
            if !entries.is_empty() || !new().is_empty() {
                break;
            }
            self.use_pattern(c, UIA_ExpandCollapsePatternId, false, |p: IUIAutomationExpandCollapsePattern| unsafe { p.Expand() })?;
            self.until(0.7, 0.03, |_| {
                let last = mem::replace(&mut entries, entries_in(c, &new())?).len();
                Ok(last > 0 && entries.len() == last) // it can still grow
            })?;
        }
        self.s.menus.push(Open { of: c.clone(), path: path.into(), entries: entries.clone() });
        if entries.is_empty() {
            self.close_menus();
            return fail(format!("FAILED: the menu \"{path}\" did not open in the background, so nothing was chosen in it; only the real mouse can open it (offhandy hands)"));
        }
        // an open menu can be a window with a title, and then it is the first one of the program
        let (top, known) = (self.s.menus[0].of.window, &mut self.run.session.app.menus);
        known.retain(|(window, known, _)| *window != top || known.rsplit_once(" > ").is_none_or(|(menu, _)| menu != path));
        known.extend(entries.iter().map(|e| (top, below(path, &e.name), e.keys())));
        Ok(entries)
    }

    /// Takes an entry of an open menu. When that opens a dialog, some programs answer only after the dialog has closed.
    pub fn choose(&mut self, c: &Control, path: &str) -> Result<(), Stop> {
        self.free(c.window)?;
        if !exists(c.window) {
            return fail(format!("FAILED: the menu closed before \"{path}\" was clicked, so nothing was clicked"));
        }
        self.mark(QUIET);
        self.s.sent = true;
        let (entry, program, before) = (c.clone(), pid_of(c.window), program_windows(c.window));
        let opened = || windows_of(program).iter().any(|w| !before.contains(w));
        match self.apart(c.window, 2.0, move || entry.use_entry())? {
            Err(e) if e.code() == SILENT && opened() => Ok(()), // it works on for a while, as one that loads a file
            // a menu closes at the click, whatever its program does then
            Err(e) if e.code() == SILENT => {
                fail(format!("FAILED: \"{path}\" was clicked, but the program has not answered for 2 s; look before you repeat"))
            }
            Err(e) if exists(c.window) => {
                fail(format!("FAILED: \"{path}\" was clicked, but the program did not answer ({:#x}); look before you repeat", e.code().0))
            }
            Err(_) => {
                self.run.say("note: the menu closed before the program answered, so check what the click did");
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// Closes the lists that a click of this run has opened over the windows of the user. What opens in the window itself stays.
    pub fn close_lists(&mut self) {
        for (c, before) in mem::take(&mut self.s.lists) {
            let is_open = || if program_windows(c.window).iter().all(|w| before.contains(w)) { Some(false) } else { is_open(&c) };
            if is_open() == Some(true) {
                let now = if shut(&c, is_open) { "closed again; click it and its entry in one call, or use --set" } else { STILL_OPEN };
                self.run.say(&format!("note: the list of {} is {now}", c.quoted()));
            }
        }
    }

    /// Closes the menus that this run has opened, as far as they are still open.
    pub fn close_menus(&mut self) {
        self.close_context();
        for menu in mem::take(&mut self.s.menus) {
            if !shut(&menu.of, || is_open(&menu.of)) {
                self.run.say(&format!("note: the menu {} is {STILL_OPEN}", menu.of.quoted()));
            }
        }
    }
}

const STILL_OPEN: &str = "perhaps still open and can lie over the windows of the user";

/// Whether the list or menu of this control is open. None when the program does not answer in time.
fn is_open(c: &Control) -> Option<bool> {
    if exists(c.window) && !answers(c.window) {
        return None;
    }
    Some(c.fresh().is_ok_and(|c| c.open_state() == 1)) // one that has gone takes its list along
}

/// Closes what this control has opened, as far as it is still open. A busy program can miss the first try. False when it stays open, or
/// nobody knows.
fn shut(c: &Control, is_open: impl Fn() -> Option<bool>) -> bool {
    for _ in 0..3 {
        if is_open() != Some(true) {
            break;
        }
        let of = c.clone();
        win::limited(1, move || unsafe { of.pattern::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)?.Collapse() });
    }
    is_open() == Some(false)
}

/// The entries of the menu that this control has opened: in one of these new windows of its program, or as parts of the control itself.
fn entries_in(c: &Control, new: &[isize]) -> Result<Vec<Control>, Stop> {
    let uia = uia()?;
    let item = uia.is(UIA_ControlTypePropertyId, UIA_MenuItemControlTypeId.0)?;
    let popups = new.iter().filter_map(|w| Some((uia.window(*w).ok()?, *w, TreeScope_Descendants)));
    for (root, window, scope) in popups.chain([(c.e.clone(), c.window, TreeScope_Children)]) {
        // a menu that closes just now is none
        let Ok(found) = unsafe { root.FindAllBuildCache(scope, &item, &uia.one) }.and_then(|found| all(&found)) else { continue };
        let mut entries: Vec<Control> = found.into_iter().map(|e| Control::new(e, window)).filter(|e| !e.name.is_empty()).collect();
        for entry in &mut entries {
            entry.window = new.iter().copied().find(|w| holds(*w, entry)).unwrap_or(window);
        }
        if !entries.is_empty() {
            return Ok(entries);
        }
    }
    Ok(Vec::new())
}

/// The entries that this window shows, when it is an open menu. Some apps put a row of buttons, as Cut and Copy, into an entry without a name.
pub fn entries_of_window(window: isize) -> Result<Vec<Control>, Stop> {
    let uia = uia()?;
    let is = |kind: i32| uia.is(UIA_ControlTypePropertyId, kind);
    let either = unsafe { uia.api.CreateOrCondition(&is(UIA_MenuItemControlTypeId.0)?, &is(UIA_ButtonControlTypeId.0)?)? };
    // a menu that closes just now is none
    let found = uia.window(window).and_then(|root| all(&unsafe { root.FindAllBuildCache(TreeScope_Descendants, &either, &uia.one)? }));
    let mut entries: Vec<Control> = found.unwrap_or_default().into_iter().map(|e| Control::new(e, window)).collect();
    let rows: Vec<_> = entries.iter().filter(|c| c.kind == "MenuItem" && c.name.is_empty()).filter_map(Control::rect).collect();
    let in_row = |c: &Control| c.rect().is_some_and(|b| rows.iter().any(|r| r[0] <= b[0] && r[1] <= b[1] && b[2] <= r[2] && b[3] <= r[3]));
    entries.retain(|c| !c.name.is_empty() && (c.kind == "MenuItem" || in_row(c)));
    Ok(entries)
}

/// Whether the control lies in this window.
fn holds(window: isize, c: &Control) -> bool {
    let w = win::rect(window);
    c.rect().is_some_and(|r| w.left <= r[0] && w.top <= r[1] && w.right >= r[2] && w.bottom >= r[3])
}
