//! How a step finds its control by the name.

use crate::engine::app::close::visible;
use crate::engine::app::desk::{is_chrome, is_chromium, is_new, last_change, root, title};
use crate::engine::app::input::REFUSED;
use crate::engine::app::list::places_of;
use crate::engine::app::rows::{outer, unsure, SEARCH};
use crate::engine::app::uia::{all, uia, Control};
use crate::engine::app::{fail, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{cut, digits, has, norm, nth, own_number, perhaps, printed, quote, shown_as_printed, too_few, unprinted};
use crate::engine::wait::ANYTHING;
use crate::hands::apps::has_more_rights;
use std::collections::HashMap;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Instant;
use windows::Win32::UI::Accessibility::*;

/// The seconds without a change after which a program that starts just now, or has just got a text, brings nothing more.
const STARTS: f64 = 2.5;

pub const CLICK_ORDER: &[&str] = &[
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
    "Image",
    "Text",
];
pub(super) const SET_ORDER: &[&str] =
    &["Slider", "CheckBox", "ComboBox", "Edit", "Spinner", "RadioButton", "Document", "TreeItem", "ListItem", "DataItem"];
/// What --key looks for: a text inside an entry has the name of the entry too.
pub(super) const KEY_ORDER: &[&str] = &[
    "Slider",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Spinner",
    "RadioButton",
    "Document",
    "ListItem",
    "TreeItem",
    "DataItem",
    "TabItem",
    "Button",
];
pub(super) const TYPE_ORDER: &[&str] = &["Edit", "ComboBox", "Document", "Spinner"];
/// What --click chooses. Together with checkboxes and values these work also while the user is in the program.
pub(super) const CHOICES: [&str; 5] = ["ListItem", "TreeItem", "DataItem", "TabItem", "RadioButton"];
pub(super) const CLOSED: &str = "FAILED: the window has closed";

pub type Usable<'a> = &'a dyn Fn(&Control) -> bool;

/// The names that a control can have in full when a step says this: also without the number of its place, and without what the output prints
/// around it.
pub(super) fn said(name: &str) -> [&str; 3] {
    let before = nth(name).map_or(name, |(before, _)| before);
    [name, before, unprinted(before)]
}

fn places(controls: &[Control]) -> Vec<(Arc<str>, Option<[i32; 4]>)> {
    controls.iter().map(|c| (c.runtime_id(), c.rect())).collect()
}

impl App<'_, '_> {
    /// The controls with one of these names or ids, or with a name that contains one. The app itself searches, which takes a third of
    /// the time of reading the whole window, but most of it in one with thousands of classic controls. So no step searches twice.
    pub fn called(&mut self, texts: &[&str], part: bool, page: bool, only_names: bool) -> Result<Vec<Control>, Stop> {
        let uia = uia()?;
        let api = &uia.api;
        let equal = |property, text: &str, how| unsafe { api.CreatePropertyConditionEx(property, &text.into(), how) };
        let mut any: Option<IUIAutomationCondition> = None;
        for text in texts {
            let how = if part {
                PropertyConditionFlags(PropertyConditionFlags_IgnoreCase.0 | PropertyConditionFlags_MatchSubstring.0)
            } else {
                PropertyConditionFlags_IgnoreCase
            };
            let mut one = equal(UIA_NamePropertyId, text, how)?;
            if !part || !only_names {
                one = unsafe { api.CreateOrCondition(&one, &equal(UIA_AutomationIdPropertyId, text, PropertyConditionFlags_IgnoreCase)?)? };
            }
            any = Some(match any {
                Some(any) => unsafe { api.CreateOrCondition(&any, &one)? },
                None => one,
            });
        }
        let Some(any) = any else { return Ok(Vec::new()) };
        let wanted = unsafe { api.CreateAndCondition(&api.ControlViewCondition()?, &any)? };
        self.each_root(page, |root| {
            all(&unsafe { root.FindAllBuildCache(TreeScope_Subtree, &wanted, if only_names { &uia.names } else { &uia.one })? })
        })
    }

    fn numbered(&mut self, n: usize, usable: Usable) -> Result<Control, Stop> {
        self.settle()?;
        self.run.looked = Instant::now();
        let known = self.run.session.app.controls.get(&n).cloned();
        let Some((old, place, mut c)) = known.and_then(|(old, place)| old.fresh().ok().map(|c| (old, place, c))) else {
            return fail(format!("FAILED: there is no @{n} (any more): the page has changed{}", self.called_so_now(n, usable)));
        };
        if !self.windows()?.contains(&c.window) {
            return fail(format!(
                "FAILED: @{n} is a control of another window, {}; --list this one for its numbers",
                quote(&title(c.window), 90)
            ));
        }
        let mut every = self.just_read().filter(|(_, same)| *same).map_or_else(|| self.controls(true), |(every, _)| Ok(every))?;
        let mut there = place.is_of(&c, &every);
        if there.is_none() {
            every = self.controls(false)?; // a button of the browser itself
            there = place.is_of(&c, &every);
        }
        // a classic control on a page of the window that is hidden now still tells its old place, and another page can have the same there
        let hidden = |c: &Control| c.own_window() != 0 || !self.classic(c).is_ok_and(|own| own.is_none_or(|(window, _)| visible(window)));
        if there.is_none() && !hidden(&c) {
            // Some programs give a control another id at each look. It still tells where it stands, so what is the same at that place is it.
            let same = |e: &&Control| {
                e.window == c.window && (e.kind, &e.name) == (c.kind, &c.name) && c.rect().is_some_and(|rect| e.rect() == Some(rect))
            };
            if let Some(same) = every.iter().find(same).cloned() {
                there = place.is_of(&same, &every);
                c = same;
            }
        }
        if there != Some(true) || (c.kind, &c.name) != (old.kind, &old.name) {
            let now = places_of(std::slice::from_ref(&c), &every).remove(0);
            return fail(format!(
                "FAILED: there is no @{n} any more: {}{} stands in its place now{}",
                c.line(120),
                now.words(),
                self.called_so_now(n, usable)
            ));
        }
        if usable(&c) {
            Ok(c)
        } else {
            fail(format!("FAILED: @{n} is {}, and this step cannot use it", c.line(120)))
        }
    }

    /// The end of the error about a number that means nothing any more: the controls that have its name now, when they are few. The step takes none
    /// of them, because only the caller knows which one it is.
    fn called_so_now(&mut self, n: usize, usable: Usable) -> String {
        let name = self.run.session.numbers.get(n.wrapping_sub(1)).map(|(_, name)| name.clone());
        let every = self.controls(true).unwrap_or_default();
        let these: Vec<Control> = every.iter().filter(|c| Some(&c.name) == name.as_ref() && usable(c) && !c.of_frame()).cloned().collect();
        if (1..=6).contains(&these.len()) {
            format!(". Now there are: {}", self.with_place(&these, &every).join(", "))
        } else {
            ", so --list it again".into()
        }
    }

    /// What the look before the first step has seen, when it has just ended, and whether the windows have reported no change since it began.
    pub fn just_read(&mut self) -> Option<(Vec<Control>, bool)> {
        let (began, _, every) = self.s.read.take().filter(|(_, ended, _)| ended.elapsed() < seconds(0.5))?;
        Some((every, last_change(&self.s.seen).is_none_or(|t| t < began)))
    }

    /// The usable controls with this name, of the best type only. In a browser only those of its page and of its dialogs: its own buttons have
    /// names such as "Close" and "Back" too. `every`: a look at the whole window, when there is one.
    fn candidates(&mut self, name: &str, usable: Usable, order: &[&str], every: Option<&[Control]>) -> Result<Vec<Control>, Stop> {
        let (t, text) = (norm(name), name.trim());
        let mut hits: Vec<Control>;
        if let Some(every) = every {
            // also names with odd spaces or signs
            let same = |c: &Control| usable(c) && (c.shows(text, true) || norm(&c.id()) == t);
            hits = every.iter().filter(|c| same(c)).cloned().collect();
            if hits.is_empty() {
                hits = every.iter().filter(|c| usable(c) && c.shows(name, false)).cloned().collect();
            }
        } else {
            // the text of a cell means its row, when nothing can be done with the cell itself
            let in_row = |c: Control| {
                let row = if usable(&c) && !c.is_row() || is_chromium(c.window) { None } else { c.row() };
                row.map_or(c, |mut row| {
                    if row.name_is_apart() && norm(&row.cells[0]) == t {
                        row.name_by_cell();
                    }
                    row
                })
            };
            let (whole, part): (Vec<_>, Vec<_>) =
                self.called(&[text], true, true, false)?.into_iter().partition(|c| norm(&c.name) == t || norm(&c.id()) == t);
            hits = whole.into_iter().map(in_row).filter(usable).collect();
            if hits.is_empty() {
                hits = part.into_iter().filter(|c| has(name, &c.name)).map(in_row).filter(usable).collect();
            }
        }
        // a row and its cell can both have led to the row
        let (mut once, mut at) = (Vec::<Control>::new(), HashMap::new());
        for mut c in hits.into_iter().filter(|c| !c.of_frame()) {
            if c.own_window() != 0 {
                c.window = root(c.own_window());
            }
            match at.entry(c.runtime_id()).or_insert(once.len()) {
                i if *i < once.len() => once[*i] = c,
                _ => once.push(c),
            }
        }
        if once.iter().any(|c| norm(&c.name) == t) {
            // the hidden id of another control can be the same, for example "1"
            once.retain(|c| norm(&c.name) == t);
        }
        let rank = |c: &Control| order.iter().position(|kind| *kind == c.kind).unwrap_or(order.len());
        let best = once.iter().map(rank).min();
        once.retain(|c| Some(rank(c)) == best);
        outer(once)
    }

    /// The candidates for a name, and the kind and the name that they have: when nothing is called so, it can be a name as the output prints it,
    /// Button "Save".
    fn meant<'n>(
        &mut self,
        name: &'n str,
        usable: Usable,
        order: &[&str],
        every: Option<&[Control]>,
    ) -> Result<(Vec<Control>, &'n str, &'n str), Stop> {
        let hits = self.candidates(name, usable, order, every)?;
        let Some((kind, inner)) = printed(name).filter(|_| hits.is_empty()) else { return Ok((hits, "", name)) };
        Ok((self.candidates(inner, &|c| c.is_a(kind) && usable(c), order, every)?, kind, inner))
    }

    /// For the error when no control has the name: the usable ones that could be meant, but no password field and no button of the
    /// window itself.
    pub fn nearest(&mut self, name: &str, usable: Usable) -> Result<String, Stop> {
        let every = self.controls(true)?;
        Ok(perhaps(name, every.iter().filter(|c| c.named && usable(c) && !c.of_frame()), |c| (c.kind, &c.name), |c| !c.secret()))
    }

    /// For the same error: the buttons of the browser around its page that have this name. Only their number means them.
    fn around_page(&mut self, name: &str, usable: Usable) -> Result<String, Stop> {
        if !self.windows()?.first().is_some_and(|window| is_chrome(*window)) {
            return Ok(String::new());
        }
        let mut own = self.called(&[name.trim()], false, false, false)?;
        own.retain(|c| usable(c) && !c.of_frame());
        own.truncate(3);
        if own.is_empty() {
            return Ok(String::new());
        }
        let every = self.controls(false)?;
        Ok(format!(". Not on the page, but in the browser around it: {}", self.with_place(&own, &every).join(" or ")))
    }

    /// For the same error: what works in a table that does not tell its cells, as that of a spreadsheet.
    fn mute_table(&mut self) -> Result<String, Stop> {
        let uia = uia()?;
        let every = self.controls(true)?;
        for c in every.iter().filter(|c| matches!(c.kind, "Table" | "DataGrid") && !c.offscreen()) {
            if uia.first(&c.e, &unsafe { uia.api.CreateTrueCondition() }?)?.is_none() {
                return Ok(format!(
                    ". {} does not name its cells: --click \"X,Y\" on one in a --look, then --type page TEXT and --key page tab or enter go on from there",
                    c.quoted()
                ));
            }
        }
        Ok(String::new())
    }

    /// A dialog takes the rest of its page out of use. Says so for a control that is not there.
    fn open_dialog(&mut self) -> Result<String, Stop> {
        let uia = uia()?;
        let dialog = uia.is(UIA_IsDialogPropertyId, true)?;
        let found = self.each_root(true, |root| Ok(uia.first(root, &dialog)?.into_iter().collect()))?;
        let name = found.iter().find(|c| !c.offscreen()).map(|c| cut(&c.name, 60)).filter(|name| !name.is_empty());
        Ok(name.map(|name| format!("the dialog \"{name}\" is open and can hide it; ")).unwrap_or_default())
    }

    pub fn find(&mut self, name: &str, usable: Usable, order: &[&str], limit: f64) -> Result<Control, Stop> {
        if self.windows()?.first().is_some_and(|window| has_more_rights(*window)) {
            return fail(REFUSED); // it does not even name its controls
        }
        let c = self.search(name, usable, order, limit)?;
        self.uses(&c);
        self.remember();
        Ok(c)
    }

    /// Tells the run which control the step uses, but not the name of a digit: that is a part of what someone enters.
    pub fn uses(&mut self, c: &Control) {
        self.run.uses(c.kind, if c.shows_number() { "" } else { &c.name });
    }

    /// The first thing that a step does is after this: what the window shows of the texts that stop the next --wait is old.
    pub fn remember(&mut self) {
        if let Some(texts) = self.run.old.wanted() {
            self.s.with_above = true;
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            let names =
                self.names_with(&texts)
                    .ok()
                    .map(|names| if names.is_empty() { self.drawn_names(&texts).unwrap_or_default() } else { names });
            self.s.with_above = false;
            self.run.old.keep(names);
        }
    }

    /// The names in the windows that contain one of these texts, and the texts that are the name of a control as the output prints it.
    pub(super) fn names_with(&mut self, texts: &[&str]) -> Result<Vec<String>, Stop> {
        let every = self.called(&texts.iter().map(|text| unprinted(text)).collect::<Vec<_>>(), true, true, true)?;
        let printed = shown_as_printed(texts, every.iter().map(|c| (c.kind, c.name.as_str())));
        Ok(every.into_iter().map(|c| c.name).chain(printed).collect())
    }

    fn search(&mut self, name: &str, usable: Usable, order: &[&str], limit: f64) -> Result<Control, Stop> {
        if let Some(n) = name.trim().strip_prefix('@').and_then(digits) {
            return self.numbered(n, usable);
        }
        let start = Instant::now();
        let mut end = start + seconds(limit);
        let mut slow_at = start + seconds(0.4);
        let (mut before, mut calm, mut leafed, mut asked) = (Vec::new(), start, false, false);
        // After a list went to the row: the end of the time for it, and the complete looks since then. On a busy PC a look takes seconds, and
        // it can still show the window as it was before, so two of them count and not only the time.
        let mut went = None::<(Instant, usize)>;
        // the row that it went to
        let mut brought = None::<Control>;
        // in a page the search by name is as fast, and it finds the link in a row and not the row
        let read = self.just_read().filter(|_| !self.s.seen.first().is_some_and(|window| is_chromium(*window)));
        let (mut just, mut older) = match read {
            Some((every, true)) => (Some(every), None),
            older => (None, older.map(|(every, _)| every)),
        };
        let mut whole_look = None; // when the last look at the whole window began
        let mut complete = true; // whether the look through the long lists came to their end
        loop {
            self.run.alive()?;
            self.run.looked = Instant::now();
            let old = just.is_some();
            let every = if old || Instant::now() <= slow_at { just.take() } else { Some(self.controls(true)?) };
            let slow = every.is_some();
            if slow && !old {
                (slow_at, whole_look) = (Instant::now() + seconds(1.0), Some(self.run.looked));
            }
            let (mut hits, mut kind, mut base) = self.meant(name, usable, order, every.as_deref())?;
            if let (Some((_, looks)), true, false) = (&mut went, slow, self.s.missed) {
                *looks += 1;
            }
            let mut count = None;
            if let (true, Some((name, n))) = (hits.is_empty(), nth(name)) {
                let (these, of, first) = self.meant(name, usable, order, every.as_deref())?;
                // with a number of its own "Issue #2" is a name, and not the second "Issue"
                let spaced = first.ends_with(char::is_whitespace);
                if !these.is_empty() && !these.iter().any(|c| own_number(first, &c.name) || spaced && norm(&c.name) != norm(first)) {
                    (hits, kind, base, count) = (these, of, first, Some(n));
                }
            }
            if old && !hits.is_empty() {
                // what the control shows at this moment, and whether it is still there
                let now: Vec<Control> = hits.iter().take(9).filter_map(|c| c.fresh().ok()).collect();
                if now.len() != hits.len()
                    || now.iter().zip(&hits).any(|(now, c)| (now.kind, &now.name) != (c.kind, &c.name) || !usable(now))
                {
                    continue;
                }
                hits = now;
            }
            let changing = || last_change(&self.s.seen).is_some_and(|t| t.elapsed() < seconds(0.4));
            // What a step has done just before can still bring the control. Else one complete look without it is enough for a text in the picture,
            // also one from before a change, when the search by name has found none after it.
            let (late, older) = (self.s.last_act.is_some_and(|at| self.run.looked < at + seconds(ANYTHING)), older.take());
            let look = every.as_deref().or(older.as_deref()).filter(|_| hits.is_empty() && went.is_none());
            if let Some(look) = look.filter(|_| !changing() && !self.s.missed) {
                if self.takes_mute(name, look)? || self.takes_place(name, look)? || !late && self.sees_text(name, Some(look))? {
                    return fail(""); // find_or_text goes on with it
                }
            }
            if self.s.acted.is_some() && !hits.is_empty() {
                self.settle()?; // that can be the old page: look again when it is quiet
                (before, calm) = (places(&hits), Instant::now() + seconds(1.0));
                continue;
            }
            if !before.is_empty() && !hits.is_empty() && Instant::now() < calm && places(&hits) != before {
                before = places(&hits); // the page still scrolls or builds: a click could hit a control that is gone by then
                sleep(seconds(0.05));
                continue;
            }
            let whole = |c: &Control| [norm(&c.name), norm(&c.id())].contains(&norm(base));
            let changing = || last_change(&self.s.seen).is_some_and(|t| t.elapsed() < seconds(0.4));
            if !hits.is_empty() && !hits.iter().any(whole) && start.elapsed() < seconds(limit.min(2.0)) && changing() {
                sleep(seconds(0.03)); // the one with just this name can come a moment later than a longer name with it
                continue;
            }
            // a long list can have the right row where nobody sees it, also when one with a longer name is in sight
            let row_elsewhere = if hits.is_empty() { slow && !old } else { hits.iter().all(|c| c.is_row() && !whole(c)) };
            // the list itself often knows the row, which is faster than a look at the whole window. After another step this one waits for that
            // look: a control with the name can come a moment later, and a list can still be the old one.
            let ask = !asked && hits.is_empty() && !changing() && (self.s.last_act.is_none() || slow);
            let leaf = !leafed && row_elsewhere && (!changing() || start.elapsed() > seconds(2.0));
            if count.is_none() && (ask || leaf) {
                (asked, leafed) = (true, leafed || leaf);
                (brought, complete) = match self.known_row(base)? {
                    Some(row) => {
                        let mut there = None;
                        self.until(0.3, 0.01, |_| {
                            // a row that is not there yet has no place
                            let shown = |c: &Control| c.is_row() && c.rect().is_some() && !c.offscreen();
                            there = row.whole().ok().filter(|c| shown(c) && norm(&c.name) == norm(base) && c.is_a(kind) && usable(c));
                            Ok(there.is_some())
                        })?;
                        if let Some(c) = there {
                            return Ok(c);
                        }
                        (Some(row), true)
                    }
                    None if !leaf => continue,
                    None => self.bring_row(base, &|c| c.is_a(kind) && usable(c))?,
                };
                // look again in any case: meanwhile the control can have come, and a list can show another row in the same control
                let now = Instant::now();
                end = end.max(now + seconds(if brought.is_some() { 2.0 } else { 0.5 }));
                went = brought.is_some().then_some((now + seconds(SEARCH), 0));
                slow_at = now + seconds(0.4); // the app finds a row that is there faster itself
                whole_look = whole_look.filter(|_| complete); // only a new one shows the row that the error names
                continue;
            }
            let mut few = None; // the first control with the name before a number that is too high, and how many there are
            match count {
                Some(n) if n > 0 && hits.len() >= n => return Ok(hits.swap_remove(n - 1)),
                Some(n) => {
                    few = hits.first().filter(|_| n > 0).map(|c| (c.line(90), hits.len()));
                    hits.clear();
                }
                // a list can move late: until its row is there, the ones that stand there with a longer name are not meant
                None if brought.as_ref().is_some_and(|row| hits.iter().all(|c| c.is_row() && !whole(c) && !row.is_still(c, base))) => {
                    hits.clear()
                }
                None => {}
            }
            if hits.len() > 1 {
                // "New Post" and "New post": the one with the same capitals
                let same: Vec<_> = hits.iter().filter(|c| c.name.trim() == base.trim()).cloned().collect();
                hits = if same.len() == 1 { same } else { hits };
                // the button "Open" of a dialog for files, and not the arrows of its lists, which have this name too
                let mut others = hits.iter().filter(|c| !c.is_arrow());
                if let (Some(one), None) = (others.next().cloned(), others.next()) {
                    hits = vec![one];
                }
            }
            match hits.len() {
                0 => {}
                1 if !complete && hits[0].is_row() && !whole(&hits[0]) => return fail(unsure(base, &hits[0])),
                1 => return Ok(hits.remove(0)),
                n => {
                    hits.truncate(30);
                    let every = self.controls(true)?;
                    let lines = self.with_place(&hits, &every);
                    let first = lines[0].split(' ').next().unwrap_or_default().to_string();
                    let lines: String = lines.into_iter().map(|line| format!("\n  {line}")).collect();
                    return fail(format!("FAILED: {n} controls match \"{name}\"; take the number of the right one as the name, for example \"{first}\":{lines}"));
                }
            }
            if few.is_none() && went.is_none() && self.sees_text(name, None)? {
                return fail("");
            }
            let looks_left = went.is_some_and(|(last, looks)| looks < 2 && Instant::now() < last);
            // on a busy PC the first looks can take all the time, and they do not look everywhere
            let everywhere = whole_look.filter(|_| leafed || count.is_some());
            let still = everywhere.is_some_and(|look| self.last_change().is_some_and(|t| t < look));
            let over = Instant::now() > end && (everywhere.is_some() || limit < 5.0)
                || still && self.run.looked - start > seconds(ANYTHING) && self.nothing_comes(few.is_some())?;
            if over && !looks_left && !(self.s.no_page && start.elapsed() < seconds(7.0)) {
                if let Some((first, count)) = few {
                    return fail(too_few(name, &first, count));
                }
                let saw = match went {
                    _ if self.s.missed => "the last look got no answer from the window, so it can be there; ".into(),
                    Some((_, looks)) => format!("its list has it and was moved to it, but {looks} complete looks did not see it there; "),
                    None => String::new(),
                };
                // nobody reads the error of a short look
                let near = if limit < 5.0 {
                    String::new()
                } else {
                    self.nearest(name, usable)? + &self.around_page(name, usable)? + &self.closed_menus()? + &self.mute_table()?
                };
                return fail(format!(
                    "FAILED: no usable control \"{name}\" ({saw}{}see --list; if a page or an app names few controls, use --look){near}",
                    self.open_dialog()?
                ));
            }
            sleep(seconds(0.02));
        }
    }

    /// Whether it is no use to wait longer for a control: the windows stand still, for longer when their program starts just now or the run has
    /// filled something. What else it has done before can still bring the control, and so can the server of a page in a browser. When a `few` of
    /// that name are there and only the number is too high, a filled field does not bring the next one.
    fn nothing_comes(&mut self, few: bool) -> Result<bool, Stop> {
        let long = !few && !self.run.only_looked || self.s.seen.iter().any(|window| is_new(*window));
        let calm = if long { STARTS } else { ANYTHING };
        let still = self.run.only_filled
            && (few || !self.s.seen.iter().any(|window| is_chromium(*window)))
            && !self.s.missed
            && self.last_change().is_some_and(|t| t.elapsed() > seconds(calm));
        Ok(still && !self.loading()?)
    }
}
