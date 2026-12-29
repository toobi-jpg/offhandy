//! The steps that fill in a page: --set, --type and --key.

use super::find::{is_entry, Order, Usable, SET_ORDER, TYPE_ORDER};
use super::{files_in, seconds};
use crate::engine::args;
use crate::engine::cdp::Fault;
use crate::engine::page::{Control, Key, KEYS, QUIET};
use crate::engine::run::{fail, Run, Stop, ENTRIES};
use crate::engine::text::{has, norm, number_text, on_or_off, plain, quote, same_number, value as shown};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::mem::take;
use std::path::Path;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Instant;

/// Why nobody can tell how the page took what a step has sent.
pub(super) fn silent(fault: Fault) -> Stop {
    match fault {
        Fault::Slow => {
            Stop::Fail("FAILED: the page does not answer any more, so the step is not checked; look before you repeat it".into())
        }
        fault => fault.into(),
    }
}

fn no_entry<'a>(c: &Control, value: &str, entries: impl Iterator<Item = &'a str>) -> String {
    let entries: Vec<String> = entries.take(40).map(|entry| quote(entry, 90)).collect();
    format!("FAILED: {} has no entry {}. The entries are: {}", c.title(), quote(value, 90), entries.join(", "))
}

/// What the fields of the browser for a date, a time or a colour take.
fn date_form(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "date" => "2027-01-31",
        "time" => "17:15",
        "datetime-local" => "2027-01-31T17:15",
        "month" => "2027-01",
        "week" => "2027-W04",
        "color" => "#ff8800",
        _ => return None,
    })
}

impl Run<'_> {
    fn focus(&mut self, c: &Control) -> Result<(), Stop> {
        if self.ask(c, "focused", &[])? == true || self.ask(c, "focus", &[])? == true {
            return Ok(());
        }
        let focused = |run: &Self, limit: f64| {
            let end = Instant::now() + seconds(limit);
            while Instant::now() < end {
                if run.ask(c, "focused", &[]).is_ok_and(|yes| yes == true) {
                    return true;
                }
                sleep(seconds(0.01));
            }
            false
        };
        if focused(self, 0.1) {
            return Ok(());
        }
        if !c.editable {
            return fail(format!("FAILED: {} does not take the focus, and nothing was sent; use --click", c.line(120)));
        }
        let aim = self.aim(c, true)?;
        self.press_on(&aim)?;
        if focused(self, 0.6) {
            Ok(())
        } else {
            fail(format!("FAILED: {} does not take the focus, not even from the click that was sent", c.line(120)))
        }
    }

    /// Like `ask`, for a function that changes the page: from then on the step must not begin again.
    pub(super) fn change(&self, c: &Control, function: &str, args: &[Value]) -> Result<Value, Fault> {
        let object = self.object(c)?;
        self.sent.set(true);
        self.call_on(&c.sid, &object, function, args, true)
    }

    fn text_of(&self, c: &Control) -> String {
        self.ask(c, "facts", &[]).ok().and_then(|f| f["text"].as_str().map(str::to_string)).unwrap_or_default()
    }

    /// Replaces the text of a field as a person would.
    fn type_keys(&mut self, c: &Control, text: &str, facts: &Value) -> Result<(), Stop> {
        let empty = |run: &Self| !run.ask(c, "blank", &[json!(c.name)]).is_ok_and(|blank| blank == false);
        let lost = || format!("FAILED: the page took the focus away from {}, so nothing was typed", c.line(120));
        let ready = self.ask(c, "enter", &[json!(c.name)])? == true;
        if !ready {
            self.focus(c)?;
        }
        let mut cleared = false;
        for pause in [0.0, 0.2, 0.5] {
            // some editors notice the selection only a moment later
            cleared = ready || empty(self);
            if cleared {
                break;
            }
            self.key("ctrl+a")?;
            sleep(seconds(pause));
            if self.ask(c, "focused", &[])? != true {
                return fail(lost());
            }
            self.key("backspace")?;
            let end = Instant::now() + seconds(0.15);
            while !empty(self) && Instant::now() < end {
                sleep(seconds(0.01));
            }
        }
        if !cleared && !empty(self) {
            self.key("ctrl+a")?; // a field that is never empty: the first letter replaces the old text
        }
        if !ready && self.ask(c, "focused", &[])? != true {
            return fail(lost());
        }
        let unheard = c.kind == "Edit" && facts["rich"] != true && !self.hears_keys().unwrap_or(true);
        self.mark(if unheard { 0.0 } else { QUIET });
        self.unheard = unheard;
        let (text, soft) = self.fitting(text)?;
        if text.len() > 300 && facts["rich"] != true && !(soft && text.contains('\n')) {
            self.insert_long(&text)?;
        } else {
            self.send_letters(c, &text, soft, c.kind == "Edit" && facts["rich"] != true)?;
        }
        self.typed = (!unheard).then(Instant::now);
        Ok(())
    }

    /// Asks the control again and again until the answer is right. When the page has replaced it, it is looked up anew. The
    /// answer is null when the page went on without it, so that nothing could be checked.
    fn verify(
        &mut self,
        c: &Control,
        name: &str,
        usable: Usable,
        order: Order,
        limit: f64,
        right: &dyn Fn(&Value) -> bool,
    ) -> Result<(bool, Value), Stop> {
        let end = Instant::now() + seconds(limit.min(10.0)); // a field that cuts a long text off never gets right
        let (mut c, mut last) = (c.clone(), Value::Null);
        loop {
            self.alive()?;
            match self.ask(&c, "facts", &[]) {
                Ok(facts) if facts["there"] == true => {
                    if right(&facts) {
                        if let (true, Some(tree)) = (self.unheard, self.last_tree.borrow_mut().as_mut()) {
                            let field = tree.controls.iter_mut().find(|one| one.key() == c.key());
                            field.into_iter().for_each(|field| field.value = facts["text"].as_str().unwrap_or("").into());
                        }
                        return Ok((true, facts));
                    }
                    last = facts;
                }
                Ok(_) | Err(Fault::Lost(_)) => {
                    self.acted = None;
                    match self.find(name, usable, order, false, 0.2) {
                        Ok(new) => c = new,
                        Err(Stop::Dialog) => return Err(Stop::Dialog),
                        Err(_) if Instant::now() > end => {
                            // it went on without the control only when the page around all frames still answers, or has closed
                            let sid = self.sid().unwrap_or_else(|_| c.sid.clone());
                            return match self.chrome()?.call(&sid, "Runtime.evaluate", json!({"expression": "0"}), 5.0) {
                                Ok(_) | Err(Fault::Lost(_)) => Ok((last.is_null(), last)),
                                Err(fault) => Err(silent(fault)),
                            };
                        }
                        Err(_) => {}
                    }
                }
                Err(fault) => return Err(silent(fault)),
            }
            if Instant::now() > end && !last.is_null() {
                return Ok((false, last));
            }
            if Instant::now() > end + seconds(2.0) {
                return Err(silent(Fault::Slow)); // the page replaces it again and again, so nobody could read it
            }
            sleep(seconds(0.015));
        }
    }

    /// `check`: the value is an entry when the field has a list. Without it the Enter key that follows takes the entry.
    pub fn set_value(&mut self, name: &str, value: &str, check: bool) -> Result<(), Stop> {
        if self.name_files(name, value)? {
            return Ok(());
        }
        let files = Some(files_in(value)).filter(|files| !files.is_empty() && files.iter().all(|file| Path::new(file).is_absolute()));
        let usable = |c: &Control| c.can_set() || c.can_type() || files.is_some() && c.kind == "Button" && !c.disabled;
        let missing = |stop: &Stop| matches!(stop, Stop::Fail(why) if why.starts_with("FAILED: no usable control"));
        let c = match self.find(name, &usable, SET_ORDER, false, 5.0) {
            // a part of the page on which a person drops files has no kind of its own
            Err(stop) if files.is_some() && missing(&stop) => {
                let any = |c: &Control| c.named && !c.disabled && c.list.is_none() && c.kind != "Document";
                self.find(name, &any, SET_ORDER, false, 0.0).map_err(|other| if missing(&other) { stop } else { other })?
            }
            c => c?,
        };
        let facts = self.ask(&c, "facts", &[])?;
        if let Some(files) = files.as_ref().filter(|_| !(c.can_set() || c.can_type())) {
            return self.give_to_field(&c, &facts, files);
        }
        if facts["secret"] == true {
            return fail("REFUSED: this is a password field");
        }
        self.show_control(&c);
        let (was, title) = (Some(c.state(120)).filter(|s| !s.is_empty()).unwrap_or("empty".into()), c.title());
        let on =
            |facts: &Value| [("true", "On"), ("mixed", "Mixed")].iter().find(|(on, _)| facts["on"] == *on).map_or("Off", |(_, word)| word);
        let gone = |value: &str| format!("set {title} to {value}; the page has replaced it, so this is not checked");
        let mut new = c.clone();
        if c.on.is_some() || c.kind == "RadioButton" {
            let Some(wanted) = on_or_off(value).filter(|on| *on || c.kind != "RadioButton") else {
                let takes = if c.kind == "RadioButton" { "on only; choose another one instead" } else { "on or off" };
                return fail(format!("FAILED: {} {title} does not take {}: it takes {takes}", c.kind, quote(value, 90)));
            };
            let should = if wanted { "On" } else { "Off" };
            if on(&facts) != should {
                let aim = self.aim(&c, true)?;
                self.press_on(&aim)?;
            }
            let (mut done, mut last) = self.verify(&c, name, &usable, SET_ORDER, 2.0, &|f| on(f) == should)?;
            self.settle()?; // a page can take it back a moment later
            if let Some(now) = self.ask(&c, "facts", &[]).ok().filter(|now| done && now["there"] == true) {
                (done, last) = (on(&now) == should, now);
            }
            let word = if c.kind == "RadioButton" { "selected" } else { should };
            if last.is_null() {
                self.say(&gone(word));
                return Ok(());
            }
            if !done {
                return fail(format!("FAILED: {} {title} shows {} instead of {word}", c.kind, on(&last)));
            }
            (new.on, new.selected) = if c.on.is_some() { (Some(should), None) } else { (None, Some(true)) };
        } else if c.plain_list {
            let of_list = |e: &&Control| e.list == Some(c.node) && e.document == c.document && !e.disabled;
            let entries: Vec<Control> = self.seen.iter().filter(of_list).cloned().collect();
            let hits: Vec<Control> = entries.iter().filter(|e| norm(&e.name) == norm(value)).cloned().collect();
            let Some(entry) = hits.iter().find(|e| e.selected == Some(true)).or(hits.first()) else {
                return fail(no_entry(&c, value, entries.iter().map(|e| e.name.as_str())));
            };
            let all = hits.iter().map(|e| Ok(json!({"objectId": self.object(e)?}))).collect::<Result<Vec<_>, Fault>>()?;
            if let Value::Array(after) = self.ask(&c, "differ", &all)? {
                let lines = hits.iter().zip(after).map(|(entry, after)| {
                    let after = after.as_str().filter(|after| !after.is_empty()).map(|after| format!(" after {}", quote(after, 90)));
                    format!("@{} {}{}", self.number(entry, &HashMap::new(), &[]), entry.line(120), after.unwrap_or_default())
                });
                return fail(format!(
                    "FAILED: {title} has {} entries {}; --click the number of the right one:\n  {}",
                    hits.len(),
                    quote(value, 90),
                    lines.collect::<Vec<_>>().join("\n  ")
                ));
            }
            self.mark(QUIET);
            let answer = self.change(&c, "choose", &[json!({"objectId": self.object(entry)?})])?;
            self.kept(&c, &answer["shows"])?;
            let text = if answer["same"] == true {
                format!("{title} shows {} already", quote(value, 90))
            } else {
                format!("chose {} in {title}", quote(value, 90))
            };
            self.say(&text);
            return Ok(());
        } else if c.kind == "Slider" || c.kind == "Spinner" && !c.editable {
            let Some(wanted) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else {
                return fail(format!("FAILED: {title} takes a number, not {}", quote(value, 90)));
            };
            new.value = self.slide(&c, wanted, &facts)?;
            if new.value != number_text(wanted) {
                return fail(format!("FAILED: {} {title} shows {} instead of {}", c.kind, shown(&new.value, 90), number_text(wanted)));
            }
        } else if let Some(form) = date_form(facts["type"].as_str().unwrap_or("")) {
            self.mark(QUIET);
            let got = self.change(&c, "assign", &[json!(value)])?.as_str().unwrap_or("").to_string();
            if got.to_lowercase() != value.to_lowercase().replace(' ', "t") {
                return fail(format!("FAILED: {title} takes a value such as {form}, not {}", quote(value, 90)));
            }
            new.value = got;
        } else if c.can_type() {
            self.type_keys(&c, value, &facts)?;
            if c.kind == "ComboBox" && check && self.take_entry(&c, value)? {
                self.say(&format!("chose {} in {title}", quote(value, 90)));
                return Ok(());
            }
            let completed = |shows: &str| c.kind == "ComboBox" && !check && norm(shows).starts_with(&norm(value));
            let right = |f: &Value| {
                f["text"].as_str().is_some_and(|shows| norm(shows) == norm(value) || same_number(value, shows) || completed(shows))
            };
            let (done, last) = self.verify(&c, name, &usable, SET_ORDER, 2.5 + 0.025 * value.chars().count() as f64, &right)?;
            let shows = last["text"].as_str().unwrap_or("").to_string();
            if !done {
                return fail(format!("FAILED: {} {title} shows {} instead of {}", c.kind, quote(&shows, 300), quote(value, 300)));
            }
            if last.is_null() {
                self.say(&gone(&quote(value, 90)));
                return Ok(());
            }
            new.value = shows;
        } else {
            return self.pick(&c, value);
        }
        self.say(&format!("set {}, was {was}", new.line(120)));
        Ok(())
    }

    /// Moves a slider: the one of the browser at once, one that the page draws itself with the arrow keys.
    fn slide(&mut self, c: &Control, wanted: f64, facts: &Value) -> Result<String, Stop> {
        let read = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
        self.mark(QUIET);
        if facts["type"] == "range" {
            let got = self.change(c, "assign", &[json!(number_text(wanted))])?;
            return Ok(read(&got).map(number_text).unwrap_or_default());
        }
        self.focus(c)?;
        let mut now = read(&facts["now"]).unwrap_or(0.0);
        for _ in 0..300 {
            if now == wanted {
                break;
            }
            self.key(if now < wanted { "right" } else { "left" })?;
            let before = now;
            let end = Instant::now() + seconds(0.3); // a page can draw the new value a moment later
            while now == before && Instant::now() < end {
                now = read(&self.ask(c, "facts", &[])?["now"]).unwrap_or(before);
            }
            if now == before || (now < wanted) != (before < wanted) && now != wanted {
                break; // it is at its end, or its steps jump over the value
            }
        }
        Ok(number_text(now))
    }

    /// Whether an entry is in the list that a field names as its own. None: it names no list.
    fn owns(&self, c: &Control, entry: &Control) -> Option<bool> {
        let entry = if entry.document == c.document { json!({"objectId": self.object(entry).ok()?}) } else { Value::Null };
        self.ask(c, "owns", &[entry]).ok()?.as_bool()
    }

    /// Whether a new entry belongs to a field. When the field names its list, only that one counts. Else each does, but a cell only while the
    /// field says that its list is open: a table can show what someone types.
    fn offers(&self, c: &Control, entry: &Control, every: &[Control]) -> bool {
        let open = || every.iter().any(|e| e.key() == c.key() && e.open == Some(true));
        self.owns(c, entry).unwrap_or_else(|| entry.kind != "DataItem" || open())
    }

    /// The entry with exactly this text in the list that a field has opened. A list that asks the server gets more time. `old`: the ones with
    /// this text that were on the page before, for example a cell of a table. Such a one counts only in the list that the field names, or, when
    /// it names none and says that its list is open, as an option when nothing new comes.
    fn choose(&mut self, c: &Control, value: &str, old: &[(Arc<str>, i64)], limit: f64) -> Result<Option<Control>, Stop> {
        let start = Instant::now();
        loop {
            self.settle()?;
            let look = Instant::now();
            let every = self.tree()?;
            let (chrome, sid) = (self.chrome()?, self.sid()?);
            let asks = chrome.state().family(&sid).iter().any(|(_, link)| !link.requests.is_empty());
            let over = start.elapsed() > seconds(if asks { 3.0 } else { limit });
            let (before, new): (Vec<_>, Vec<_>) =
                every.iter().filter(|e| is_entry(e, value) && !e.disabled).partition(|e| old.contains(&e.key()));
            let open = || every.iter().any(|e| e.key() == c.key() && e.open == Some(true));
            let entry = new
                .into_iter()
                .filter(|e| self.offers(c, e, &every))
                .min_by_key(|e| e.kind == "DataItem")
                .or_else(|| before.iter().copied().find(|e| self.owns(c, e) == Some(true)))
                .or_else(|| before.iter().copied().find(|e| over && e.selected.is_some() && open() && self.owns(c, e).is_none()));
            if entry.is_some() || over {
                return Ok(entry.cloned());
            }
            self.pause(look)?;
        }
    }

    /// One click on an entry, or Enter when it is the one that Enter takes and has no place for a click.
    fn click_entry(&mut self, entry: &Control) -> Result<(), Stop> {
        match self.aim(entry, true) {
            Err(Stop::Covered(_)) if self.ask(entry, "highlighted", &[])? == true => {
                self.mark(QUIET);
                self.key("enter")
            }
            aim => self.press_on(&aim?),
        }
    }

    /// Takes the entry from the list that a field opens while someone types. False when no list has this entry.
    fn take_entry(&mut self, c: &Control, value: &str) -> Result<bool, Stop> {
        // what the page shows with this text
        let around = |every: &[Control]| {
            let mut near: HashMap<(&str, String), usize> = HashMap::new();
            for e in every.iter().filter(|e| !ENTRIES.contains(&e.kind) && e.list.is_none() && has(value, &e.name)) {
                *near.entry((e.kind, e.name.clone())).or_default() += 1;
            }
            near
        };
        let mut old: Vec<_> = take(&mut self.seen).iter().filter(|e| is_entry(e, value)).map(Control::key).collect();
        let before = around(&self.tree()?);
        let start = Instant::now();
        loop {
            let Some(entry) = self.choose(c, value, &old, 0.7)? else { return Ok(false) };
            old.retain(|key| *key != entry.key());
            let before = self.sent.replace(false);
            let result = self.click_entry(&entry);
            let sent = self.sent.replace(before || self.sent.get());
            match result {
                Ok(()) => break,
                Err(Stop::Lost(_)) if !sent && start.elapsed() < seconds(5.0) => sleep(seconds(0.02)), // the list draws its entries anew
                Err(stop) => return Err(stop),
            }
        }
        let end = Instant::now() + seconds(0.8);
        while Instant::now() < end {
            self.settle()?;
            let look = Instant::now();
            let every = match self.tree() {
                Err(Stop::Lost(_)) => Vec::new(), // the click has opened the next page
                every => every?,
            };
            let left = |e: &Control| is_entry(e, value) && !old.contains(&e.key()) && self.offers(c, e, &every);
            let (after, still_open) = (around(&every), every.iter().any(left));
            if after.iter().any(|(what, n)| before.get(what).is_none_or(|old| n > old))
                || norm(&self.text_of(c)) == norm(value) && (!c.editable || !still_open)
            {
                return Ok(true);
            }
            self.pause(look)?;
        }
        fail(format!(
            "FAILED: the entry {} in the list of {} was clicked, but nothing on the page shows it yet; look before you repeat it",
            quote(value, 90),
            c.title()
        ))
    }

    /// An entry of a drop-down in which nobody can type, and which the page draws itself.
    fn pick(&mut self, c: &Control, value: &str) -> Result<(), Stop> {
        if norm(&self.text_of(c)) == norm(value) {
            self.say(&format!("{} shows {} already", c.title(), quote(value, 90)));
            return Ok(());
        }
        let is_open = |run: &Self| run.ask(c, "facts", &[]).is_ok_and(|f| f["open"] == true);
        if !is_open(self) {
            let aim = self.aim(c, true)?;
            self.press_on(&aim)?;
        }
        if self.take_entry(c, value)? {
            self.say(&format!("chose {} in {}", quote(value, 90), c.title()));
            return Ok(());
        }
        let entries: Vec<String> =
            self.tree()?.into_iter().filter(|e| e.kind == "ListItem" && e.list.is_none() && e.named).map(|e| e.name).collect();
        if is_open(self) {
            self.key("esc")?;
        }
        fail(no_entry(c, value, entries.iter().map(String::as_str)))
    }

    pub fn type_step(&mut self, name: &str, text: &str) -> Result<(), Stop> {
        if name == "page" {
            self.settle()?;
            // into what has the focus now
            self.mark(QUIET);
            let (text, soft) = self.fitting(text)?;
            self.send_text(&text, soft)?;
            self.typed = Some(Instant::now());
            let text = &text;
            self.say(&format!("typed {}", shown(text, 90)));
            return Ok(());
        }
        let usable = |c: &Control| c.can_type() || c.can_set();
        let c = self.find(name, &usable, TYPE_ORDER, false, 5.0)?;
        let facts = self.ask(&c, "facts", &[])?;
        if facts["secret"] == true {
            return fail("REFUSED: this is a password field");
        }
        if !c.can_type() {
            return self.set_value(name, text, true);
        }
        self.show_control(&c);
        self.type_keys(&c, text, &facts)?;
        let shows = |f: &Value| plain(f["text"].as_str().unwrap_or(""));
        let (done, last) = self.verify(&c, name, &usable, TYPE_ORDER, 2.5 + 0.025 * text.chars().count() as f64, &|f| {
            shows(f) == plain(text) || same_number(text, &shows(f))
        })?;
        if !done {
            let shows = shown(last["text"].as_str().unwrap_or(""), 300);
            return fail(format!("FAILED: {} {} shows {shows} after the typing", c.kind, c.title()));
        }
        let other = last["text"]
            .as_str()
            .filter(|shows| *shows != text && same_number(text, shows))
            .map(|shows| format!(", which shows {}", quote(shows, 90)))
            .unwrap_or_default();
        let one_line = |text: &str| !text.trim_end().contains('\n');
        let unsure = if last.is_null() {
            "; the page has replaced it, so this is not checked"
        } else if !one_line(text) && last["text"].as_str().is_some_and(one_line) {
            ", which keeps it on one line"
        } else {
            ""
        };
        self.say(&format!("typed {} in {} {}{other}{unsure}", shown(text, 90), c.kind, c.title()));
        Ok(())
    }

    /// `field`: only into one that takes a value, for the Enter key of --enter: a link can have the name too.
    pub fn press(&mut self, name: &str, keys: &str, field: bool) -> Result<(), Stop> {
        let keys = args::keys(keys);
        let Some(all) = keys.iter().map(|key| Key::of(key)).collect::<Option<Vec<_>>>().filter(|all| !all.is_empty()) else {
            return fail(format!(
                "FAILED: the keys are {}, f1 to f12, a letter or a digit, also with ctrl+, shift+ or alt+ before it",
                KEYS.map(|k| k.0).join(", ")
            ));
        };
        if all.iter().any(Key::uses_clipboard) {
            return fail("REFUSED: copy, cut and paste would change the clipboard of the user. --list and --read show a text, --set and --type put one in, and --clipboard TEXT puts one there when the user asks for it");
        }
        let mut about = String::new();
        if name == "page" {
            self.settle()?; // a page that has just opened does not listen yet
        } else {
            // else what has the focus now, for example after a --click in a drawing
            let usable = |c: &Control| {
                let other = c.can_click() || matches!(c.kind, "List" | "Group" | "Table" | "DataGrid" | "Tree" | "Image");
                c.can_set() || c.can_type() || !field && other
            };
            let c = self.find(name, &usable, SET_ORDER, false, 5.0)?;
            if self.ask(&c, "facts", &[])?["secret"] == true {
                return fail("REFUSED: this is a password field");
            }
            self.show_control(&c);
            self.focus(&c)?;
            about = format!(" in {}", c.title());
        }
        if all.iter().any(Key::opens_list) && self.focus_kind()? == "list" {
            return fail("FAILED: nothing was sent, because the list of a plain drop-down would open over the windows of the user; --set NAME ENTRY takes an entry");
        }
        for key in &keys {
            self.mark(if matches!(key.as_str(), "home" | "end" | "pageup" | "pagedown") { 0.15 } else { QUIET }); // pages scroll there step by step
            self.key(key)?;
            if keys.len() > 1 {
                self.settle()?;
                self.mark(QUIET);
            }
        }
        self.say(&format!("pressed {}{about}", keys.join(" ")));
        Ok(())
    }
}
