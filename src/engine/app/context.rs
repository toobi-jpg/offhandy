//! --right: the context menu of a control. A right click opens it, as messages to the window. WPF asks Windows for the mouse, so there it is the
//! menu key, and WinUI has a call of UI Automation for it. The menu lies over the windows of the user, so it closes at the end of the run, and
//! the next run opens it again for one of its entries.

use super::desk::{answers, class, exists, is_chrome, is_chromium, title};
use super::files::is_explorer;
use super::input::QUIET;
use super::keys::site_in;
use super::list::{places_of, Place};
use super::menu::{bare, below, entries_of_window, items, parts, program_windows, words, Item};
use super::place::is_wpf;
use super::uia::Control;
use super::{fail, seconds, verbs, worked, App};
use crate::engine::page::Press;
use crate::engine::run::Stop;
use crate::engine::text::{cut, norm, printed, quote, unprinted};
use crate::engine::watch;
use crate::refuse;
use std::mem;
use std::time::Instant;
use windows::core::Interface;
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The seconds in which a menu opens, and those for a program that is busy just then.
const OPENS: [f64; 2] = [1.5, 10.0];

/// The same for a page that has changed: it draws its menu itself, and only Electron opens a window for one.
const IN_PAGE: f64 = 0.6;

/// The seconds in which a menu can still come when the step has given up.
const LATE: f64 = 0.5;

/// The class of the window of a classic menu, and what this window hears of the mouse. Screen readers use the same messages.
const CLASSIC: &str = "#32768";
const MN_GETHMENU: u32 = 0x1E1;
const MN_OPENHIERARCHY: u32 = 0x1E3;
const MN_SELECTITEM: u32 = 0x1E5;
const MN_BUTTONDOWN: u32 = 0x1ED;
const MN_BUTTONUP: u32 = 0x1EF;

/// The menu key.
const APPS: (usize, isize) = (0x5D, 0x15D);

/// What a step for the mouse takes first when several controls have the name. The text beside a field has its name too.
pub const MOUSE_ORDER: &[&str] = &[
    "Button",
    "SplitButton",
    "MenuItem",
    "TabItem",
    "ListItem",
    "TreeItem",
    "DataItem",
    "RadioButton",
    "Hyperlink",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Document",
    "Spinner",
    "Slider",
    "Image",
    "Text",
];

/// The context menu that the run has opened.
pub struct Context {
    pub window: isize,
    /// The windows of the program before that.
    before: Vec<isize>,
    /// The windows of the menu and of the open menus in it, each with its path.
    levels: Vec<(String, isize)>,
}

/// The last context menu, for a step that names one of its entries.
#[derive(Clone)]
pub struct Known {
    /// The NAME of the step.
    said: String,
    /// The control, or none for a place in a picture.
    of: Option<Target>,
    window: isize,
    called: String,
    /// The path of each entry, and whether it opens a menu.
    entries: Vec<(String, bool)>,
}

/// The control that was right-clicked. A program can use it again for another row, so a later run asks where it stands.
#[derive(Clone)]
struct Target {
    c: Control,
    /// Its row, or itself, and the place of that. None when a look at the window did not have it.
    stood: Option<(Control, Place)>,
    /// The rows that its menu was for.
    chosen: usize,
}

/// An entry of an open context menu.
struct Choice {
    name: String,
    words: String,
    enabled: bool,
    opens: bool,
    way: Way,
}

enum Way {
    /// The window of a classic menu, and the place in it.
    Classic(isize, i32),
    Control(Control),
}

fn choices(menu: isize, handle: isize) -> Result<Vec<Choice>, Stop> {
    if class(menu) != CLASSIC {
        let choice = |mut c: Control| {
            c.name = without_keys(&c.name, class(menu).starts_with("Chrome_")).into();
            // "Show more options" of File Explorer, in any language: the older menu opens in place of this one
            let (older, words) = (norm(&c.id()) == "expandtoclassic", c.entry_words());
            let words = if older { words + " >" } else { words };
            Choice { name: cut(&c.name, 300), words, enabled: c.enabled(), opens: older || c.opens(), way: Way::Control(c) }
        };
        return Ok(entries_of_window(menu)?.into_iter().map(choice).collect());
    }
    let choice = |Item { at, name, keys, on, enabled, inner, .. }| Choice {
        words: words(
            &name,
            &[if on { "on" } else { "" }, &keys, if enabled { "" } else { "disabled" }],
            if inner != 0 { " >" } else { "" },
        ),
        name,
        enabled,
        opens: inner != 0,
        way: Way::Classic(menu, at),
    };
    Ok(items(handle as HMENU).into_iter().map(choice).collect())
}

/// The name of an entry without its keys, which Qt and Chromium put behind it: "Reload Ctrl+R".
fn without_keys(name: &str, chromium: bool) -> &str {
    let name = name.split('\t').next().unwrap_or_default();
    let keys =
        |word: &str| word.starts_with(char::is_uppercase) && word.split('+').count() > 1 && word.split('+').all(|key| !key.is_empty());
    let first = name.match_indices(' ').find(|(at, _)| keys(name[at + 1..].split(' ').next().unwrap_or_default()));
    first.filter(|_| chromium).map_or(name, |(at, _)| &name[..at])
}

/// The rows that the menu of this one is for: all chosen ones when it is one of them, else it alone.
fn chosen_with(row: &Control) -> usize {
    let count = || unsafe {
        let list = row.pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.CurrentSelectionContainer()?;
        list.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)?.GetCurrentSelection()?.Length()
    };
    if row.selected() {
        count().map_or(1, |n| n.max(1) as usize)
    } else {
        1
    }
}

fn all_words(choices: &[Choice]) -> String {
    choices.iter().map(|c| c.words.as_str()).collect::<Vec<_>>().join(", ")
}

impl App<'_, '_> {
    pub fn right(&mut self, name: &str) -> Result<(), Stop> {
        if self.windows()?.first().is_some_and(|window| is_chrome(*window)) {
            return fail("FAILED: --right works on websites only in Offhandy's own window (page --open URL); in the user's browser it needs the real mouse (offhandy hands)");
        }
        let place = self.picture_place(name)?;
        let (of, window, called) = match place {
            Some((window, _)) if is_wpf(window) => {
                return fail("FAILED: a place in a WPF app opens its menu only for the real mouse (offhandy hands), so nothing was sent; --right with the name of a control works")
            }
            Some((window, _)) => (None, window, name.trim().to_string()),
            None => {
                let Some(c) = self.find_or_text(name, &|c| c.enabled() && c.rect().is_some(), MOUSE_ORDER)? else { return self.right(name) };
                (Some(c.clone()), c.window, cut(&c.name, 300))
            }
        };
        let is_bar = match (&of, place) {
            (Some(c), _) => refuse::is_address_bar(c),
            (None, Some((_, [x, y]))) if is_explorer(window) => self.controls(true)?.iter().any(|c| {
                let here = c.rect().is_some_and(|[left, top, right, bottom]| (left..right).contains(&x) && (top..bottom).contains(&y));
                here && refuse::is_address_bar(c)
            }),
            _ => false,
        };
        if is_bar {
            return fail("REFUSED: the address bar of File Explorer runs what is pasted there, so its menu was not opened; --set puts the whole path of a folder there");
        }
        let what = of.as_ref().map_or_else(|| self.place_name(name), |c| c.line(120));
        let of = of.map(|c| self.target(c)).transpose()?;
        let choices = self.open_context(name, of.as_ref().map(|of| &of.c), window, &called)?;
        if choices.is_empty() {
            self.run.say(&format!("right-clicked {what}; a menu that opens in the window itself stays open"));
            return Ok(());
        }
        let all = match &of {
            Some(Target { chosen, .. }) if *chosen > 1 => format!(". {chosen} rows are chosen, and the menu is for all of them"),
            _ => String::new(),
        };
        self.run.say(&format!("right-clicked {what}; its menu has {}{all}", all_words(&choices)));
        let entries = choices.into_iter().map(|c| (c.name, c.opens)).collect();
        self.run.session.app.context = Some(Known { said: name.into(), of, window, called, entries });
        self.s.acted = None; // the menu closes again, and that is no change of the window
        self.s.menu_told = true;
        Ok(())
    }

    /// What a later run needs to know this control again.
    fn target(&mut self, c: Control) -> Result<Target, Stop> {
        let row = if is_chromium(c.window) { None } else { c.row() };
        let (id, chosen) = (row.as_ref().unwrap_or(&c).runtime_id(), row.as_ref().map_or(1, chosen_with));
        let every = self.controls(true)?;
        let stood = every.iter().find(|e| e.runtime_id() == id).map(|e| (e.clone(), places_of(std::slice::from_ref(e), &every).remove(0)));
        Ok(Target { c, stood, chosen })
    }

    /// Opens the menu, and returns its entries. None when the window shows something new, but no menu has a window of its own: a page and WinUI
    /// can draw it themselves.
    fn open_context(&mut self, name: &str, of: Option<&Control>, window: isize, called: &str) -> Result<Vec<Choice>, Stop> {
        self.free(window)?;
        verbs::get_ready(window);
        let spot = match of {
            Some(_) if is_chromium(window) => None, // press_on looks for it
            Some(c) => self.ready_for_mouse(c)?,
            None => self.picture_place(name)?.map(|(_, spot)| spot),
        };
        let what = of.map_or_else(|| self.place_name(name), |c| c.line(120));
        self.s.context = Some(Context { window, before: program_windows(window), levels: Vec::new() });
        let framework = of.map(Control::framework).unwrap_or_default();
        self.settle()?; // that the row is chosen now is no sign of a menu
        self.mark(QUIET);
        let mut told = true;
        let _acts = watch::acts(window);
        match (of, spot) {
            (Some(c), _) if framework == "WPF" => {
                if self.focus(c).is_err() {
                    return fail(format!("FAILED: {what} does not take the focus, so only the real mouse opens its menu (offhandy hands)"));
                }
                self.still_free(window)?;
                self.s.sent = true;
                self.send(window, WM_KEYDOWN, APPS.0, APPS.1 << 16 | 1)?;
                self.post(window, WM_KEYUP, APPS.0, APPS.1 << 16 | 0xC0000001)?;
            }
            (Some(c), _) if framework == "XAML" => {
                // Calculator ends when its number gets this call: a text alone is no control that programs expect here
                let row = if c.kind == "Text" { c.row() } else { Some(c.clone()) };
                let Some(c) = row else {
                    return fail(format!("FAILED: {what} is only a text, and only the real mouse opens the menu of one here (offhandy hands), so nothing was sent"));
                };
                self.s.sent = true;
                // an error is no proof that no menu comes
                told = c.e.cast::<IUIAutomationElement3>().and_then(|e| unsafe { e.ShowContextMenu() }).is_ok();
            }
            (Some(c), _) if is_chromium(window) => {
                let pressed = self.press_on(c, Press::Right);
                if pressed.is_err() && !self.s.sent {
                    self.s.context = None; // no menu is open, and closing it could reach one of the user
                }
                pressed?;
            }
            (_, Some(spot)) if is_chromium(window) => self.press_mouse(window, spot, Press::Right)?,
            (Some(c), Some(spot)) if self.in_folder_tree(c)? => {
                self.s.sent = true;
                self.ask_for_menu(window, spot)?; // it asks Windows for the place of a click, and that is the mouse of the user
            }
            (_, Some(spot)) => self.right_click(window, spot, &what, of.is_none())?,
            _ => return fail(format!("FAILED: {what} is not in sight in its window, so it was not right-clicked")),
        }
        let mut found = self.opened(called)?;
        if !exists(window) {
            return fail(format!("FAILED: {what} was right-clicked, and then its window has closed; look before you repeat it"));
        }
        if let (true, Some(spot)) = (found.is_empty() && exists(window) && !is_chromium(window), spot) {
            // a tree of Windows Forms asks Windows for the mouse, but not after the message that comes from this click
            self.free(window)?;
            if self.ask_for_menu(window, spot)? {
                found = self.opened(called)?;
            }
        }
        if found.is_empty() && !((is_chromium(window) || framework == "XAML" && told) && !self.unchanged()) {
            self.close_context();
            return fail(format!(
                "FAILED: {what} was right-clicked, but no menu has opened; look before you repeat it. It has none, or only the real mouse opens it (offhandy hands)"
            ));
        }
        Ok(found)
    }

    /// Waits for the menu that has this path, and returns its entries when no more of them come.
    fn opened(&mut self, path: &str) -> Result<Vec<Choice>, Stop> {
        let Some(Context { window, before, levels }) = &self.s.context else { return Ok(Vec::new()) };
        let (window, before) = (*window, before.iter().copied().chain(levels.iter().map(|(_, menu)| *menu)).collect::<Vec<_>>());
        let (mut found, mut at, start) = (Vec::new(), Vec::new(), Instant::now());
        let mut look = |app: &mut Self| {
            let count = found.len();
            (found, at) = (Vec::new(), Vec::new());
            for menu in program_windows(window).into_iter().filter(|w| !before.contains(w) && is_menu_of(*w, window)) {
                let handle = if class(menu) == CLASSIC { app.send(menu, MN_GETHMENU, 0, 0).unwrap_or(0) } else { 0 };
                let these = choices(menu, handle)?;
                // the menu of File Explorer has two windows: one has all entries, and the other one lacks the row of icons
                if these.len() > found.len() {
                    found = these;
                    at.push(menu);
                } else if !these.is_empty() {
                    at.insert(0, menu);
                }
            }
            let in_page = found.is_empty() && is_chromium(window) && app.changed() && start.elapsed() > seconds(IN_PAGE);
            Ok(in_page || count > 0 && found.len() == count)
        };
        for limit in OPENS {
            if self.until(limit, 0.03, &mut look)? || !exists(window) {
                break;
            }
            let asked = Instant::now();
            if answers(window) {
                if asked.elapsed() > seconds(0.1) {
                    self.until(1.0, 0.03, &mut look)?; // it was busy, and comes to the click only now
                }
                break;
            }
        }
        if let Some(context) = &mut self.s.context {
            context.levels.extend(at.into_iter().map(|menu| (path.into(), menu)));
        }
        Ok(found)
    }

    /// --click for an entry of the last context menu. False when the name means something else.
    pub fn in_context(&mut self, said: &str) -> Result<bool, Stop> {
        let (kind, name) = printed(said).unwrap_or(("", said));
        let wanted = parts(name);
        let known = self.run.session.app.context.clone().filter(|_| kind.is_empty() || kind.eq_ignore_ascii_case("MenuItem"));
        let Some(known) = known else { return Ok(false) };
        // the menu in an entry can be one that has not been open yet
        let fits = |n: usize| {
            let these = known.entries.iter().filter(|(path, opens)| {
                (n == wanted.len() || *opens) && !wanted[..n].is_empty() && parts(&below(&known.called, path)).ends_with(&wanted[..n])
            });
            let rest: String = name.split('>').skip(n).map(|name| format!(" > {}", name.trim())).collect();
            these.map(|(path, _)| format!("{path}{rest}")).collect::<Vec<_>>()
        };
        let open = self.s.context.as_ref().is_some_and(|context| !context.levels.is_empty());
        // in a later run "View > Zoom" can be a path of the menu bar too
        let first = name.split('>').next().map_or("", |first| unprinted(first).trim());
        let in_bar = !open && wanted.len() > 1 && !wanted.starts_with(&parts(&known.called)) && !self.top_entries(first)?.is_empty();
        let least = if in_bar { wanted.len() } else { 1 };
        let mut paths = (least..=wanted.len()).rev().map(fits).find(|paths| !paths.is_empty()).unwrap_or_default();
        if paths.len() > 1 {
            // "Print" and "Print..."
            let last = |path: &str| norm(path.rsplit('>').next().unwrap_or_default());
            let same: Vec<String> = paths.iter().filter(|path| last(path) == last(name)).cloned().collect();
            paths = if same.len() == 1 { same } else { paths };
        }
        let Some(path) = paths.first() else {
            if !open || name.trim().starts_with('@') {
                return Ok(false);
            }
            let there: Vec<String> = known.entries.iter().map(|(path, _)| quote(path, 120)).collect();
            return fail(format!(
                "FAILED: the open menu of {} has no entry \"{name}\", so nothing was clicked. It has {}. A control of the window needs a run of its own",
                quote(&known.called, 90),
                there.join(", ")
            ));
        };
        if in_bar {
            self.run.session.app.context = None; // the same step again means the menu bar
            return fail(format!(
                "FAILED: \"{name}\" is in the menu that was open last, and \"{first}\" is in the menu bar too, so nothing was clicked. For the menu bar: the same step again, for the other one: --right \"{}\" --click \"{path}\" in one run",
                known.said
            ));
        }
        if paths.len() > 1 {
            return fail(format!(
                "FAILED: {} entries of the menu of {} match \"{name}\": \"{}\"; take the path of the right one as the name",
                paths.len(),
                quote(&known.called, 90),
                paths.join("\", \"")
            ));
        }
        if self.s.context.is_none() {
            if !self.windows()?.contains(&known.window) {
                return Ok(false);
            }
            if wanted.len() == 1 && kind.is_empty() {
                let same = self.called(&[name.trim()], false, true, false)?;
                if let Some(c) = same.iter().find(|c| c.named && c.can_click() && !c.of_frame() && !c.is_arrow()) {
                    return fail(format!(
                        "FAILED: {} is in the menu that was open last, and it is a control of the window too, so nothing was clicked. For the menu: --click \"{}\", for the control: --click '{} {}'",
                        quote(name, 90),
                        below(&known.called, path),
                        c.kind,
                        c.quoted()
                    ));
                }
            }
            self.open_again(&known)?;
        }
        self.take(&known, path)?;
        Ok(true)
    }

    /// The menu of a run before this one has closed.
    fn open_again(&mut self, known: &Known) -> Result<(), Stop> {
        let Some(Target { c, stood, chosen }) = &known.of else {
            self.run.session.app.context = None;
            let entry = known.entries.first().map_or("", |(path, _)| path);
            return fail(format!(
                "FAILED: the menu of the place {} has closed, and something else can stand there now, so nothing was clicked. Put both into one run: --right \"{}\" --click \"{entry}\"",
                known.called, known.called
            ));
        };
        // in a list another row can stand at its place now
        let same = |old: &Control, now: &Control| (now.kind, &now.name, &now.cells) == (old.kind, &old.name, &old.cells);
        let there = match stood.as_ref().and_then(|(old, place)| Some((old, place, old.fresh().ok()?))) {
            Some((old, place, now)) => same(old, &now) && place.is_of(&now, &self.controls(true)?) == Some(true),
            None => false,
        };
        let Some(now) = c.fresh().ok().filter(|now| there && same(c, now) && now.rect().is_some()) else {
            self.run.session.app.context = None;
            return fail(format!("FAILED: {} is not there any more, so its menu did not open; --list the window", c.line(120)));
        };
        let row = if is_chromium(c.window) { None } else { now.row() };
        let n = row.as_ref().map_or(1, chosen_with);
        if n != *chosen {
            self.run.session.app.context = None;
            return fail(format!(
                "FAILED: the menu of {} was for {chosen} of the rows, and {n} are chosen now, so it did not open; --right it again",
                c.line(120)
            ));
        }
        self.open_context(&known.said, Some(&now), known.window, &known.called).map(|_| ())
    }

    /// Goes through the open menu to this entry, and takes it or shows the menu that it opens.
    fn take(&mut self, known: &Known, path: &str) -> Result<(), Stop> {
        let (mut at, names) = (known.called.clone(), path.split(" > ").collect::<Vec<_>>());
        // from the last menu of the path that is open: the older menu of File Explorer closes the one before it
        let (mut first, mut inner) = (0, at.clone());
        for (i, name) in names.iter().enumerate().take(names.len() - 1) {
            inner = below(&inner, name);
            if self.s.context.as_ref().is_some_and(|context| context.levels.iter().any(|(of, menu)| *of == inner && exists(*menu))) {
                (first, at) = (i + 1, inner.clone());
            }
        }
        for (i, name) in names.iter().enumerate().skip(first) {
            let level =
                self.s.context.as_ref().and_then(|context| context.levels.iter().rev().find(|(of, _)| *of == at)).map(|(_, menu)| *menu);
            let Some(menu) = level.filter(|menu| exists(*menu)) else {
                return fail(format!("FAILED: the menu of {} has closed, so nothing was chosen in it", quote(&at, 90)));
            };
            let handle = if class(menu) == CLASSIC { self.send(menu, MN_GETHMENU, 0, 0)? } else { 0 };
            let there = choices(menu, handle)?;
            let words = all_words(&there);
            let (same, other): (Vec<_>, Vec<_>) =
                there.into_iter().filter(|c| bare(&c.name) == bare(name)).partition(|c| norm(&c.name) == norm(name));
            let mut these = if same.is_empty() { other } else { same }.into_iter();
            let (choice, more) = (these.next(), these.next().is_some());
            let Some(choice) = choice else {
                return fail(format!("FAILED: the menu of {} has no entry \"{name}\" now. Its entries are {words}", quote(&at, 90)));
            };
            at = below(&at, &choice.name);
            if more {
                return fail(format!("FAILED: the menu has several entries \"{name}\", and nothing tells them apart, so none was chosen; that needs the real mouse (offhandy hands)"));
            }
            if !choice.enabled {
                return fail(format!("FAILED: the menu entry \"{at}\" is disabled now"));
            }
            let of = worked::general(known.of.as_ref().map_or("Place", |of| of.c.kind), &known.called);
            self.run.uses("MenuItem", &format!("{of}{}", &at[known.called.len()..]));
            if !choice.opens && i + 1 < names.len() {
                return fail(format!("FAILED: the menu entry \"{at}\" opens no menu, so nothing was chosen"));
            }
            if !choice.opens {
                self.may_take(known.window, &choice.name, &at)?;
                self.take_choice(&choice, &at)?;
                self.run.session.app.context = None;
                return Ok(());
            }
            let there = self.open_inner(&choice, &at)?;
            if i + 1 == names.len() {
                self.run.say(&format!("the menu \"{at}\" has {}", all_words(&there)));
                let inner = there.iter().map(|c| (below(path, &c.name), c.opens));
                let older = matches!(&choice.way, Way::Control(c) if !c.opens());
                if let Some(known) = &mut self.run.session.app.context {
                    // the menu before it has closed, and the older one has many of its entries too
                    known.entries.retain(|(entry, _)| !older || entry == path);
                    known.entries.extend(inner.filter(|entry| !known.entries.contains(entry)).collect::<Vec<_>>());
                }
                self.s.acted = None;
                self.s.menu_told = true;
            }
        }
        Ok(())
    }

    fn open_inner(&mut self, choice: &Choice, path: &str) -> Result<Vec<Choice>, Stop> {
        let open =
            self.s.context.as_ref().and_then(|context| context.levels.iter().rfind(|(of, menu)| of == path && exists(*menu))).map(|l| l.1);
        if let Some(menu) = open {
            let handle = if class(menu) == CLASSIC { self.send(menu, MN_GETHMENU, 0, 0)? } else { 0 };
            return choices(menu, handle);
        }
        let window = self.s.context.as_ref().map_or(0, |context| context.window);
        self.free(window)?;
        match &choice.way {
            Way::Classic(menu, at) => {
                self.send(*menu, MN_SELECTITEM, *at as usize, 0)?;
                self.post(*menu, MN_OPENHIERARCHY, 0, 0)?;
            }
            Way::Control(c) if !c.opens() => self.choose(c, path)?,
            Way::Control(c) => {
                self.use_pattern(c, UIA_ExpandCollapsePatternId, false, |p: IUIAutomationExpandCollapsePattern| unsafe { p.Expand() })?
            }
        }
        let there = self.opened(path)?;
        if there.is_empty() {
            return fail(format!(
                "FAILED: the menu \"{path}\" did not open, so nothing was chosen in it; only the real mouse can open it (offhandy hands)"
            ));
        }
        Ok(there)
    }

    fn take_choice(&mut self, choice: &Choice, path: &str) -> Result<(), Stop> {
        let Some(Context { window, before, .. }) = &self.s.context else { return Ok(()) };
        let (window, before) = (*window, before.clone());
        match &choice.way {
            Way::Control(c) => self.choose(c, path)?,
            Way::Classic(menu, at) => {
                self.listen(window)?;
                self.mark(QUIET);
                self.free(window)?;
                self.s.sent = true;
                let _acts = watch::acts(window);
                self.post(*menu, MN_BUTTONDOWN, *at as usize, 0)?;
                self.post(*menu, MN_BUTTONUP, *at as usize, 0)?;
                if !self.until(2.0, 0.01, |_| Ok(!exists(*menu)))? {
                    return fail(format!("FAILED: \"{path}\" was clicked, but its menu is still open; look before you repeat"));
                }
            }
        }
        let seen = self.until(0.13, 0.004, |app| Ok(app.changed() || !exists(window) || program_windows(window) != before))?;
        self.say_clicked(path, seen);
        Ok(())
    }

    /// Closes the context menu that this run has opened, also when it came late.
    pub fn close_context(&mut self) {
        let Some(Context { window, before, levels }) = self.s.context.take() else { return };
        let open = || -> Vec<isize> {
            let is_menu = |w: &isize| {
                levels.iter().any(|(_, menu)| menu == w)
                    || is_menu_of(*w, window) && (class(*w) == CLASSIC || levels.is_empty() && choices(*w, 0).is_ok_and(|c| !c.is_empty()))
            };
            program_windows(window).into_iter().filter(|w| !before.contains(w) && is_menu(w)).collect()
        };
        if levels.is_empty() {
            let _ = self.until(LATE, 0.03, |_| Ok(!open().is_empty()));
        }
        for n in 0..4 {
            let Some(menu) = open().first().copied() else { return };
            let owner = thread_state(menu).hwndMenuOwner as isize;
            // each error leaves the menu open, and that is what counts
            let _ = if class(menu) == CLASSIC && owner != 0 {
                self.send(owner, WM_CANCELMODE, 0, 0).map(|_| ())
            } else if n < 3 {
                // A menu of the older XAML has no site of its own: its keys come to the one that has the focus.
                let ear = if n == 0 || site_in(menu) != menu { site_in(menu) } else { thread_state(menu).hwndFocus as isize };
                self.post(ear, WM_KEYDOWN, 27, 0x01 << 16 | 1).and_then(|()| self.post(ear, WM_KEYUP, 27, 0x01 << 16 | 0xC0000001))
            } else {
                self.send(window, WM_ACTIVATE, 0, 0).map(|_| ()) // most menus close when their window is not the active one any more
            };
            let _ = self.until(0.3, 0.01, |_| Ok(open().is_empty()));
        }
        if !open().is_empty() {
            self.run.say(&format!(
                "note: a menu of the window {} is still open and can lie over the windows of the user",
                quote(&title(window), 90)
            ));
        }
    }
}

/// Whether a new window of the program can be a menu of this one: no window with a title, and no menu of another window, as that of the taskbar.
pub fn is_menu_of(menu: isize, window: isize) -> bool {
    unsafe extern "system" fn each(child: HWND, found: LPARAM) -> i32 {
        let (thread, same) = unsafe { &mut *(found as *mut (u32, bool)) };
        *same |= unsafe { GetWindowThreadProcessId(child, std::ptr::null_mut()) } == *thread;
        i32::from(!*same)
    }
    if unsafe { GetWindowLongW(menu as HWND, GWL_STYLE) } as u32 & WS_CAPTION == WS_CAPTION {
        return false;
    }
    let mut found = (unsafe { GetWindowThreadProcessId(menu as HWND, std::ptr::null_mut()) }, false);
    unsafe { each(window as HWND, (&raw mut found) as LPARAM) };
    if !found.1 {
        unsafe { EnumChildWindows(window as HWND, Some(each), (&raw mut found) as LPARAM) };
    }
    found.1
}

/// Which windows of its thread have the focus and the open classic menu. All are 0 when Windows does not tell it.
fn thread_state(window: isize) -> GUITHREADINFO {
    let mut info = GUITHREADINFO { cbSize: mem::size_of::<GUITHREADINFO>() as u32, ..unsafe { mem::zeroed() } };
    let thread = unsafe { GetWindowThreadProcessId(window as HWND, std::ptr::null_mut()) };
    if thread != 0 {
        unsafe { GetGUIThreadInfo(thread, &mut info) }; // thread 0 would be the one of the user
    }
    info
}

#[cfg(test)]
mod tests {
    use super::without_keys;

    #[test]
    fn an_entry_without_its_keys() {
        for (name, plain) in [
            ("Reload Ctrl+R", "Reload"),
            ("Back Alt+Left Arrow", "Back"),
            ("New C++ file", "New C++ file"),
            ("Inspect", "Inspect"),
            ("Undo\tCtrl+Z", "Undo"),
        ] {
            assert_eq!(without_keys(name, true), plain);
        }
        assert_eq!(without_keys("Add A+B", false), "Add A+B");
    }
}
