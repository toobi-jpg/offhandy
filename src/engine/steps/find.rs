//! How a step finds its control by the name.

use super::list::places;
use super::seconds;
use crate::engine::cdp::Link;
use crate::engine::page::Control;
use crate::engine::run::{fail, Run, Stop, ENTRIES};
use crate::engine::text::{digits, has, norm, nth, own_number, perhaps, printed, quote, shown_as_printed, too_few};
use crate::engine::wait::ANYTHING;
use serde_json::json;
use std::collections::HashSet;
use std::mem::take;
use std::slice;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Which kind a step takes when several controls have the name: the first group. Two of one group do different things, such as a button and a
/// link, so the step takes neither.
pub(super) type Order<'a> = &'a [&'a [&'a str]];
pub(super) const CLICK_ORDER: Order = &[
    &["Button", "MenuItem", "TabItem", "ListItem", "TreeItem", "RadioButton", "Hyperlink", "CheckBox"],
    &["ComboBox"],
    &["Edit"],
    &["Image"],
    &["Text"],
];
pub(super) const SET_ORDER: Order = &[&["Slider", "CheckBox", "ComboBox", "Edit", "Spinner", "RadioButton"]];
pub(super) const TYPE_ORDER: Order = &[&["Edit", "ComboBox", "Spinner"]];
pub(super) const SCROLL_ORDER: Order = &[&["List", "Table", "DataGrid", "Tree", "Menu", "Group", "Window"]];

pub(super) type Usable<'a> = &'a dyn Fn(&Control) -> bool;

/// Whether it can be the entry of a list with exactly this text.
pub(super) fn is_entry(c: &Control, text: &str) -> bool {
    ENTRIES.contains(&c.kind) && c.list.is_none() && c.named && norm(&c.name) == norm(text)
}

/// The place of its kind in an order.
fn rank_of(c: &Control, order: Order) -> usize {
    order.iter().copied().flatten().position(|kind| *kind == c.kind).unwrap_or(usize::MAX)
}

fn open_dialog(every: &[Control]) -> String {
    let dialog = every.iter().find(|c| c.kind == "Window" && c.named);
    dialog.map(|c| format!("the dialog {} is open and can hide it; ", quote(&c.name, 60))).unwrap_or_default()
}

impl Run<'_> {
    fn numbered(&mut self, n: usize, usable: Usable) -> Result<Control, Stop> {
        self.settle()?;
        let key = self.session.numbers.get(n.wrapping_sub(1)).map(|(key, _)| key.clone());
        let every = if key.is_some() { self.tree()? } else { Vec::new() };
        let Some(c) = every.iter().find(|c| Some(c.key()) == key) else {
            return self.no_number(n, "(any more): the page has changed", usable);
        };
        if self.session.places.get(&n).is_some_and(|place| !place.is_of(c, &every)) {
            return self.no_number(n, "any more: the page shows something else at its place now", usable);
        }
        if usable(c) {
            let c = c.clone();
            self.seen = every;
            Ok(c)
        } else {
            let mut c = [c.clone()];
            self.describe(&mut c)?;
            fail(format!("FAILED: @{n} is {}, and this step cannot use it", c[0].line(120)))
        }
    }

    /// The error for a number that is no longer right. It names the controls with its name now, when they are few.
    fn no_number(&mut self, n: usize, why: &str, usable: Usable) -> Result<Control, Stop> {
        let name = self.session.numbers.get(n.wrapping_sub(1)).map(|(_, name)| name.clone());
        let every = if name.is_some() { self.shown().unwrap_or_default() } else { Vec::new() };
        let same: Vec<Control> = every.iter().filter(|c| Some(&c.name) == name.as_ref() && c.can_use() && usable(c)).cloned().collect();
        let now = match same.len() {
            1..=6 => format!(". Now there are:\n  {}", self.with_place(&same, &places(&every), &every).join("\n  ")),
            _ => ", so --list it again".into(),
        };
        fail(format!("FAILED: there is no @{n} {why}{now}"))
    }

    /// The control whose element has this id: notes use it for fields without a name.
    fn by_id(&self, id: &str, every: &[Control]) -> Result<Option<Control>, Stop> {
        let (chrome, code) = (self.chrome()?, format!("offhandy.byId({})", json!(id)));
        let frames: Vec<_> =
            every.iter().filter(|c| c.kind == "Document").map(|c| (c.sid.clone(), c.context)).collect::<HashSet<_>>().into_iter().collect();
        for (sid, context) in frames {
            let found =
                chrome.call(&sid, "Runtime.evaluate", json!({"expression": code, "contextId": context, "objectGroup": "step"}), 3.0);
            let Some(object) = found.ok().and_then(|a| a["result"]["objectId"].as_str().map(str::to_string)) else { continue };
            let node = chrome.call(&sid, "DOM.describeNode", json!({"objectId": object}), 3.0)?["node"]["backendNodeId"].as_i64();
            if let Some(c) = every.iter().find(|c| *c.sid == *sid && Some(c.node) == node) {
                return Ok(Some(c.clone()));
            }
        }
        Ok(None)
    }

    /// The usable controls with this name, of the best group only. `other`: also elements that only react to a click. `waited`: for so
    /// long the step has looked for them already.
    fn candidates(
        &self,
        every: &[Control],
        name: &str,
        usable: Usable,
        order: Order,
        other: bool,
        waited: Duration,
    ) -> Result<Vec<Control>, Stop> {
        let (t, slow) = (norm(name), waited > seconds(0.4));
        if t.is_empty() {
            return Ok(Vec::new()); // else it would be the name of each control without one
        }
        let opened = self.page().and_then(|p| p.opened_list.clone());
        let is_open = |c: &Control| c.list.is_some_and(|list| opened == Some((c.document.clone(), list)));
        let there = |c: &&Control| c.list.is_none() || waited > seconds(ANYTHING) || is_open(c); // the entries of a closed drop-down come last
        let same = |c: &&Control| norm(&c.name) == t;
        let mut hits: Vec<Control> = every.iter().filter(there).filter(|c| usable(c)).filter(same).cloned().collect();
        if hits.iter().any(is_open) {
            hits.retain(is_open);
        }
        if hits.is_empty() && !name.trim().contains(char::is_whitespace) {
            hits.extend(self.by_id(name.trim(), every)?.filter(|c| usable(c)));
        }
        if hits.is_empty() {
            hits = every.iter().filter(there).filter(|c| usable(c) && has(name, &c.name)).cloned().collect();
        }
        if hits.is_empty() && other && slow {
            for exact in [true, false] {
                for c in every
                    .iter()
                    .filter(there)
                    .filter(|c| c.named && !c.disabled && c.kind != "Document" && if exact { same(c) } else { has(name, &c.name) })
                    .take(20)
                {
                    if self.ask(c, "clickable", &[]).is_ok_and(|yes| yes == true) {
                        hits.push(c.clone());
                    }
                }
                if !hits.is_empty() {
                    break;
                }
            }
        }
        if hits.is_empty() && other && waited > seconds(ANYTHING) {
            // with the whole name: a heading can contain the one of a button that still loads
            hits = every.iter().filter(same).filter(|c| c.named && !c.disabled && c.kind != "Document").cloned().collect();
        }
        let rank = |c: &Control| {
            order.iter().position(|group| group.contains(&c.kind)).unwrap_or(order.len())
                + if c.list.is_some() && !is_open(c) { 100 } else { 0 }
        };
        let best = hits.iter().map(rank).min();
        hits.retain(|c| Some(rank(c)) == best);
        Ok(hits)
    }

    /// The candidates for a name, and the name that they have: when nothing is called so, it can be a name as the output prints it, Button "Save".
    fn meant<'n>(
        &self,
        every: &[Control],
        name: &'n str,
        usable: Usable,
        order: Order,
        other: bool,
        waited: Duration,
    ) -> Result<(Vec<Control>, &'n str), Stop> {
        let hits = self.candidates(every, name, usable, order, other, waited)?;
        let Some((kind, inner)) = printed(name).filter(|_| hits.is_empty()) else { return Ok((hits, name)) };
        let of_kind: Vec<Control> = every.iter().filter(|c| kind.is_empty() || c.kind.eq_ignore_ascii_case(kind)).cloned().collect();
        Ok((self.candidates(&of_kind, inner, usable, order, other, waited)?, inner))
    }

    /// Without the controls that lie in or around another one with the same name: a menu item with a link in it is one control. The one whose
    /// kind comes first stays. With another name it is another control, such as the button that closes a tab.
    fn apart(&self, hits: Vec<Control>, order: Order) -> Vec<Control> {
        if hits.len() > 9 || hits.iter().all(|c| c.kind == hits[0].kind) {
            return hits;
        }
        let one = |a: &Control, b: &Control| {
            let b = self.object(b).map(|object| json!({"objectId": object}));
            b.and_then(|b| self.ask(a, "one", &[b])).is_ok_and(|yes| yes == true)
        };
        let same = |a: &Control, b: &Control| a.document == b.document && norm(&a.name) == norm(&b.name);
        let part = |c: &Control| hits.iter().any(|other| rank_of(other, order) < rank_of(c, order) && same(other, c) && one(other, c));
        hits.iter().filter(|c| !part(c)).cloned().collect()
    }

    /// For the error when no control has the name: the usable ones that could be meant, but no password field.
    fn nearest(&self, name: &str, usable: Usable, every: &[Control]) -> String {
        let able = every.iter().filter(|c| c.named && c.list.is_none() && usable(c));
        perhaps(name, able, |c| (c.kind, &c.name), |c| self.ask(c, "facts", &[]).is_ok_and(|facts| facts["secret"] == false))
    }

    /// Whether it is no use to wait longer for a control: the page stands still and loads nothing. What the run has done before can
    /// still bring the control. When a `few` of that name are there and only the number is too high, a click before it can still bring the
    /// next one, but a filled field does not.
    fn nothing_comes(&self, few: bool, every: &[Control]) -> Result<bool, Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let state = chrome.state();
        let loads = |link: &Link| !link.loaded || link.next_page.is_some() || !link.requests.is_empty();
        Ok((few && self.only_filled || self.only_looked)
            && self.since.max(state.last_change(&sid).unwrap_or(self.since)).elapsed() > seconds(ANYTHING)
            && !state.family(&sid).iter().any(|(_, link)| loads(link))
            && !every.iter().any(|c| c.kind == "ProgressBar"))
    }

    /// Like `settle`, for a step that needs the controls then. After a filled field the page is mostly quiet at once, but only a wait can prove
    /// that. This reads the controls during the wait.
    pub fn settle_early(&mut self) -> Result<bool, Stop> {
        if self.acted.is_some() && self.only_filled && !self.opened && !self.unheard {
            let (chrome, sid) = (self.chrome()?, self.sid()?);
            for _ in 0..3 {
                let Some(last) = chrome.state().last_change(&sid) else { break };
                sleep(seconds(0.002).saturating_sub(last.elapsed())); // facts() in page.js has told of all before it
            }
            let _ = self.tree();
        }
        self.settle()
    }

    /// Waits until the page changes after this look at it, or for a moment: some changes come without a sign.
    pub(super) fn pause(&self, look: Instant) -> Result<(), Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        sleep(look.elapsed().clamp(seconds(0.015), seconds(0.25)));
        chrome.until(0.2, |s| s.last_change(&sid).is_none_or(|t| t > look));
        Ok(())
    }

    pub(super) fn find(&mut self, name: &str, usable: Usable, order: Order, other: bool, limit: f64) -> Result<Control, Stop> {
        let mut c = self.search(name, usable, order, other, limit)?;
        if c.shows_text() && !c.value.is_empty() {
            self.describe(slice::from_mut(&mut c))?;
        }
        self.uses(c.kind, &c.name);
        self.remember();
        Ok(c)
    }

    /// The names on the page and the text of its dialog, and those of these texts that are the name of a control as the output prints it.
    pub(super) fn names(&self, every: &[Control], texts: &[&str]) -> Vec<String> {
        let named = every.iter().filter(|c| c.named && c.list.is_none()).map(|c| (c.kind, c.name.as_str()));
        let printed = shown_as_printed(texts, named.clone());
        self.dialog(|_, d| d.text.clone()).into_iter().chain(named.map(|(_, name)| name.into())).chain(printed).collect()
    }

    /// The first thing that a step does is after this: what the page shows of the texts that stop the next --wait is old.
    pub fn remember(&mut self) {
        if let Some(texts) = self.old.wanted() {
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            let names = self.tree().ok().map(|every| self.names(&every, &texts));
            self.old.keep(names);
        }
    }

    fn search(&mut self, name: &str, usable: Usable, order: Order, other: bool, limit: f64) -> Result<Control, Stop> {
        if let Some(n) = name.trim().strip_prefix('@').and_then(digits) {
            return self.numbered(n, if other { &|c| !c.disabled } else { usable });
        }
        if norm(name).is_empty() {
            return fail(format!("FAILED: no usable control {}: a name needs at least one letter, digit or sign", quote(name, 90)));
        }
        let start = Instant::now();
        let end = start + seconds(limit);
        loop {
            self.alive()?;
            self.settle_early()?;
            let look = Instant::now();
            self.looked = look;
            let before = if take(&mut self.unheard) { self.read_before(true) } else { None };
            let old = before.is_some();
            let every = match before.map_or_else(|| self.tree(), Ok) {
                Err(Stop::Lost(_)) if look < end => {
                    self.pause(look)?;
                    continue;
                }
                every => every?,
            };
            let (mut hits, mut words) = self.meant(&every, name, usable, order, other, look - start)?;
            let mut place = None;
            let mut few = None; // the first control with the name before a number that is too high, and how many there are
            if let (true, Some((said, n))) = (hits.is_empty(), nth(name)) {
                let before;
                (hits, before) = self.meant(&every, said, usable, order, other, look - start)?;
                let spaced = before.ends_with(char::is_whitespace); // "Order #1" is more likely a name than the first control with "Order" in it
                if hits.iter().any(|c| own_number(before, &c.name) || spaced && norm(&c.name) != norm(before)) {
                    hits.clear();
                }
                (words, place) = (before, Some(n));
            }
            let part = |c: &Control| norm(&c.name) != norm(words) || c.list.is_some();
            if limit >= 5.0 && look - start < seconds(2.0) && !hits.is_empty() && hits.iter().all(part) && self.loads()? {
                hits.clear(); // what a click has asked the server for can still bring the whole name
            }
            if hits.len() > 1 {
                let same: Vec<_> = hits.iter().filter(|c| c.name.trim() == words.trim()).cloned().collect(); // "New Post" and "New post"
                hits = if same.len() == 1 { same } else { self.apart(hits, order) };
            }
            if let Some(n) = place {
                // it counts the ones that the error for the words alone names
                few = hits.first().filter(|_| n > 0).map(|c| (c.clone(), hits.len()));
                hits = hits.into_iter().skip(n.wrapping_sub(1)).take(1).collect();
            }
            match hits.len() {
                n if old && (n != 1 || hits.iter().all(part)) => continue, // by its style alone a page can show the whole name now
                0 => {}
                1 => {
                    self.seen = every;
                    return Ok(hits.remove(0));
                }
                n => {
                    hits.truncate(30);
                    self.describe(&mut hits)?;
                    let lines = self.with_place(&hits, &places(&every), &every);
                    let first = lines[0].split(' ').next().unwrap_or("");
                    return fail(format!(
                        "FAILED: {n} controls match {}; take the number of the right one as the name, for example \"{first}\":\n  {}",
                        quote(name, 90),
                        lines.join("\n  ")
                    ));
                }
            }
            if Instant::now() > end || look - start > seconds(ANYTHING) && self.nothing_comes(few.is_some(), &every)? {
                if let Some((mut first, count)) = few {
                    self.describe(slice::from_mut(&mut first))?;
                    return fail(too_few(name, &first.line(90), count));
                }
                let file =
                    if self.chooser(|_| ()).is_some() { "the page asks for a file: --set \"File name:\" PATH --click Open; " } else { "" };
                let near = if limit < 5.0 { String::new() } else { self.nearest(name, usable, &every) }; // nobody reads the error of a short look
                return fail(format!(
                    "FAILED: no usable control {} ({file}{}see --list; if a page names few controls, use --look){near}",
                    quote(name, 90),
                    open_dialog(&every)
                ));
            }
            self.pause(look)?;
        }
    }
}
