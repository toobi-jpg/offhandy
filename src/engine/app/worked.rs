//! The steps that worked in an app. When a job is over, Offhandy keeps them by itself, and the next session gets them together with the notes.
//! They go to a file, so a row, a tab or a document is only its kind there, <ListItem>, and a value only the word VALUE. The names that stay, as
//! that of a button, can still be a person or a short text: SECURITY.md says so.

use super::input::{function_key, KEYS};
use crate::engine::args;
use crate::engine::faults::Busy;
use crate::engine::notes;
use crate::engine::run::{Engine, Run};
use crate::engine::text::{cut, norm, on_or_off, one_line, quote, without_addresses};
use crate::settings;
use std::collections::{HashMap, HashSet};
use std::mem::take;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// The kinds whose name mostly belongs to the app. That of any other one is often a text of the user: a row, a link, the title of a document or
/// a tab, a message in a chat.
const KEPT: [&str; 10] =
    ["Button", "SplitButton", "MenuItem", "CheckBox", "RadioButton", "ComboBox", "Edit", "Spinner", "Slider", "HeaderItem"];
/// Letters of a name.
const LONGEST: usize = 60;
/// Steps of a job: a longer one helps nobody.
const MOST: usize = 25;

/// A control that a step has used: its kind, and its name or the path of a menu entry.
pub type Used = (&'static str, String);

/// Whether a text can stand in the file: one that looks like a name of the app, and not like a file, an address, a number or a sentence.
fn may_stay(text: &str) -> bool {
    let is_ending = |end: &str| end.chars().take_while(|c| c.is_alphanumeric()).any(char::is_alphabetic);
    let text = one_line(text);
    // a key of a number pad is a part of what someone enters: "5", and on a phone "2 abc"
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    let is_number = text.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_numeric)
        && (letters().count() <= 4 || !letters().any(char::is_lowercase));
    !text.is_empty()
        && !is_number
        && text.chars().count() <= LONGEST
        && !text.contains(['@', '\\'])
        && !text.contains("://")
        && text.chars().filter(|c| c.is_numeric()).count() < 4
        && !text.split('.').skip(1).any(is_ending)
        && without_addresses(&text) == text
}

/// The name of a control, or its kind when the name can be private.
pub fn general(kind: &str, name: &str) -> String {
    if KEPT.contains(&kind) && may_stay(name) {
        cut(name, LONGEST)
    } else {
        format!("<{kind}>")
    }
}

/// None: the step has used a place in a picture.
fn target(used: Option<&Used>) -> String {
    let Some((kind, name)) = used else { return "<Place>".into() };
    let names: Vec<String> =
        if *kind == "MenuItem" { name.split(" > ").map(|name| general(kind, name)).collect() } else { vec![general(kind, name)] };
    if names.iter().all(|name| name.starts_with('<') && name.ends_with('>')) {
        format!("<{kind}>")
    } else {
        quote(&names.join(" > "), usize::MAX)
    }
}

fn keys(text: &str) -> String {
    let is_named = |key: &String| {
        let (with, last) = key.rsplit_once('+').unwrap_or(("", key));
        let named = KEYS.iter().any(|known| known.0 == last) || function_key(last).is_some();
        // shift alone makes a capital letter, and that is a text
        if ["", "shift"].contains(&with) {
            named
        } else {
            !last.is_empty() && with.split('+').all(|key| ["ctrl", "alt", "shift"].contains(&key))
        }
    };
    let keys = args::keys(text);
    match &keys[..] {
        keys if !keys.iter().all(is_named) => "KEYS".into(),
        [key] => key.clone(),
        keys => quote(&keys.join(" "), usize::MAX),
    }
}

/// A step as it is kept. None for one that does nothing in the app, also a --wait: its text can be a value or a row, and then it is wrong for the
/// next job. `used`: the controls that it has found, the last one is the one in use.
pub fn step(step: &str, v: &[String], used: &[Used]) -> Option<String> {
    let last = used.last();
    let kind = last.map_or("", |(kind, _)| *kind);
    let is_field = matches!(kind, "Edit" | "ComboBox" | "Document" | "Spinner" | "Slider");
    let what = match step {
        "click" | "tap" | "right" | "double" => target(last),
        "drag" => format!("{} {}", target(last), target(used.iter().rev().nth(1))), // it looks for the end first
        "set" if !is_field && on_or_off(&v[1]).is_some() => format!("{} {}", target(last), norm(&v[1])),
        "type" if v[0] == "page" => "page VALUE".into(),
        "set" | "type" | "enter" => format!("{} VALUE", target(last)),
        // the keys of a menu entry work without a control
        "key" if v[0] == "page" || kind == "MenuItem" => format!("page {}", keys(&v[1])),
        "key" => format!("{} {}", target(last), keys(&v[1])),
        _ => return None,
    };
    Some(format!("--{step} {what}"))
}

/// The steps in a line. A name has no quotation mark in it, so what stands between two of them is a name.
pub fn split(line: &str) -> Vec<&str> {
    let (mut steps, mut from, mut in_name) = (Vec::new(), 0, false);
    for (at, c) in line.char_indices() {
        in_name ^= c == '"';
        if !in_name && line[at..].starts_with(" --") {
            steps.push(&line[from..at]);
            from = at + 1;
        }
    }
    steps.push(&line[from..]);
    steps
}

/// The names of the controls in a line of steps.
pub fn names(steps: &str) -> HashSet<String> {
    let (mut names, mut is_name, mut drags) = (HashSet::new(), false, false);
    for (i, part) in steps.split('"').enumerate() {
        if i % 2 == 1 {
            if is_name {
                names.insert(norm(part));
            }
            is_name = drags; // only a --drag has a second one
        } else if let Some((_, last)) = part.rsplit_once("--") {
            let mut words = last.split_whitespace();
            drags = words.next() == Some("drag");
            is_name = drags || words.next().is_none();
        }
    }
    names
}

/// What a session has done in an app since its job began.
#[derive(Default)]
pub struct Work {
    steps: Vec<String>,
    calls: usize,
    /// The last run that did something went well, and no look after it has failed.
    good: bool,
    /// A run with --every has worked there too. Its steps are not kept, so the others are only a part of the job.
    pub every: bool,
}

impl Work {
    /// The line for the file, when it is worth one.
    fn line(self) -> Option<(String, usize)> {
        (self.good && !self.every && (2..=MOST).contains(&self.steps.len())).then(|| (self.steps.join(" "), self.calls))
    }
}

/// Keeps the steps of a job that is over. No run and no answer waits for that, so nobody hears when it fails.
pub fn store(home: &Path, work: HashMap<String, Work>) {
    let lines: Vec<_> = work.into_iter().filter_map(|(topic, work)| Some((topic, work.line()?))).collect();
    if lines.is_empty() || settings::learning().is_err() {
        return;
    }
    let (file, busy) = (home.join("notes.md"), Busy::new());
    thread::spawn(move || {
        let _busy = busy;
        for (topic, (steps, calls)) in lines {
            let _ = notes::keep(&file, &topic, &steps, calls);
        }
    });
}

/// The same for the sessions that had no run for this time: nobody has said --done.
pub fn store_idle(engine: &Engine, quiet: Duration) {
    let sessions: Vec<_> = engine.sessions.lock().unwrap().values().cloned().collect();
    for session in sessions {
        let Ok(mut session) = session.try_lock() else { continue };
        if session.last_run.is_some_and(|end| end.elapsed() > quiet) {
            store(&engine.home, take(&mut session.work));
        }
    }
}

impl Run<'_> {
    /// Adds this run to what the session has done in the app, and returns the heading of that. Not on a website.
    pub fn add_work(&mut self, good: bool) -> Option<String> {
        if settings::learning().is_err() {
            self.session.work.clear();
            return None;
        }
        if !self.app(|app| app.is_app())? {
            return None;
        }
        let (known, steps) = (self.topic.clone(), take(&mut self.worked));
        let topic = known.unwrap_or_else(|| self.site());
        let work = self.session.work.entry(topic.clone()).or_default();
        // after a step that failed, a look that goes well does not make the job good again
        (work.calls, work.good) = (work.calls + 1, good && (work.good || !steps.is_empty()));
        work.steps.extend(steps);
        Some(topic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(name: &str, v: &[&str], used: &[(&'static str, &str)]) -> Option<String> {
        let used: Vec<Used> = used.iter().map(|(kind, name)| (*kind, name.to_string())).collect();
        step(name, &v.iter().map(|v| v.to_string()).collect::<Vec<_>>(), &used)
    }

    #[test]
    fn a_name_that_can_be_private_does_not_stay() {
        for name in [
            "Save",
            "Save as...",
            "Report language:",
            "Track 123",
            "Step 1.5",
            "Mr. Smith",
            "C++ & C#",
            "保存",
            "and/or",
            "H1",
            "2 columns",
            &"x".repeat(60),
        ] {
            assert!(may_stay(name), "{name}");
        }
        for name in [
            "",
            " ",
            &"x".repeat(61),
            concat!("ada", "@example.com"),
            "C:\\Reports",
            "app://start",
            "Order 1234",
            "1 2 3 4",
            "5",
            "00",
            "+49",
            "2 ABC",
            "7 pqrs",
            "\u{665}",
            "\u{661}\u{662}\u{663}\u{664}",
            "report.docx",
            "Close (my report.docx)",
            "notes.tar.gz*",
            "Letter Ada (1).docx",
            "Close Payslip [Ada].pdf",
            "old.docx_backup",
            "example.com/login",
            "www.example.com",
        ] {
            assert!(!may_stay(name), "{name}");
        }
    }

    #[test]
    fn a_step_holds_nothing_private() {
        for (name, v, used, line) in [
            ("click", &["save"][..], &[("Button", "Save")][..], "--click \"Save\""),
            ("click", &["@4"], &[("Button", "Say \"Hi\"\n")], "--click \"Say 'Hi'\""),
            ("double", &["Ada"], &[("TreeItem", "Ada")], "--double <TreeItem>"),
            ("click", &["Ada"], &[("Text", "Ada")], "--click <Text>"),
            ("click", &["Close"], &[("Button", "Close report.docx")], "--click <Button>"),
            ("click", &["306,41"], &[], "--click <Place>"),
            ("click", &["7"], &[("Button", "7")], "--click <Button>"),
            (
                "click",
                &["Missing"],
                &[("MenuItem", "Item"), ("MenuItem", "Item > Mark as > Missing")],
                "--click \"Item > Mark as > Missing\"",
            ),
            ("click", &["x"], &[("MenuItem", "File > Recent > C:\\report.txt")], "--click \"File > Recent > <MenuItem>\""),
            ("click", &["x"], &[("MenuItem", "report.txt")], "--click <MenuItem>"),
            ("click", &["Delete"], &[("MenuItem", "<ListItem> > Delete")], "--click \"<ListItem> > Delete\""),
            ("drag", &["a", "b"], &[("Button", "Inbox"), ("Image", "Ada")], "--drag <Image> \"Inbox\""),
            ("click", &["Ada"], &[("TabItem", "Ada Lovelace")], "--click <TabItem>"),
            ("click", &["Ada"], &[("Group", "Ada: I am ill")], "--click <Group>"),
            ("set", &["Name", "Ada"], &[("Edit", "Name")], "--set \"Name\" VALUE"),
            ("set", &["Count", "1"], &[("Spinner", "Count")], "--set \"Count\" VALUE"),
            ("set", &["Loud", "On"], &[("CheckBox", "Loud")], "--set \"Loud\" on"),
            ("set", &["Ada", "off"], &[("ListItem", "Ada")], "--set <ListItem> off"),
            ("enter", &["Find", "Ada"], &[("Edit", "Find"), ("Edit", "Find")], "--enter \"Find\" VALUE"),
            ("type", &["page", "no"], &[], "--type page VALUE"),
            ("key", &["page", "Return"], &[], "--key page enter"),
            ("key", &["Notes", "down shift+End f5"], &[("Edit", "Notes")], "--key \"Notes\" \"down shift+end f5\""),
            ("key", &["Ada", "end"], &[("Document", "Ada - Chat")], "--key <Document> end"),
            ("key", &["Notes", "Ctrl+S"], &[("MenuItem", "File > Save")], "--key page ctrl+s"),
            ("key", &["Notes", "a d a"], &[("Edit", "Notes")], "--key \"Notes\" KEYS"),
            ("key", &["Notes", "end shift+a"], &[("Edit", "Notes")], "--key \"Notes\" KEYS"),
        ] {
            assert_eq!(kept(name, v, used).as_deref(), Some(line), "{name} {v:?}");
        }
        for (name, v) in
            [("wait", "Ada saved|!missing"), ("gone", "ListItem \"Ada\""), ("list", ""), ("scroll", "down"), ("size", "maximize")]
        {
            assert_eq!(kept(name, &[v], &[]), None, "{name} {v}");
        }
    }

    #[test]
    fn only_a_whole_job_that_went_well_has_a_line() {
        let line = |steps: Vec<String>, good| Work { steps, calls: 3, good, every: false }.line();
        let many = |n: usize| (0..n).map(|i| format!("--click {i}")).collect::<Vec<_>>();
        assert_eq!(line(many(2), true), Some(("--click 0 --click 1".into(), 3)));
        assert!(line(many(2), false).is_none() && line(many(25), true).is_some() && line(many(26), true).is_none());
        assert!(line(many(1), true).is_none(), "one step");
        let pages = vec!["--click \"Next\"".to_string(); 3];
        assert_eq!(
            line(pages, true),
            Some(("--click \"Next\" --click \"Next\" --click \"Next\"".into(), 3)),
            "a step that comes again stays"
        );
        assert!(Work { steps: many(2), calls: 3, good: true, every: true }.line().is_none(), "a part of a job");
    }

    #[test]
    fn the_names_of_a_line() {
        let line = "--double <TreeItem> --drag \"A\" \"B\" --set \"Say -- it\" VALUE --key \"Notes\" \"down up\" --key page \"up up\" \
                    --key page ctrl+- --click \"File > Save\" --drag <Image> \"C\"";
        let mut found: Vec<String> = names(line).into_iter().collect();
        found.sort();
        assert_eq!(found.join(", "), "a, b, c, file > save, notes, say -- it");
        let steps = split(line);
        assert_eq!(
            (steps.len(), steps[2], steps[5], steps[7]),
            (8, "--set \"Say -- it\" VALUE", "--key page ctrl+-", "--drag <Image> \"C\"")
        );
    }
}
