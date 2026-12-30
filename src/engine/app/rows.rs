//! The rows of lists, tables and trees. Many programs (WPF, WinUI, File Explorer) make a row only when it comes on the screen, so a name that
//! nothing shows is looked for in the whole of each long list, page by page.

use super::desk::{app_pid, is_busy, is_chromium};
use super::input::QUIET;
use super::steps::{Usable, CLICK_ORDER};
use super::uia::{all, found, uia, Control};
use super::{fail, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{cut, norm, quote, unprinted};
use std::collections::{HashMap, HashSet};
use std::mem::replace;
use std::sync::Arc;
use std::time::Instant;
use windows::core::BSTR;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

/// Seconds for a look through the long lists of a window, and for a step, which can only fail without it.
pub const LOOK: f64 = 8.0;
pub const SEARCH: f64 = 20.0;
/// On a busy PC the look of a step goes on up to this, but only when it will be through by then.
const MOST: f64 = 60.0;
/// And for a list to move to its next page.
const MOVES: f64 = 2.5;

/// A row of a long list.
pub struct Far {
    pub row: Control,
    list: Control,
    /// How far down the list shows it, in percent. None when the list itself has handed it out.
    at: Option<f64>,
    id: Arc<str>,
    /// The last page that had it.
    page: usize,
}

impl Far {
    /// Whether this control shows the same.
    pub fn is(&self, c: &Control) -> bool {
        (c.kind, &c.name, &c.cells) == (self.row.kind, &self.row.name, &self.row.cells)
    }

    fn show(&self) -> windows::core::Result<()> {
        self.at.map_or_else(|| bring(&self.row), |at| scroll_to(&self.list.pattern(UIA_ScrollPatternId)?, at))
    }
}

/// Where a list stood before it was moved. It goes back there when this is dropped, so also after an error, a stop or a time limit.
pub struct Stood {
    list: Control,
    /// In percent, across and down. None when it stays where it is now.
    at: Option<[f64; 2]>,
}

impl Stood {
    fn of(list: &Control) -> windows::core::Result<Stood> {
        let p = list.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?;
        let at = unsafe { [p.CurrentHorizontalScrollPercent()?, p.CurrentVerticalScrollPercent()?] };
        Ok(Stood { list: list.clone(), at: Some(at) })
    }

    /// The step has done its work at the new place.
    pub fn stay(&mut self) {
        self.at = None;
    }
}

impl Drop for Stood {
    fn drop(&mut self) {
        let Some([across, down]) = self.at else { return };
        let back = || unsafe { self.list.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?.SetScrollPercent(across, down) };
        // a busy app can miss the first one
        let _ = back().or_else(|_| back());
    }
}

/// What a look through the long lists is for, and how long it may take.
struct Look<'a> {
    text: &'a str,
    usable: Usable<'a>,
    end: Instant,
    most: Instant,
    complete: bool,
}

impl Look<'_> {
    /// `seen`: since when the look goes through this list, and how much of it that was, in percent. None when nobody knows how long the list is.
    fn time_is_up(&mut self, seen: Option<(Instant, f64)>) -> bool {
        let now = Instant::now();
        let ends = seen.filter(|(_, percent)| *percent > 0.1).map(|(began, percent)| began + (now - began).mul_f64(100.0 / percent));
        let up = now > self.end && ends.is_none_or(|ends| ends > self.most);
        self.complete &= !up;
        up
    }
}

/// Asks the list to show this entry.
fn bring(entry: &Control) -> windows::core::Result<()> {
    match entry.pattern::<IUIAutomationVirtualizedItemPattern>(UIA_VirtualizedItemPatternId) {
        Ok(p) => unsafe { p.Realize() },
        Err(_) => entry.pattern::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId).and_then(|p| unsafe { p.ScrollIntoView() }),
    }
}

fn lies_in(row: &Control, list: &Control) -> bool {
    let inside = |r: [i32; 4], l: [i32; 4]| r[0] >= l[0] && r[1] >= l[1] && r[2] <= l[2] && r[1] < l[3];
    row.window == list.window && row.rect().zip(list.rect()).is_some_and(|(r, l)| inside(r, l))
}

pub const LISTS: [&str; 4] = ["List", "DataGrid", "Table", "Tree"];

/// Whether a list that can scroll can lack the rows that are not on the screen.
fn lacks_rows(list: &Control) -> bool {
    !list.offscreen() && !matches!(list.framework().as_str(), "" | "Win32" | "WinForm" | "Qt") && !is_busy(list.window)
}

fn scroll_to(p: &IUIAutomationScrollPattern, percent: f64) -> windows::core::Result<()> {
    unsafe { p.SetScrollPercent(UIA_ScrollPatternNoScroll, percent) }
}

/// Rows that all have one name, as that of a class in the program, get the name of their first cell. And a header loses the name of the
/// corner, which stands over the headers of the rows.
pub fn tell_apart(every: &mut [Control]) {
    for i in 1..every.len() {
        if every[i - 1].kind == "Header" && every[i].drawn_row() && every[i - 1].cells.len() == every[i].cells.len() + 1 {
            every[i - 1].name_by_cell();
        }
    }
    let mut names = HashMap::<String, usize>::new();
    for c in every.iter().filter(|c| c.name_is_apart()) {
        *names.entry(c.name.clone()).or_default() += 1;
    }
    every.iter_mut().filter(|c| c.name_is_apart() && names.get(&c.name).is_some_and(|n| *n > 1)).for_each(Control::name_by_cell);
}

/// Of controls with one name only the outer ones, when one lies in the other, and each only once: an app can have the entries of an open menu
/// at two places of its tree.
pub fn outer(mut some: Vec<Control>) -> Result<Vec<Control>, Stop> {
    let mut places = HashSet::new();
    some.retain(|c| c.rect().is_none_or(|r| places.insert((c.kind, c.name.clone(), r))));
    if some.len() < 2 || some.len() > 10 {
        return Ok(some);
    }
    let (walker, ids) = (unsafe { uia()?.api.ControlViewWalker()? }, some.iter().map(Control::runtime_id).collect::<Vec<_>>());
    some.retain(|c| {
        let mut e = c.e.clone();
        for _ in 0..6 {
            let Ok(up) = (unsafe { walker.GetParentElement(&e) }) else { break };
            if ids.contains(&Control::new(up.clone(), c.window).runtime_id()) {
                return false;
            }
            e = up;
        }
        true
    });
    Ok(some)
}

/// The cells of a row that take a text, each with the names of its column: the app says them, or the cell has the name of its column itself, as
/// in File Explorer.
fn cells_of(row: &Control) -> Result<Vec<(Control, Vec<String>)>, Stop> {
    let uia = uia()?;
    let columns = |c: &Control| {
        let table = c.pattern::<IUIAutomationTableItemPattern>(UIA_TableItemPatternId);
        let headers = table.and_then(|p| all(&unsafe { p.GetCurrentColumnHeaderItems()? })).unwrap_or_default();
        let names = headers.iter().filter_map(|e| Some(unsafe { e.CurrentName() }.ok()?.to_string()));
        names.chain([c.name.clone()]).filter(|name| !name.is_empty()).collect()
    };
    let parts = all(&unsafe { row.e.FindAllBuildCache(TreeScope_Descendants, &uia.api.ControlViewCondition()?, &uia.one)? })?;
    Ok(parts.into_iter().map(|e| Control::new(e, row.window)).filter(Control::takes_value).map(|c| (c.clone(), columns(&c))).collect())
}

/// The cells of a row that can be changed, each with its path for --set, "ROW > COLUMN".
pub fn paths_of(row: &Control) -> Result<Vec<(Control, String)>, Stop> {
    let path = |(c, columns): (Control, Vec<String>)| {
        let path = format!("{} > {}", cut(&row.name, 90), cut(columns.first()?, 60));
        Some((c, format!("\"{path}\"")))
    };
    Ok(cells_of(row)?.into_iter().filter(|(c, _)| c.enabled()).filter_map(path).collect())
}

fn only_a_part(name: &str) -> String {
    format!("only a part of the long lists was looked through for {}", quote(name, 90))
}

/// The error for the one row found by an unfinished look: the rest can have a second one, and then nobody knows which is meant.
pub fn unsure(name: &str, row: &Control) -> String {
    format!(
        "FAILED: {}, so another row can have it too, and the step did nothing. Scroll its list to the right one first (--key LIST pagedown), then use its whole name. Found so far:\n  {}",
        only_a_part(name),
        row.line(120)
    )
}

impl App<'_, '_> {
    /// The lists that can scroll and can lack rows. Classic controls, Windows Forms and Qt name all their rows, and a list in a program where
    /// the user works stays as they see it.
    pub fn long_lists(&mut self) -> Result<Vec<Control>, Stop> {
        let uia = uia()?;
        let scrolls = uia.is(UIA_ScrollVerticallyScrollablePropertyId, true)?;
        let mut lists = self.each_root(false, |root| {
            if unsafe { root.CurrentClassName()? } == "Chrome_WidgetWin_1" {
                return Ok(Vec::new()); // a page can be large, and it names its rows
            }
            all(&unsafe { root.FindAllBuildCache(TreeScope_Subtree, &scrolls, &uia.one)? })
        })?;
        lists.retain(|c| LISTS.contains(&c.kind) && lacks_rows(c));
        Ok(lists)
    }

    /// Whether one of these rows is in such a list. This asks only the lists around them, and not the whole window. The window can have replaced
    /// a row since the look: then the next one tells it.
    pub fn in_long_list(&self, rows: &[Control]) -> Result<bool, Stop> {
        let (uia, mut last) = (uia()?, None::<Control>);
        let walker = unsafe { uia.api.ControlViewWalker()? };
        for row in rows.iter().filter(|c| c.is_row() && !c.offscreen() && !is_chromium(c.window)) {
            if last.as_ref().is_some_and(|list| lies_in(row, list)) {
                continue;
            }
            let mut e = row.e.clone();
            for _ in 0..6 {
                let Ok(up) = (unsafe { walker.GetParentElementBuildCache(&e, &uia.one) }) else { break };
                let c = Control::new(up.clone(), row.window);
                if LISTS.contains(&c.kind) {
                    if c.now(UIA_ScrollVerticallyScrollablePropertyId).is_ok_and(|scrolls| scrolls == Some(true)) && lacks_rows(&c) {
                        return Ok(true);
                    }
                    last = Some(c);
                    break;
                }
                e = up;
            }
        }
        Ok(false)
    }

    /// The rows with this text in the long lists, each once, and whether there was time for all of them. The lists stand as before after it.
    /// `near`: the rows with it that are in sight. When there are some, only their lists count.
    pub fn far_rows(&mut self, text: &str, near: &[Control], usable: Usable, limit: f64) -> Result<(Vec<Far>, bool), Stop> {
        let now = Instant::now();
        let mut look = Look { text, usable, end: now + seconds(limit.min(SEARCH)), most: now + seconds(limit), complete: true };
        let mut out = Vec::new();
        let lists = self.long_lists()?;
        look.complete = !self.s.missed; // a window that did not answer can have more of them
        for list in lists {
            if !near.is_empty() && !near.iter().any(|row| lies_in(row, &list)) || !self.takes_rows(&list, usable)? {
                continue;
            }
            match self.handed_out(&list, &mut look)? {
                Some(rows) => out.extend(rows),
                None => out.extend(self.leaf_through(&list, &mut look)?),
            }
        }
        Ok((out, look.complete))
    }

    /// The rows that the list itself hands out one by one, without moving anything. None when it does not do that, or when its rows say only on
    /// the screen what they show.
    fn handed_out(&mut self, list: &Control, look: &mut Look) -> Result<Option<Vec<Far>>, Stop> {
        let (uia, p) = (uia()?, list.pattern::<IUIAutomationItemContainerPattern>(UIA_ItemContainerPatternId));
        let Some(p) = p.ok().filter(|_| list.kind != "Tree") else { return Ok(None) }; // a tree would hand out only its first branches
        let (mut out, mut last, mut names, mut bare) = (Vec::new(), None, HashSet::new(), None);
        loop {
            self.run.alive()?;
            let next = match found(unsafe { p.FindItemByProperty(last.as_ref(), UIA_PROPERTY_ID(0), &VARIANT::default()) }) {
                Ok(Some(next)) => next,
                Ok(None) => return Ok(last.map(|_| out)),
                Err(_) => return Ok(None),
            };
            let Ok(read) = (unsafe { next.BuildUpdatedCache(&uia.cells) }) else { return Ok(None) };
            let row = Control::new(read, list.window);
            // all called like their class, or with cells only where they are on the screen
            if *bare.get_or_insert(row.cells.is_empty()) != row.cells.is_empty() || row.cells.is_empty() && !names.insert(row.name.clone())
            {
                return Ok(None);
            }
            if row.shows(look.text, false) {
                out.push(Far { row, list: list.clone(), at: None, id: "".into(), page: 0 });
            }
            if look.time_is_up(None) {
                return Ok(Some(out));
            }
            last = Some(next);
        }
    }

    /// The rows that the list shows page by page.
    fn leaf_through(&mut self, list: &Control, look: &mut Look) -> Result<Vec<Far>, Stop> {
        let uia = uia()?;
        let how = PropertyConditionFlags(PropertyConditionFlags_IgnoreCase.0 | PropertyConditionFlags_MatchSubstring.0);
        // the name of a cell can be that of its column, and its text only a value, as in File Explorer
        let has = |property| unsafe { uia.api.CreatePropertyConditionEx(property, &look.text.trim().into(), how) };
        let with_text = unsafe { uia.api.CreateOrCondition(&has(UIA_NamePropertyId)?, &has(UIA_ValueValuePropertyId)?)? };
        self.hold(vec![app_pid(list.window)])?;
        let _stood = Stood::of(list)?;
        let p = list.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)?;
        let place = || unsafe { p.CurrentVerticalScrollPercent() };
        if place()? > 0.0 {
            scroll_to(&p, 0.0)?;
            look.complete &= self.until(MOVES, 0.003, |_| Ok(place()? <= 0.0))?;
        }
        self.s.leafed = true;
        let (mut out, mut page, mut again, began) = (Vec::<Far>::new(), 0, false, Instant::now());
        loop {
            self.run.alive()?;
            let at = place()?;
            page += usize::from(!again);
            let mut last = ("", String::new()); // a cell and the text in it are two hits
            for hit in all(&unsafe { list.e.FindAllBuildCache(TreeScope_Descendants, &with_text, &uia.parts)? })? {
                let hit = Control::new(hit, list.window);
                let (before, name) = replace(&mut last, (hit.kind, hit.name.clone()));
                if hit.kind == "Text" && before != "Text" && name == hit.name {
                    continue;
                }
                // a row that goes just now is on another page too
                let Some(row) = hit.row().filter(|row| row.shows(look.text, false) && (look.usable)(row)) else { continue };
                let id = row.runtime_id();
                // two pages can share a row, and two rows can show the same
                if let Some(far) = out.iter_mut().find(|far| far.is(&row) && far.id == id && far.page + 1 >= page) {
                    far.page = page;
                    continue;
                }
                out.push(Far { row, list: list.clone(), at: Some(at), id, page });
            }
            // a busy list can leave out a row for a moment, and on the next page it would count as a second one
            again = !again && out.iter().any(|far| far.page + 1 == page);
            if again {
                continue;
            }
            if at >= 100.0 || look.time_is_up(Some((began, at))) {
                break;
            }
            let next = unsafe { p.Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeIncrement) }.is_ok();
            if !next || !self.until(MOVES, 0.003, |_| Ok(place()? != at))? {
                look.complete &= at > 99.9; // some end a hair before it. One that stands elsewhere has rows that this look does not see.
                break;
            }
        }
        Ok(out)
    }

    /// Whether a step can use the rows of this list. What it can do with one that is there now, it can do with all. Only in a tree some can open
    /// and others have nothing in them, and for a step that opens one these say nothing about the rest.
    fn takes_rows(&self, list: &Control, usable: Usable) -> Result<bool, Stop> {
        let uia = uia()?;
        let (row, enabled) = (uia.is(UIA_IsSelectionItemPatternAvailablePropertyId, true)?, uia.is(UIA_IsEnabledPropertyId, true)?);
        let row = unsafe { uia.api.CreateAndCondition(&row, &enabled)? };
        if list.kind != "Tree" {
            let first = uia.first(&list.e, &row)?;
            return Ok(first.and_then(|e| Control::new(e, list.window).row()).is_some_and(|row| usable(&row)));
        }
        let rows = all(&unsafe { list.e.FindAllBuildCache(TreeScope_Descendants, &row, &uia.one)? })?;
        let rows: Vec<Control> = rows.into_iter().map(|e| Control::new(e, list.window)).collect();
        Ok(rows.iter().any(usable) || self.s.branch && rows.iter().all(|row| row.open_state() == 3))
    }

    /// The row with this name that the long lists themselves know, but only a whole name with the same capitals. It comes on the screen, maybe a
    /// moment later. None when there is more than one, also in two lists. When the step fails after that, the list goes back.
    pub fn known_row(&mut self, name: &str) -> Result<Option<Control>, Stop> {
        let mut rows = Vec::new();
        for list in self.long_lists()? {
            let Ok(p) = list.pattern::<IUIAutomationItemContainerPattern>(UIA_ItemContainerPatternId) else {
                if list.kind == "Tree" {
                    continue; // the others know only their first branches too
                }
                return Ok(None); // it can have the name too, and only a look through it tells
            };
            let next = |after: Option<&IUIAutomationElement>| {
                found(unsafe { p.FindItemByProperty(after, UIA_NamePropertyId, &BSTR::from(name.trim()).into()) }).ok().flatten()
            };
            let Some(first) = next(None) else { continue };
            if next(Some(&first)).is_some() {
                return Ok(None);
            }
            rows.push((list, first));
        }
        let (Some((list, row)), true) = (rows.pop(), rows.is_empty()) else { return Ok(None) };
        self.s.leafed = true;
        self.s.stood.push(Stood::of(&list)?);
        let row = Control::new(row, list.window);
        Ok(bring(&row).is_ok().then_some(row))
    }

    /// Brings the one row with this name on the screen, when a long list has it. None when none does. When the step fails after that, the list
    /// goes back. The second answer: whether the look came to the end of all lists.
    pub fn bring_row(&mut self, name: &str, usable: Usable) -> Result<(Option<Control>, bool), Stop> {
        // all lists: a longer name in sight says nothing about where the right row is
        let (mut rows, complete) = self.far_rows(name, &[], usable, MOST)?;
        // the ones with just this name, then those with it in a cell, then those with a longer name
        for test in [&|far: &Far| norm(&far.row.name) == norm(name), &|far: &Far| far.row.shows(name, true)] as [&dyn Fn(&Far) -> bool; 2] {
            if rows.iter().any(test) {
                rows.retain(test);
            }
        }
        if !complete {
            if let [far] = &rows[..] {
                return fail(unsure(name, &far.row));
            }
            self.run.say(&format!("note: {}", only_a_part(name)));
        }
        match &rows[..] {
            [] => Ok((None, complete)),
            [far] => {
                self.s.leafed = true;
                self.s.stood.push(Stood::of(&far.list)?);
                far.show()?;
                // the list has handed it out with texts that no other look sees
                let seen = far.row.whole().ok().filter(|row| far.at.is_none() && row.shows(name, false));
                Ok((Some(seen.unwrap_or_else(|| far.row.clone())), complete))
            }
            rows => {
                let lines: String = rows.iter().take(10).map(|far| format!("\n  {}", far.row.line(120))).collect();
                let which = "use the whole name of the right one, or --click a row beside it first";
                fail(format!("FAILED: {} rows match {}; {which}:{lines}", rows.len(), quote(name, 90)))
            }
        }
    }

    // ---------------------------------------------------------------- one cell

    /// The cell "ROW > COLUMN" of a table, with which --set changes it. None when the name is no such path.
    pub fn cell(&mut self, name: &str) -> Result<Option<Control>, Stop> {
        let path = unprinted(name).rsplit_once('>').filter(|(row, column)| !row.trim().is_empty() && !column.trim().is_empty());
        let Some((row, column)) = path.map(|(row, column)| (row, unprinted(column))) else { return Ok(None) };
        if self.windows()?.first().is_none_or(|w| is_chromium(*w)) || !self.called(&[name.trim()], false, true, false)?.is_empty() {
            return Ok(None);
        }
        let row = self.find(row.trim(), &Control::is_row, CLICK_ORDER, 5.0)?;
        let cell = cells_of(&row)?.into_iter().find(|(_, columns)| columns.iter().any(|name| norm(name) == norm(column)));
        match cell {
            Some((cell, _)) if cell.enabled() => Ok(Some(cell)),
            _ => fail(format!("FAILED: {} has no cell {} that can be changed", row.line(120), quote(column, 90))),
        }
    }

    /// The cell that --set changes when it names only the row: the one that can be changed, as the name of a file.
    pub fn only_cell(&mut self, row: &Control) -> Result<Control, Stop> {
        let mut cells = paths_of(row)?;
        if cells.len() != 1 {
            let paths: Vec<&str> = cells.iter().map(|(_, path)| path.as_str()).collect();
            let which = if paths.is_empty() { "no cell".into() } else { format!("more than one cell, {},", paths.join(" and ")) };
            return fail(format!("FAILED: {} has {which} that can be changed", row.line(120)));
        }
        let (cell, path) = cells.remove(0);
        self.run.say(&format!("note: {path} is the only cell of this row that can be changed"));
        Ok(cell)
    }

    // ---------------------------------------------------------------- choosing several rows, opening branches

    /// What a value of --set means for a row or a branch: on and off choose it, open and closed show what is in it.
    pub fn row_takes(c: &Control, value: &str) -> bool {
        match norm(value).as_str() {
            "on" | "off" => c.enabled() && c.is_row(),
            "open" | "closed" => c.enabled() && c.expands() && c.open_state() < 3 && c.kind != "ComboBox",
            _ => false,
        }
    }

    pub fn set_row(&mut self, c: &Control, value: &str) -> Result<(), Stop> {
        let (was, wanted) = (c.state(), norm(value));
        let right = |c: &Control| match wanted.as_str() {
            "on" | "off" => c.selected() == (wanted == "on"),
            _ => (c.open_state() == 0) == (wanted == "closed"),
        };
        if !right(c) {
            self.mark(QUIET);
            match wanted.as_str() {
                "on" => self.choose_row(c, true)?,
                "off" => self.choose_row(c, false)?,
                _ => self.open_row(c, wanted == "open")?,
            }
        }
        let (now, done) = match self.read_until(c, 2.0, &right) {
            Ok(answer) => answer,
            Err(_) => return fail(format!("FAILED: {} has gone after the step; --list shows what is there now", c.line(120))),
        };
        if !done {
            return fail(format!("FAILED: {} is not {value} after the step", now.line(120)));
        }
        let was = if was.is_empty() { "not selected" } else { &was };
        self.run.say(&format!("set {}, was {was}", now.line(120)));
        Ok(())
    }

    fn open_row(&mut self, c: &Control, open: bool) -> Result<(), Stop> {
        let Some((tree, _)) = self.classic(c)?.filter(|(_, class)| class.contains("systreeview32")) else { return self.expand(c, open) };
        // the arrow key of a person: the program hears of it each time, and no mouse is needed
        self.free(c.window)?; // before the row is chosen, not between that and the key
        self.select(c)?;
        self.key(tree, if open { "right" } else { "left" })
    }

    /// Adds a row to the chosen ones of its list, or takes it out. The others stay as they are.
    fn choose_row(&mut self, c: &Control, on: bool) -> Result<(), Stop> {
        if c.drawn_row() {
            return self.choose_drawn(c, if on { 8 } else { 16 }); // SELFLAG_ADDSELECTION, SELFLAG_REMOVESELECTION
        }
        if on && !self.takes_several(c) {
            return self.select(c);
        }
        self.use_pattern(c, UIA_SelectionItemPatternId, true, move |p: IUIAutomationSelectionItemPattern| unsafe {
            if on {
                p.AddToSelection()
            } else {
                p.RemoveFromSelection()
            }
        })
    }

    /// Whether the list of this row can have several chosen rows, as far as it says so.
    fn takes_several(&self, c: &Control) -> bool {
        let list = c
            .pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .and_then(|p| unsafe { p.CurrentSelectionContainer() });
        list.and_then(|list| unsafe {
            list.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)?.CurrentCanSelectMultiple()
        })
        .is_ok_and(|several| several.as_bool())
    }

    /// Chooses a row that its program draws itself. Its selection has no other way in, and this one needs no mouse and no focus.
    pub fn choose_drawn(&mut self, c: &Control, how: i32) -> Result<(), Stop> {
        self.without_mouse(c)?;
        self.use_pattern(c, UIA_LegacyIAccessiblePatternId, true, move |p: IUIAutomationLegacyIAccessiblePattern| unsafe { p.Select(how) })
    }
}
