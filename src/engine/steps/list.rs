//! What a run tells about a page: --list, --read, --look and --save.

use super::seconds;
use crate::engine::cdp::Fault;
use crate::engine::page::Control;
use crate::engine::run::{fail, Run, Stop};
use crate::engine::tabs::Picture;
use crate::engine::text::{excerpt, in_rows, norm, printed, quote, unprinted, value as shown};
use crate::engine::{pictures, win};
use crate::refuse;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const READ_LIMIT: usize = 8000;

/// The lines of the controls that tell something, and how often each comes. A table row is one line with all that is in it.
pub fn lines_of(some: &[Control], every: &[Control], longest: usize) -> Vec<(String, usize)> {
    let named: HashSet<String> = some.iter().filter(|c| c.kind != "Text").map(|c| norm(&c.name)).collect();
    let rows = Rows::of(every);
    let (mut out, mut places) = (Vec::<(String, usize)>::new(), HashMap::new());
    for c in some {
        // not the label of a control that is listed itself, and no container without a real name
        if c.name.is_empty() && !is_row(c)
            || c.row.is_some_and(|(_, cell)| cell > 0)
            || c.told
            || c.kind == "Text" && named.contains(&norm(&c.name))
            || matches!(c.kind, "Group" | "Pane" | "Text") && !c.named
        {
            continue;
        }
        let line = if is_row(c) { rows.line(c, longest, &mut |_| None) } else { c.line(longest) };
        let at = *places.entry(line.clone()).or_insert_with(|| {
            out.push((line, 0));
            out.len() - 1
        });
        out[at].1 += 1;
    }
    out
}

fn is_row(c: &Control) -> bool {
    c.row.is_some_and(|(_, cell)| cell == 0) && c.kind == "DataItem"
}

/// What stands in each table row of a page.
struct Rows<'a>(HashMap<(&'a str, i64), Vec<&'a Control>>);

impl<'a> Rows<'a> {
    pub(super) fn of(every: &'a [Control]) -> Rows<'a> {
        let mut rows: HashMap<_, Vec<_>> = HashMap::new();
        for c in every.iter().filter(|c| !is_row(c)) {
            if let Some((row, _)) = c.row {
                rows.entry((&*c.document, row)).or_default().push(c);
            }
        }
        Rows(rows)
    }

    /// The row as DataItem "A-12" | "Paid" | @7 Button "Edit": its cells in order, each with the controls in it.
    pub(super) fn line(&self, row: &Control, longest: usize, number: &mut dyn FnMut(&Control) -> Option<usize>) -> String {
        let parts = self.0.get(&(&*row.document, row.node)).map(Vec::as_slice).unwrap_or_default();
        let short = if longest <= 120 { 60 } else { longest };
        let mut cells = Vec::new();
        for cell in parts.chunk_by(|a, b| a.row == b.row && a.row.is_some_and(|(_, cell)| cell > 0)) {
            let mut text = cell.iter().find(|c| c.kind == "DataItem").or(cell.first()).map(|c| c.name.clone()).unwrap_or_default();
            let mut inside = Vec::new();
            for c in cell.iter().filter(|c| c.can_use()) {
                text = text.replacen(c.name.trim(), "", 1).replacen(c.value.trim(), "", 1); // what the control says itself
                let line = if c.kind == "Hyperlink" && longest <= 120 { format!("Hyperlink {}", c.title()) } else { c.line(longest) };
                inside.push(number(c).map(|n| format!("@{n} {line}")).unwrap_or(line));
            }
            if inside.is_empty() || !text.trim().is_empty() {
                inside.insert(0, shown(&text, short));
            }
            cells.push(inside.join(" "));
        }
        if row.selected == Some(true) {
            cells.push("selected".into());
        }
        format!("{} {}", row.kind, if cells.is_empty() { row.title() } else { cells.join(" | ") })
    }
}

/// Which row, card or part of the page a control belongs to: the last text before it that the page has only once, and how many of its kind
/// and name, and of its kind, stand between the two.
#[derive(Clone, Default, PartialEq)]
pub struct Place {
    after: String,
    /// The element that had this text.
    by: Option<(Arc<str>, i64)>,
    nth: [usize; 2],
    /// The texts of `row_after` that the page has only once, with their elements.
    next: Vec<((Arc<str>, i64), String)>,
}

fn kinds(c: &Control) -> [(&str, Option<&str>); 2] {
    [(c.kind, Some(if c.named { &c.name } else { "" })), (c.kind, None)] // the id that a list shows as a name is none
}

/// What stands after the control at this place, up to the next row or the next control of its kind and name: its own row, when that begins
/// with it.
fn row_after(at: usize, every: &[Control]) -> impl Iterator<Item = &Control> {
    let own = kinds(&every[at])[0];
    let after = every[at + 1..].iter().filter(|e| e.list.is_none());
    after.take_while(move |e| !is_row(e) && !matches!(e.kind, "ListItem" | "TreeItem") && kinds(e)[0] != own)
}

pub(super) fn places(every: &[Control]) -> HashMap<(Arc<str>, i64), Place> {
    let mut names: HashMap<&str, usize> = HashMap::new();
    for c in every {
        *names.entry(&c.name).or_default() += 1;
    }
    let single = |c: &Control| names[c.name.as_str()] == 1 && c.named && c.name.chars().count() > 1 && c.kind != "Document";
    let (mut places, mut after, mut by, mut before) = (HashMap::new(), "", None, HashMap::<_, usize>::new());
    for (at, c) in every.iter().enumerate().filter(|(_, c)| c.list.is_none()) {
        let nth = kinds(c).map(|kind| *before.entry(kind).and_modify(|n| *n += 1).or_insert(1) - 1);
        let row = c.can_use().then(|| row_after(at, every)).into_iter().flatten();
        let next = row.filter(|e| single(e)).take(8).map(|e| (e.key(), e.name.clone())).collect();
        places.insert(c.key(), Place { after: after.into(), by: by.clone(), nth, next });
        if single(c) {
            (after, by) = (&c.name, Some(c.key()));
            before.clear();
        }
    }
    places
}

impl Place {
    /// Whether the control stands there now. A page can show another row in the same elements: then the text before the control stands in
    /// another one, or right before the control there is another such text, or none of the texts after it is left. A click can change the
    /// name of a control or put another one beside it, so one of the two counts is enough.
    pub(super) fn is_of(&self, c: &Control, every: &[Control]) -> bool {
        let by = every.iter().find(|e| Some(e.key()) == self.by);
        if self.by.is_some()
            && by.map_or_else(|| places(every).get(&c.key()).is_some_and(|now| now.after != self.after), |by| by.name != self.after)
        {
            return false;
        }
        let gone = |key: &(Arc<str>, i64)| every.iter().all(|e| e.key() != *key);
        let left = |e: &Control| self.next.iter().any(|(key, name)| e.name == *name && (e.key() == *key || gone(key)));
        let at = every.iter().position(|e| e.key() == c.key());
        if !self.next.is_empty() && at.is_some_and(|at| !row_after(at, every).any(left)) {
            return false;
        }
        let (mut there, mut nth) = (self.after.is_empty(), [0; 2]);
        for e in every.iter().filter(|e| e.list.is_none()) {
            if e.node == c.node && e.document == c.document {
                return there && (0..2).any(|i| nth[i] == self.nth[i]);
            }
            let (one, other) = (kinds(e), kinds(c));
            nth = [0, 1].map(|i| nth[i] + (one[i] == other[i]) as usize);
            if e.name == self.after && !self.after.is_empty() {
                (there, nth) = (true, [0; 2]);
            }
        }
        true // an entry of an open drop-down
    }
}

/// A row in the place of what stands in it.
fn whole_rows(found: Vec<Control>, every: &[Control]) -> Vec<Control> {
    let rows: HashMap<_, _> = every.iter().filter(|c| is_row(c)).map(|c| (c.key(), c)).collect();
    let mut seen = HashSet::new();
    let whole = found.into_iter().map(|c| match c.row.and_then(|(row, _)| rows.get(&(c.document.clone(), row))) {
        Some(row) => (*row).clone(),
        None => c,
    });
    whole.filter(|c| seen.insert(c.key())).collect()
}

/// The one list, table, tree or group with this name and what is in it, when nothing else of these has the text. The name alone would tell nothing.
fn box_of(text: &str, found: &[Control], every: &[Control]) -> Option<Vec<Control>> {
    let name = norm(unprinted(text));
    let mut others = found.iter().filter(|c| c.kind != "Text" || norm(&c.name) != name); // its label
    let (Some(c), None) = (others.next(), others.next()) else { return None };
    if norm(&c.name) != name || !matches!(c.kind, "List" | "Table" | "DataGrid" | "Tree" | "Group") {
        return None;
    }
    let at = every.iter().position(|e| e.key() == c.key())?;
    let inside = every[at + 1..].iter().take_while(|e| e.depth > c.depth);
    Some(iter::once(&every[at]).chain(inside).cloned().collect())
}

impl Run<'_> {
    /// The number of a control. It means this one at this place for good. Elsewhere it gets a new one, so a step that is only repeated never
    /// presses what stands there now.
    pub(super) fn number(&mut self, c: &Control, places: &HashMap<(Arc<str>, i64), Place>, every: &[Control]) -> usize {
        let place = places.get(&c.key()).cloned().unwrap_or_default();
        if let Some(at) = self.session.numbers.iter().position(|(known, _)| *known == c.key()) {
            if self.session.places.get(&(at + 1)).is_some_and(|before| *before != place && !before.is_of(c, every)) {
                self.session.numbers[at].0 = Default::default();
            }
        }
        let n = self.number_of(c.key(), &c.name);
        self.session.places.insert(n, place);
        n
    }

    /// These controls as lines with their number and their place.
    pub(super) fn with_place(&mut self, some: &[Control], places: &HashMap<(Arc<str>, i64), Place>, every: &[Control]) -> Vec<String> {
        let after = |c: &Control| match places.get(&c.key()) {
            Some(place) if !place.after.is_empty() => format!(" after {}", quote(&place.after, 60)),
            _ => String::new(),
        };
        some.iter().map(|c| format!("@{} {}{}", self.number(c, places, every), c.line(120), after(c))).collect()
    }

    /// The lines for these controls. One that has no name of its own, or shares it, gets a number: --click @12.
    fn listed(&mut self, some: &[Control], every: &[Control], longest: usize, apart: bool) -> Vec<String> {
        let known: HashSet<String> = lines_of(some, every, longest).into_iter().map(|(line, _)| line).collect();
        let mut same: HashMap<(&str, &str), usize> = HashMap::new();
        for c in every {
            *same.entry((c.kind, &c.name)).or_default() += 1;
        }
        let (mut out, mut alone) = (Vec::new(), Vec::new()); // (place, line), so that all stand in the order of the page
        let (rows, places) = (Rows::of(every), places(every));
        let (mut lines, mut order) = (HashMap::<String, Vec<usize>>::new(), Vec::new());
        for (i, c) in some.iter().enumerate() {
            if is_row(c) {
                let mut number = |c: &Control| (same[&(c.kind, c.name.as_str())] > 1 || !c.named).then(|| self.number(c, &places, every));
                out.push((i, rows.line(c, longest, &mut number)));
            }
            if c.row.is_some() || c.told {
                continue;
            }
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
        for line in order {
            let all = &lines[&line];
            let first = &some[all[0]];
            let usable: Vec<usize> = if same[&(first.kind, first.name.as_str())] > 1 || !first.named {
                all.iter().copied().filter(|i| some[*i].can_use()).collect()
            } else {
                Vec::new()
            };
            if !usable.is_empty() && (apart || usable.len() <= 3) && usable.len() <= 30 {
                alone.extend(usable);
            } else if !usable.is_empty() {
                let numbers: Vec<usize> = usable.iter().map(|i| self.number(&some[*i], &places, every)).collect();
                out.push((all[0], format!("{line} ({}x: {})", all.len(), in_rows(&numbers))));
            } else {
                out.push((all[0], if all.len() > 1 { format!("{line} ({}x)", all.len()) } else { line }));
            }
        }
        alone.sort();
        let controls: Vec<Control> = alone.iter().map(|i| some[*i].clone()).collect();
        out.extend(alone.into_iter().zip(self.with_place(&controls, &places, every)));
        out.sort();
        out.into_iter().map(|(_, line)| line).collect()
    }

    /// The controls with each text, all from the same look at the page. A missing text gets the seconds to appear.
    pub fn list(&mut self, texts: &[String], limit: f64) -> Result<(), Stop> {
        let limit = if self.opened { 3.0 } else { limit };
        self.before_look()?;
        let mut start = Instant::now();
        let end = start + seconds(limit);
        let with = |kind: &str, text: &str, every: &[Control]| {
            let shows = |c: &&Control| norm(&format!("{} {}", c.name, c.state(usize::MAX))).contains(&norm(text));
            every.iter().filter(|c| kind.is_empty() || c.kind.eq_ignore_ascii_case(kind)).filter(shows).cloned().collect::<Vec<_>>()
        };
        // the name of a kind stands for all of that kind, but only when no name comes any more
        let holds = |text: &str, every: &[Control], kinds: bool| {
            let found = with("", text, every);
            let found = printed(text).filter(|_| found.is_empty()).map_or(found, |(kind, inner)| with(kind, inner, every));
            let kind = text.trim_end_matches(['"', ' ']);
            if found.is_empty() && kinds && !kind.is_empty() {
                with(kind, "", every)
            } else {
                found
            }
        };
        let every = loop {
            self.alive()?;
            let look = Instant::now();
            self.began = look;
            let every = match self.shown() {
                Err(Stop::Lost(_)) if look < end => Vec::new(),
                every => every?,
            };
            if look < end && self.began_since(start) {
                (self.opened, start) = (true, Instant::now()); // on a busy PC the next page comes only now
                self.first_look(3.0)?;
                continue;
            }
            let empty = !every.iter().any(|c| c.kind != "Document");
            if look > end || !empty && texts.iter().all(|text| !holds(text, &every, self.only_looked).is_empty()) {
                break every;
            }
            self.pause(look)?;
        };
        if every.is_empty() {
            self.say("Chrome gives no controls for this page. If it still loads, --wait for a text on it. Else --look makes a picture, and --click \"X,Y\" clicks at a place in it");
            return Ok(());
        }
        for text in texts {
            let found = holds(text, &every, true);
            let inside = box_of(text, &found, &every).filter(|_| !norm(text).is_empty());
            let named = !norm(text).is_empty() && inside.is_none(); // else as many lines as for a whole page
            let found = whole_rows(inside.unwrap_or(found), &every);
            let few = found.len() <= 6;
            let out = self.listed(&found, &every, if named && few { 6000 } else { 120 }, named);
            if out.is_empty() {
                self.say(&format!(
                    "no matching controls{}",
                    if text.is_empty() { String::new() } else { format!(" for {}", quote(text, 90)) }
                ));
                continue;
            }
            self.say(&out[..out.len().min(150)].join("\n"));
            if out.len() > 150 {
                self.say(&format!("... {} more: use --list TEXT", out.len() - 150));
            }
        }
        self.tell_pdf();
        Ok(())
    }

    /// The text of the page in one piece, or from these words on.
    pub fn read(&mut self, start: &str) -> Result<(), Stop> {
        self.before_look()?;
        self.began = Instant::now(); // the page had to load first
        let mut parts = self.ask_frames("offhandy.read()")?.into_iter();
        // without the page itself there is no text, for example while it shows a dialog; a frame in it can hang alone
        let page = parts.next().unwrap_or(Err(Fault::Lost("the page has no content yet".into())))?;
        let parts: Vec<Value> = iter::once(page).chain(parts.flatten()).collect();
        let all: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
        let Some((mut out, more)) = excerpt(&all.join("\n"), start, READ_LIMIT) else {
            self.tell_pdf();
            return fail(format!("FAILED: the page has no text {}", quote(start, 90)));
        };
        if more > 0 {
            out += &format!("\n... {more} more letters: --read \"WORDS\" goes on from there");
        }
        self.say(&out);
        self.tell_pdf();
        Ok(())
    }

    /// Says what is missing when the page is a PDF: only the viewer around it has controls and texts.
    fn tell_pdf(&mut self) {
        let kind = self.sid().and_then(|sid| self.ask_main(&sid, "document.contentType"));
        if kind.is_ok_and(|kind| kind == "application/pdf") {
            self.say("note: this page is a PDF, and its text does not stand here; --look shows it");
        }
    }

    /// The whole page as a file, also what lies outside of the window. It never writes over a file.
    pub fn save_page(&mut self, file: &str) -> Result<(), Stop> {
        if let Some(why) = refuse::strange_server(file) {
            return fail(why);
        }
        let path = PathBuf::from(file);
        let ending = path.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
        let asked = path.clone();
        // a server that does not answer takes long
        let look = || win::limited(5, move || (asked.parent().is_some_and(Path::is_dir), asked.exists()));
        let (folder, there) = path.is_absolute().then(look).flatten().unwrap_or_default();
        if !folder || !matches!(&*ending, "pdf" | "png") {
            return fail(format!(
                "FAILED: --save takes a whole path in a folder that is there, with .pdf or .png at its end, not {}",
                quote(file, 300)
            ));
        }
        if there {
            return fail(format!("FAILED: {} is there already, and nothing was saved; give another name", quote(file, 300)));
        }
        self.before_look()?;
        self.began = Instant::now();
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let answer = if ending == "pdf" {
            chrome.call(&sid, "Page.printToPDF", json!({"printBackground": true, "preferCSSPageSize": true}), 60.0)?
        } else {
            let size = chrome.call(&sid, "Page.getLayoutMetrics", json!({}), 5.0)?["cssContentSize"].clone();
            let dots = self.ask_main(&sid, "devicePixelRatio")?.as_f64().unwrap_or(1.0);
            // Chrome draws the rest wrong
            if ["width", "height"].iter().any(|side| size[side].as_f64().unwrap_or(0.0) * dots > 16000.0) {
                return fail("FAILED: this page is too large for a .png; save it as .pdf");
            }
            let clip = json!({"x": 0, "y": 0, "width": size["width"], "height": size["height"], "scale": 1});
            chrome.call(&sid, "Page.captureScreenshot", json!({"format": "png", "captureBeyondViewport": true, "clip": clip}), 30.0)?
        };
        let data = answer["data"].as_str().and_then(pictures::decode).filter(|data| !data.is_empty());
        let Some(data) = data else { return fail("FAILED: Chrome gives nothing to save for this page") };
        let saved = File::create_new(&path).and_then(|mut file| {
            file.write_all(&data).inspect_err(|_| _ = std::fs::remove_file(&path))
            // the disk is full
        });
        saved.map_err(|e| Stop::Fail(format!("FAILED: the page is not saved: {e}")))?;
        self.say(&format!("saved the page as {} ({} KB)", quote(file, 300), data.len().div_ceil(1024)));
        if self.ask_main(&sid, "offhandy.cut_off()").is_ok_and(|cut| cut == true) {
            self.say("note: a part of this page scrolls by itself, and the file has only what the window shows of it");
        }
        Ok(())
    }

    /// A picture of the page, also while other windows cover it. The page itself notices nothing.
    pub fn look(&mut self) -> Result<(), Stop> {
        self.before_look()?;
        self.began = Instant::now();
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        if chrome.state().last_change(&sid).is_none_or(|change| change.elapsed() < seconds(0.25)) {
            let drawn = "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))"; // the last change is in the picture
            let _ = chrome.call(&sid, "Runtime.evaluate", json!({"expression": drawn, "awaitPromise": true}), 0.5);
        }
        let of = self.view()?; // before the picture: what moves later is noticed
        let at = self.ask_frames("offhandy.before_look()")?.swap_remove(0)?;
        if let Some(link) = chrome.state().links.get_mut(&*sid) {
            link.picture = None;
        }
        chrome.call(&sid, "Page.startScreencast", json!({"format": "png", "maxWidth": 1400, "maxHeight": 1400}), 5.0)?;
        let mut picture = None;
        chrome.until(4.0, |s| {
            s.links.get_mut(&*sid).is_none_or(|link| {
                picture = link.picture.take();
                picture.is_some()
            })
        });
        chrome.post(&sid, "Page.stopScreencast", json!({}));
        let data = picture.as_ref().and_then(|p| pictures::decode(p["data"].as_str()?));
        let (Some(picture), Some(data)) = (picture, data.filter(|d| d.len() > 24)) else {
            return fail(
                "FAILED: Chrome draws no picture of this page now. When the user has minimized its window, --list and --read still work",
            );
        };
        let side = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as f64; // in the head of a PNG file
        let (w, h) = (side(16), side(20));
        let file = pictures::file("png").and_then(|file| std::fs::write(&file, &data).map(|()| file));
        let file = file.map_err(|e| Stop::Fail(format!("FAILED: the picture is not saved: {e}")))?;
        if let Some(page) = self.session.pages.last_mut() {
            page.picture = Some(Picture { size: [w, h], scale: picture["metadata"]["deviceWidth"].as_f64().unwrap_or(w) / w, of, at });
        }
        self.say_picture("page", [w as u32, h as u32], &file);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_stays_in_its_row() {
        let text = |node: i64, name: &str| Control { node, kind: "Text", name: name.into(), named: true, ..Control::default() };
        let button = |node: i64| Control { kind: "Button", ..text(node, "Cancel") };
        let old = [text(1, "Order 102"), button(2), text(3, "Order 103"), button(4)];
        let place = places(&old)[&button(2).key()].clone();
        let there = |now: &[Control]| place.is_of(&button(2), now);
        assert!(there(&old) && there(&[text(1, "Order 102"), text(5, "Saved"), button(2), text(3, "Order 103")]));
        // the row has no button any more, and its element is in the next one: with the old element of the text, or with new ones
        assert!(!there(&[text(5, "Order 102"), text(1, "Order 103"), button(2)]));
        assert!(!there(&[text(5, "Order 102"), text(6, "Order 103"), button(2)]));
        // the same where a row begins with its button; a click can change one of the texts in a row
        let old =
            [text(9, "Orders"), button(2), text(1, "Order 102"), text(7, "1 piece"), button(4), text(3, "Order 103"), text(8, "5 pieces")];
        let place = places(&old)[&button(2).key()].clone();
        let there = |now: &[Control]| place.is_of(&button(2), now);
        assert!(there(&old) && there(&[text(9, "Orders"), button(2), text(1, "Order 102"), text(7, "2 pieces"), button(4)]));
        assert!(!there(&[text(9, "Orders"), button(2), text(1, "Order 103"), text(7, "5 pieces"), button(4), text(3, "Order 104")]));
        let long: Vec<_> = iter::once(button(0)).chain((1..21).map(|i| text(i, &format!("Order {i}")))).collect();
        assert_eq!(places(&long)[&button(0).key()].next.len(), 8);
        assert!(!there(&[text(9, "Orders"), button(2), text(5, "Order 101"), text(6, "4 pieces"), button(4), text(10, "Order 102")]));
    }
}
