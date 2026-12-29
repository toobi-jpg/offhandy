//! What a window shows, as lines and as text.

use super::desk::{is_chrome, is_chromium, owner, title};
use super::rows::{Far, LISTS, LOOK};
use super::steps::{behind, in_use};
use super::uia::{uia, Control};
use super::{fail, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{cut, excerpt, in_rows, norm, printed, quote, unprinted};
use crate::hands::apps::has_more_rights;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::thread::sleep;
use std::time::Instant;
use windows::Win32::UI::Accessibility::{IUIAutomationTextPattern, UIA_TextPatternId};

const READ_LIMIT: usize = 8000;

/// The lines of the controls that tell something, and how often each comes.
pub fn lines_of(every: &[Control], longest: usize) -> Vec<(String, usize)> {
    let names = |without: &[&str]| every.iter().filter(|c| !without.contains(&c.kind)).map(|c| norm(&c.name)).collect::<HashSet<_>>();
    let (of_others, of_controls) = (names(&["Text"]), names(&["Text", "Group", "Pane"]));
    let told = |c: &Control| {
        let names = match c.kind {
            "Text" => &of_others,
            "Group" | "Pane" => &of_controls,
            _ => return false,
        };
        // "_File" has the key of the menu
        names.contains(&norm(&c.name)) || names.contains(&norm(&c.name.replacen('_', "", 1)))
    };
    let (mut out, mut places) = (Vec::<(String, usize)>::new(), HashMap::new());
    for c in every {
        // not the label of a control that is listed itself, or what lies around it, and no container without a real name
        let number = !c.named && !c.can_use() && c.name.chars().all(|c| c.is_ascii_digit()); // that of the control in its window
        if c.name.is_empty()
            || number
            || c.kind == "MenuBar"
            || told(c)
            || matches!(c.kind, "Custom" | "Group" | "Pane" | "Text") && !c.named
        {
            continue;
        }
        let line = c.line(longest);
        let at = *places.entry(line.clone()).or_insert_with(|| {
            out.push((line, 0));
            out.len() - 1
        });
        out[at].1 += 1;
    }
    out
}

/// Which row, card or part of its window a control belongs to: the last text before it that the window has only once, and how many of its
/// kind and name stand between the two.
#[derive(Clone, Default, PartialEq)]
pub struct Place {
    after: String,
    nth: usize,
    /// The other texts between the two. The window had each more than once.
    between: Vec<String>,
}

impl Place {
    pub fn words(&self) -> String {
        if self.after.is_empty() {
            String::new()
        } else {
            format!(" after {}", quote(&self.after, 60))
        }
    }

    /// Whether the control stands there now. A page can show another row in the same controls: then another text that the window has only once
    /// stands between the two. One that stood there before is no other row: the window can have lost the rows that had it too. None when it is
    /// not one of these.
    pub fn is_of(&self, c: &Control, every: &[Control]) -> Option<bool> {
        let names = names_of(every);
        let (id, mut there, mut nth) = (c.runtime_id(), self.after.is_empty(), 0);
        for e in every.iter().filter(|e| e.window == c.window) {
            if e.kind == c.kind && e.name == c.name {
                if e.runtime_id() == id {
                    return Some(there && nth == self.nth);
                }
                nth += 1;
            }
            let here = !self.after.is_empty() && cut(&e.name, 60) == self.after;
            if tells_place(e) && (here || names[&(e.window, e.name.as_str())] == 1 && !self.between.contains(&e.name)) {
                (there, nth) = (here, 0);
            }
        }
        None
    }
}

fn tells_place(c: &Control) -> bool {
    c.named && c.name.chars().count() > 1 && !matches!(c.kind, "Document" | "Pane")
}

/// How often each window has each name.
fn names_of(every: &[Control]) -> HashMap<(isize, &str), usize> {
    let mut names = HashMap::new();
    for c in every {
        *names.entry((c.window, c.name.as_str())).or_default() += 1;
    }
    names
}

/// The places of these controls, each in its own window: a step can name a dialog alone, or the window that has opened it.
pub fn places_of(some: &[Control], every: &[Control]) -> Vec<Place> {
    let names = names_of(every);
    let ids: Vec<Arc<str>> = some.iter().map(Control::runtime_id).collect();
    let wanted: HashSet<_> = ids.iter().collect();
    let (mut places, mut after, mut before) = (HashMap::new(), String::new(), HashMap::<(&str, &str), usize>::new());
    let (mut between, mut window) = (Vec::new(), 0);
    for c in every {
        if c.window != window {
            window = c.window;
            after.clear();
            before.clear();
            between.clear();
        }
        if places.len() == wanted.len() {
            break;
        }
        let (id, nth) = (c.runtime_id(), before.entry((c.kind, &c.name)).or_default());
        if wanted.contains(&id) {
            places.insert(id, Place { after: after.clone(), nth: *nth, between: between.clone() });
        }
        *nth += 1;
        if !tells_place(c) {
            continue;
        }
        if names[&(c.window, c.name.as_str())] == 1 {
            after = cut(&c.name, 60);
            before.clear();
            between.clear();
        } else if !between.contains(&c.name) {
            between.push(c.name.clone());
        }
    }
    ids.iter().map(|id| places.get(id).cloned().unwrap_or_default()).collect()
}

impl App<'_, '_> {
    /// The lines after a step. None when that has only shown a menu: nothing has changed, and a look at a whole window can take a second.
    pub fn news(&mut self) -> Option<Vec<(String, usize)>> {
        if self.s.menu_told {
            return None;
        }
        // What a dialog has taken out of use is nothing new. Before the first step it counts: when the dialog closes, it is nothing new either.
        self.lines_in(self.s.last_act.is_some()).ok()
    }

    pub fn lines(&mut self) -> Result<Vec<(String, usize)>, Stop> {
        self.lines_in(false)
    }

    /// `front`: of a window behind a dialog only its own line.
    fn lines_in(&mut self, front: bool) -> Result<Vec<(String, usize)>, Stop> {
        self.close_menus(); // the step that opened one has told its entries
        let began = Instant::now();
        let every = self.controls(true)?;
        // the rows that a long list has made while the step went through it are nothing new
        let mut told: Vec<Control> = every.iter().filter(|c| !c.of_frame() && !(self.s.leafed && c.is_row())).cloned().collect();
        if front {
            told = self.without_behind(told);
        }
        self.s.read = Some((began, Instant::now(), every)); // with the buttons of the frame: a place in the window can be after one of them
        Ok(lines_of(&told, 120))
    }

    /// Leaves out what is in the windows that cannot be used while a dialog waits for an answer. Each keeps the line of the window itself.
    fn without_behind(&self, mut every: Vec<Control>) -> Vec<Control> {
        if self.s.seen.iter().any(|window| !behind(*window)) {
            every.retain(|c| !behind(c.window) || c.own_window() == c.window);
        }
        every
    }

    /// The number of a control, for --click @12. It means this one at this place for good: when the control shows another row or has another name,
    /// it gets a new number, so a step that is only repeated never presses something else.
    pub fn number(&mut self, c: &Control, place: Place, every: &[Control]) -> usize {
        let (key, session) = ((c.runtime_id(), c.window as i64), &mut self.run.session);
        if let Some(at) = session.numbers.iter().position(|(known, _)| *known == key) {
            let same = |(old, stood): &(Control, Place)| {
                (old.kind, &old.name) == (c.kind, &c.name) && (*stood == place || stood.is_of(c, every) == Some(true))
            };
            if !session.app.controls.get(&(at + 1)).is_some_and(same) {
                session.numbers[at].0 = Default::default();
            }
        }
        let n = self.run.number_of(key, &c.name);
        self.run.session.app.controls.insert(n, (c.clone(), place));
        n
    }

    /// These controls as lines with their number and their place.
    pub fn with_place(&mut self, some: &[Control], every: &[Control]) -> Vec<String> {
        let line = |(c, place): (&Control, Place)| {
            let words = place.words();
            format!("@{} {}{words}", self.number(c, place, every), c.line(120))
        };
        some.iter().zip(places_of(some, every)).map(line).collect()
    }

    /// The lines for these controls. One that has no name of its own, or shares it, gets a number, and with `all` each one that can be used.
    fn listed(&mut self, some: &[Control], every: &[Control], longest: usize, apart: bool, all: bool) -> Vec<String> {
        let known: HashSet<String> = lines_of(some, longest).into_iter().map(|(line, _)| line).collect();
        let mut same: HashMap<(&str, &str), usize> = HashMap::new();
        let (mut lines, mut order) = (HashMap::<String, Vec<usize>>::new(), Vec::new());
        for (i, c) in some.iter().enumerate() {
            *same.entry((c.kind, &c.name)).or_default() += 1;
            let line = c.line(longest);
            if known.contains(&line) || c.name.is_empty() {
                lines
                    .entry(line.clone())
                    .or_insert_with(|| {
                        order.push(line);
                        Vec::new()
                    })
                    .push(i);
            }
        }
        let (mut out, mut alone) = (Vec::new(), Vec::new()); // (place, line), so that all stand in the order of the window
        for line in order {
            let these = &lines[&line];
            let first = &some[these[0]];
            let usable: Vec<usize> = if all || same[&(first.kind, first.name.as_str())] > 1 || !first.named {
                these.iter().copied().filter(|i| some[*i].can_use()).collect()
            } else {
                Vec::new()
            };
            if !usable.is_empty() && (apart || usable.len() <= 3) && usable.len() <= 30 {
                alone.extend(usable);
            } else if !usable.is_empty() {
                let controls: Vec<Control> = usable.iter().map(|i| some[*i].clone()).collect();
                let numbers: Vec<usize> =
                    controls.iter().zip(places_of(&controls, every)).map(|(c, place)| self.number(c, place, every)).collect();
                out.push((these[0], format!("{line} ({}x: {})", these.len(), in_rows(&numbers))));
            } else {
                out.push((these[0], if these.len() > 1 { format!("{line} ({}x)", these.len()) } else { line }));
            }
        }
        alone.sort();
        let controls: Vec<Control> = alone.iter().map(|i| some[*i].clone()).collect();
        out.extend(alone.into_iter().zip(self.with_place(&controls, every)));
        out.sort();
        out.into_iter().map(|(_, line)| line).collect()
    }

    /// The one list, table, tree or group with this name and what is in it, when nothing else of these has the text. The name alone would tell nothing.
    fn box_of(&self, text: &str, found: &[Control]) -> Result<Option<Vec<Control>>, Stop> {
        let name = norm(unprinted(text));
        let mut others = found.iter().filter(|c| c.kind != "Text" || norm(&c.name) != name); // its label
        let (Some(c), None) = (others.next(), others.next()) else { return Ok(None) };
        if norm(&c.name) != name || !LISTS.contains(&c.kind) && c.kind != "Group" {
            return Ok(None);
        }
        // a list that the app has replaced since the look keeps its line
        let Ok(all) = uia()?.everything(&c.e) else { return Ok(None) };
        let all = all.into_iter().map(|e| Control::new(e, c.window)).collect();
        Ok(Some(Self::told(all, true)))
    }

    /// The controls with each text, all from the same look at the window. A missing text gets the seconds to appear. In Chrome
    /// that is the page; its tabs, buttons and bookmarks come only when a text is nowhere on the page.
    pub fn list(&mut self, texts: &[String], limit: f64) -> Result<(), Stop> {
        self.settle()?;
        let start = Instant::now();
        let menus = self.menu_lines();
        let in_menus = |text: &str| {
            let fits = menus.iter().filter(|(line, _)| norm(line).contains(&norm(text)));
            fits.map(|(line, short)| if norm(text).is_empty() { short } else { line }.clone()).collect::<Vec<_>>()
        };
        // the buttons of the window itself only when they are asked for
        let with = |kind: &str, text: &str, every: &[Control]| {
            let fits = |c: &&Control| c.is_a(kind) && c.words().contains(&norm(text)) && !(text.is_empty() && c.of_frame());
            every.iter().filter(fits).cloned().collect::<Vec<_>>()
        };
        // the name of a kind, also as `Button ""`, stands for all of that kind, but only when no name comes any more
        let holds = |text: &str, every: &[Control], kinds: bool| {
            let found = with("", text, every);
            let found = printed(text).filter(|_| found.is_empty()).map_or(found, |(kind, inner)| with(kind, inner, every));
            if !found.is_empty() || !kinds {
                return found;
            }
            with(text.trim().trim_end_matches("\"\"").trim_end(), "", every)
        };
        let mut far = HashMap::new();
        let every = loop {
            self.run.alive()?;
            let look = Instant::now();
            self.run.began = look;
            let every = self.controls(true)?;
            let limit = if self.s.no_page { limit.max(7.0) } else { limit };
            if far.is_empty() {
                // also the rows that are not on the screen, which their list may not have made yet
                for (i, text) in texts.iter().enumerate().filter(|(_, text)| !norm(text).is_empty()) {
                    let (found, others) = holds(text, &every, false).into_iter().partition::<Vec<_>, _>(Control::is_row);
                    if !found.is_empty() || others.is_empty() && in_menus(text).is_empty() {
                        far.insert(i, self.far_rows(unprinted(text), &found, &|_| true, LOOK)?);
                    }
                }
            }
            let there = |(i, text): (usize, &String)| {
                let elsewhere = !in_menus(text).is_empty() || far.get(&i).is_some_and(|(rows, _)| !rows.is_empty());
                elsewhere || !holds(text, &every, self.run.only_looked).is_empty()
            };
            if start.elapsed() > seconds(limit) || !self.s.no_page && texts.iter().enumerate().all(there) {
                break every;
            }
            sleep(look.elapsed().max(seconds(0.05)));
        };
        if self.s.no_page && every.is_empty() {
            self.run.say("Chrome gives no controls for this page. If it still loads, --wait for a text on it. Else --look makes a picture, and --click \"X,Y\" clicks at a place in it");
            return Ok(());
        }
        let browser = self.s.seen.first().is_some_and(|window| is_chrome(*window));
        let mut around = None;
        for (i, text) in texts.iter().enumerate() {
            let kinds = in_menus(text).is_empty() && far.get(&i).is_none_or(|(rows, _)| rows.is_empty());
            let (mut found, mut place, mut outside) = (holds(text, &every, kinds), &every, false);
            if found.is_empty() && browser {
                if around.is_none() {
                    around = Some(self.controls(false)?);
                }
                place = around.as_ref().unwrap_or(&every);
                found = holds(text, place, kinds);
                found.retain(|c| !c.of_frame());
                outside = !found.is_empty();
            }
            if outside {
                self.run.say(&format!("{} is not on the page. The browser around it has it, for steps by number only:", quote(text, 90)));
            }
            found.retain(|c| !self.in_classic_bar(c)); // `menus` has them with their entries
            let mut named = !norm(text).is_empty();
            let mut left = None; // the window that could still be used, but is not listed
            if !named {
                let (all, windows) = (found.len(), found.iter().map(|c| c.window).collect::<HashSet<_>>());
                found = self.without_behind(found);
                left = windows.into_iter().find(|window| found.len() < all && in_use(*window) && behind(*window));
            }
            let (mut rows, complete) = far.remove(&i).unwrap_or((Vec::new(), true));
            // the rows in sight, which have the numbers, stand where they are in their list
            let in_sight = |far: &Far| found.iter().any(|c| far.is(c));
            let above = rows.iter().position(in_sight).unwrap_or(0);
            rows.retain(|far| !in_sight(far));
            if named && rows.is_empty() && in_menus(text).is_empty() {
                if let Some(inside) = self.box_of(text, &found)? {
                    (found, named) = (inside, false); // as many lines as for a whole window
                }
            }
            let longest = if named && found.len() + rows.len() <= 6 { 6000 } else { 120 };
            let mut out: Vec<String> = rows.iter().map(|far| far.row.line(longest)).collect();
            let below = out.split_off(above);
            out.extend(self.listed(&found, place, longest, named, outside));
            out.extend(below);
            if !complete {
                self.run.say("note: the list is long, and only a part of it was looked through");
            }
            out.splice(0..0, in_menus(text));
            if out.is_empty() {
                self.run.say(&format!(
                    "no matching controls{}",
                    if text.is_empty() { String::new() } else { format!(" for {}", quote(text, 90)) }
                ));
                self.list_drawn(text)?;
                continue;
            }
            self.run.say(&out[..out.len().min(150)].join("\n"));
            if out.len() > 150 {
                self.run.say(&format!("... {} more: use --list TEXT", out.len() - 150));
            }
            if let Some(window) = left {
                let title = quote(&title(window), 90);
                self.run.say(&format!("note: what is in {title} behind the dialog without a title is not listed; --list TEXT finds it"));
            }
            if !named && self.in_long_list(&found)? {
                self.run.say(
                    "note: the rows of a long list that are not on the screen are not here. --list TEXT, --click and --set find them too",
                );
            }
        }
        if self.s.seen.first().is_some_and(|window| has_more_rights(*window)) {
            self.run.say("note: the program of this window has more rights than Offhandy, so Windows hides its controls and lets nothing into it. --look shows the window, and the user can work in it");
        }
        Ok(())
    }

    /// The text of the window in one piece, or from these words on.
    pub fn read(&mut self, start: &str) -> Result<(), Stop> {
        self.settle()?;
        let windows = self.windows()?;
        let Some(window) = windows.first().copied() else { return fail("FAILED: there is no window to read") };
        let page = if is_chrome(window) { self.page_of(window)?.map(|page| page.e) } else { None };
        let root = page.map_or_else(|| uia()?.window(window).map_err(Stop::from), Ok)?;
        let whole =
            unsafe { root.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).and_then(|p| p.DocumentRange()?.GetText(-1)) };
        // the value of a page is its address
        let holds_text = |c: &Control| matches!(c.kind, "Edit" | "ComboBox") || c.kind == "Document" && !is_chromium(c.window);
        let told = |every: Vec<Control>| -> String {
            every
                .into_iter()
                .filter(|c| matches!(c.kind, "Text" | "Hyperlink" | "Header") && c.named || c.is_row() || holds_text(c))
                .map(|c| {
                    let text = if holds_text(&c) { c.text_in() } else { String::new() };
                    let cells = [vec![c.name], c.cells].concat().join(" | ");
                    cells + if text.is_empty() { "" } else { ": " } + &text + "\n"
                })
                .collect()
        };
        let text = match whole {
            // an open dialog is a window of its own, and it comes first: the page waits for its answer. Not another page that the name fits too
            Ok(text) => {
                let (uia, dialog) = (uia()?, |w: isize| w != window && owner(w) == window);
                let dialogs = self.each_root(false, |root| match unsafe { root.CurrentNativeWindowHandle()? }.0 as isize {
                    w if dialog(w) => uia.everything(root),
                    _ => Ok(Vec::new()),
                })?;
                told(dialogs) + &text.to_string()
            }
            Err(_) => told(self.controls(true)?),
        };
        let mut found = excerpt(&text, start, READ_LIMIT);
        if found.as_ref().is_none_or(|(out, _)| out.is_empty()) {
            if let Some(drawn) = excerpt(&self.drawn_text(start)?, start, READ_LIMIT).filter(|(out, _)| !out.is_empty()) {
                self.run.say("note: no control has this text. It was read from the picture, so it can have mistakes:");
                found = Some(drawn);
            }
        }
        let Some((mut out, more)) = found else {
            let name = unprinted(start).trim();
            let mut named = self.called(&[name], false, true, false)?;
            named.retain(|c| c.named && norm(&c.name) == norm(name) && !c.of_frame());
            return fail(match named.first() {
                Some(c) => {
                    let name = c.quoted();
                    format!(
                        "FAILED: no text here has {}, but it is the name of {} {name}: --list {name} shows it",
                        quote(start, 90),
                        c.kind
                    )
                }
                None => format!("FAILED: the page has no text {}", quote(start, 90)),
            });
        };
        if more > 0 {
            out += &format!("\n... {more} more letters: --read \"WORDS\" goes on from there");
        }
        self.run.say(&out);
        Ok(())
    }
}
