//! The steps of a run on a website: here its dialogs and files, and --wait. The others are in the files of steps/.
//! Those of a window of an app are in app/steps.rs.

mod fields;
mod find;
mod list;
mod mouse;

pub use list::{lines_of, Place};

use crate::engine::cdp::{Chooser, Dialog};
use crate::engine::page::{Control, Press, QUIET};
use crate::engine::run::{fail, Run, Stop};
use crate::engine::text::{norm, quote};
use crate::engine::wait::{seconds, Wait, STILL};
use crate::engine::win;
use crate::refuse;
use serde_json::{json, Value};
use std::mem::replace;
use std::path::PathBuf;
use std::time::Instant;

/// Seconds for which a request of the last action counts as work of the page. It can stay open for good, for example to bring news.
const ASKS: f64 = 10.0;

impl Dialog {
    /// Whether a name in --click answers it: true for OK, false for Cancel.
    fn answer(&self, name: &str) -> Option<bool> {
        match norm(name).as_str() {
            "ok" => Some(true),
            "leave" | "reload" if self.kind == "beforeunload" => Some(true),
            "cancel" | "stay" if self.kind != "alert" => Some(false),
            _ => None,
        }
    }

    fn text(&self) -> String {
        let answers = if self.kind == "alert" { "--click OK closes it" } else { "--click OK or --click Cancel answers it" };
        let text = if self.kind == "beforeunload" { "Leave site? Changes you made may not be saved." } else { &self.text };
        let value = if self.kind == "prompt" { format!(" = {}", quote(&self.value, 90)) } else { String::new() };
        format!("the page shows a dialog ({}): {}{value}; {answers}", self.kind, quote(text, 500))
    }
}

/// The files in a value: each in quotation marks, as in the dialog of Windows, or each on a line of its own.
fn files_in(value: &str) -> Vec<String> {
    value.split(if value.contains('"') { '"' } else { '\n' }).map(str::trim).filter(|f| !f.is_empty()).map(str::to_string).collect()
}

/// The names of these files for the output, when the page can get them.
fn checked(files: &[String], many: bool) -> Result<String, Stop> {
    if files.is_empty() {
        return fail("FAILED: this takes the whole path of a file");
    }
    if let Some(why) = files.iter().find_map(|file| refuse::strange_server(file)) {
        return fail(why);
    }
    // a server that does not answer takes long
    let there = |file: &String| {
        let path = PathBuf::from(file);
        path.is_absolute() && win::limited(5, move || path.exists()).unwrap_or(false)
    };
    if let Some(file) = files.iter().find(|file| !there(file)) {
        return fail(format!("FAILED: there is no file {}; give its whole path", quote(file, 300)));
    }
    if files.len() > 1 && !many {
        return fail("FAILED: the page takes only one file here");
    }
    Ok(files.iter().map(|file| quote(file, 300)).collect::<Vec<_>>().join(" "))
}

impl Run<'_> {
    // ---------------------------------------------------------------- dialogs and files

    /// The open dialog of the page, and the session that shows it.
    fn dialog<T>(&self, work: impl FnOnce(&str, &mut Dialog) -> T) -> Option<T> {
        let sid = self.sid().ok()?;
        let mut state = self.chrome.as_ref()?.state();
        let owner = state.family(&sid).into_iter().find(|(_, link)| link.dialog.is_some()).map(|(id, _)| id.to_string())?;
        state.links.get_mut(&owner)?.dialog.as_mut().map(|d| work(&owner, d))
    }

    pub fn has_dialog(&self) -> bool {
        self.dialog(|_, _| ()).is_some()
    }

    pub fn dialog_text(&self) -> Option<String> {
        self.dialog(|_, d| d.text())
    }

    /// What the page has asked while a browser of the user has answered with Cancel by itself, as Chrome does in a window that is not the last active
    /// one. Told once. The step before that has not done what it says.
    pub fn canceled(&self) -> Option<String> {
        let (page, mut state) = (self.page()?, self.chrome.as_ref()?.state());
        let sids: Vec<_> = state.links.keys().filter(|sid| state.root_of(sid) == Some(&page.root)).cloned().collect();
        let text = sids.iter().find_map(|sid| state.links.get_mut(sid)?.canceled.take())?;
        Some(format!("the page asked {}, and the user's browser has answered it with Cancel by itself, or the user has. It does that in a window that is not in use. Offhandy's own browser lets you answer, if the site allows it: page --open URL", quote(&text, 500)))
    }

    /// Says once what the page asks: a dialog, or a file.
    pub fn tell_dialog(&mut self) {
        if let Some(chrome) = self.chrome.as_ref().filter(|chrome| chrome.is_theirs() && self.has_dialog()) {
            chrome.until(0.1, |s| s.links.values().all(|link| link.dialog.is_none()));
            // it can be gone in a moment, see `canceled`
        }
        if let Some(text) = self.dialog(|_, d| if replace(&mut d.told, true) { None } else { Some(d.text()) }).flatten() {
            self.say(&text);
        }
        let asks = self.chooser(|c| !replace(&mut c.told, true) && c.files.is_empty());
        if asks == Some(true) {
            self.say("the page asks for a file: --set \"File name:\" PATH --click Open gives it, --click Cancel does not");
        }
    }

    /// --click OK or Cancel while the page shows a dialog.
    fn answer_dialog(&mut self, name: &str) -> Result<bool, Stop> {
        let found = self.dialog(|sid, d| {
            d.told = true;
            let answer = d.answer(name)?;
            d.answered = true;
            Some((sid.to_string(), answer, d.value.clone()))
        });
        let Some(found) = found else { return Ok(false) };
        let Some((sid, accept, value)) = found else { return Err(Stop::Dialog) };
        self.mark(QUIET);
        let chrome = self.chrome()?;
        self.sent.set(true);
        chrome.post(&sid, "Page.handleJavaScriptDialog", json!({"accept": accept, "promptText": value}));
        if !chrome.until(3.0, |s| s.links.get(&sid).is_none_or(|link| link.dialog.as_ref().is_none_or(|d| !d.told))) {
            return fail("FAILED: the dialog of the page does not close");
        }
        self.say(&format!("clicked {} in the dialog of the page", if accept { "OK" } else { "Cancel" }));
        Ok(true)
    }

    fn chooser<T>(&self, work: impl FnOnce(&mut Chooser) -> T) -> Option<T> {
        let sid = self.sid().ok()?;
        self.chrome.as_ref()?.state().links.get_mut(&*sid)?.chooser.as_mut().map(work)
    }

    /// --set "File name:" PATH after a click on an upload button. Windows shows no file dialog for it.
    fn name_files(&mut self, name: &str, value: &str) -> Result<bool, Stop> {
        if norm(name).trim_end_matches(':') != "file name" {
            return Ok(false);
        }
        self.settle()?;
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        if !chrome.until(2.0, |s| s.links.get(&*sid).is_none_or(|link| link.chooser.is_some())) || self.chooser(|c| c.told = true).is_none()
        {
            return Ok(false); // perhaps the page itself has a field with this name
        }
        let files = files_in(value);
        let names = checked(&files, self.chooser(|c| c.many) != Some(false))?;
        self.chooser(|c| c.files = files);
        self.say(&format!("set Edit \"File name:\" = {names}"));
        Ok(true)
    }

    /// --set FIELD PATH for a field of the page that takes files, which is a button for everybody else.
    fn give_to_field(&mut self, c: &Control, facts: &Value, files: &[String]) -> Result<(), Stop> {
        if facts["type"] != "file" {
            return self.drop_files(c, files);
        }
        let names = checked(files, facts["many"] == true)?;
        self.show_control(c);
        self.mark(QUIET);
        let object = self.object(c)?;
        self.sent.set(true);
        self.chrome()?.call(&c.sid, "DOM.setFileInputFiles", json!({"files": files, "objectId": object}), 20.0)?;
        self.say(&format!("set {} = {names}", c.title()));
        Ok(())
    }

    /// The same for a part of the page on which a person drops files.
    fn drop_files(&mut self, c: &Control, files: &[String]) -> Result<(), Stop> {
        let names = checked(files, true)?;
        let aim = self.aim(c, true)?;
        let Some(hit) = &aim.hit else { return Err(Stop::Lost("the control is gone".into())) };
        self.show_rect(aim.rect);
        self.bring_mouse(&aim, Press::Left)?; // a frame has to be drawn first
        self.ask(hit, "watch_files", &[])?;
        self.mark(QUIET);
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let drag = |kind: &str| {
            let data = json!({"items": [], "files": files, "dragOperationsMask": 1});
            let sent = chrome.input(&sid, "Input.dispatchDragEvent", json!({"type": kind, "x": aim.x, "y": aim.y, "data": data}))?;
            chrome.answer(&sid, sent, Instant::now() + seconds(5.0))
        };
        let wants = drag("dragEnter").and_then(|_| drag("dragOver")).and_then(|_| self.ask(hit, "wants_files", &[]));
        if !wants.as_ref().is_ok_and(|wants| *wants == true) {
            let _ = drag("dragCancel");
            wants?;
            let way = "--click it, and when the page asks for a file, --set \"File name:\" PATH --click Open";
            return fail(format!("FAILED: {} is no field for files, and takes none that are dropped on it. {way}", c.line(120)));
        }
        self.sent.set(true);
        drag("drop")?;
        if self.ask(hit, "got_files", &[]).is_ok_and(|got| got == false) {
            return fail(format!("FAILED: {} did not take what was dropped on it; look before you repeat it", c.line(120)));
        }
        // a page can keep files away from all of itself, and that looks the same
        self.say(&format!("dropped {names} on {}; look whether the page shows it", c.title()));
        Ok(())
    }

    fn give_files(&mut self, name: &str) -> Result<bool, Stop> {
        let (open, cancel) = (norm(name) == "open", norm(name) == "cancel");
        if !(open || cancel) {
            return Ok(false);
        }
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let Some(chooser) = chrome.state().links.get_mut(&*sid).and_then(|link| link.chooser.take_if(|c| cancel || !c.files.is_empty()))
        else {
            return Ok(false); // no file has a name yet: then it is a button of the page
        };
        if open {
            let Some(node) = chooser.node else { return fail("FAILED: this page asks for files in a way that only a person can answer") };
            self.mark(QUIET);
            self.sent.set(true);
            chrome.call(&chooser.sid, "DOM.setFileInputFiles", json!({"files": chooser.files, "backendNodeId": node}), 20.0)?;
        }
        self.say(&format!("clicked {} in the question of the page for a file", if open { "Open" } else { "Cancel" }));
        Ok(true)
    }

    // ---------------------------------------------------------------- waiting and reading

    /// `gone`: until none of the texts is there any more. One with a ! stops it then too.
    pub fn wait_text(&mut self, texts: &str, limit: f64, gone: bool) -> Result<(), Stop> {
        let (mut wait, mut was_still) = (Wait::new(texts, limit, gone), false);
        let (words, mut fresh, mut shown) = (wait.words(), wait.start, Vec::new()); // since when the page shows the same. A shadow root tells nothing of its changes
        loop {
            self.alive()?;
            let look = Instant::now();
            let every = match self.tree() {
                Err(Stop::Lost(_) | Stop::Dialog) => Vec::new(),
                Err(Stop::Fail(_)) if self.sid().is_ok() => Vec::new(), // a script computes: perhaps what this waits for
                every => every?,
            };
            let names = self.names(&every, &words);
            if every.is_empty() || names != shown {
                (fresh, shown) = (Instant::now(), names.clone());
            }
            if let Some(end) = wait.end(&self.old, &names, !every.is_empty() && self.whole.get()).filter(|_| !names.is_empty()) {
                let again = end.is_ok() && wait.looks_again();
                if again {
                    self.calm();
                }
                if again || self.acted.is_some() {
                    self.settle()?; // that can be the old page
                    continue;
                }
                self.say(&end?);
                self.turned = false; // the page has what the caller wants to see
                return Ok(());
            }
            if self.has_dialog() {
                return Err(Stop::Dialog);
            }
            let over = wait.is_over();
            let (chrome, sid) = (self.chrome()?, self.sid()?);
            let still = !over && wait.is_short() && {
                let (state, acted) = (chrome.state(), self.page().and_then(|page| page.acted).unwrap_or(wait.start));
                let asks = state.asked_since(&sid, acted).map(|since| since + seconds(ASKS));
                let since = state.last_change(&sid).max(asks).unwrap_or(wait.start).max(fresh);
                since.elapsed().as_secs_f64() > STILL
                    && state.links.get(&*sid).is_some_and(|link| link.next_page.is_none())
                    && !every.iter().any(|c| c.kind == "ProgressBar")
            };
            if over || replace(&mut was_still, still) && still {
                // twice, because an answer that has just come shows a moment later
                self.say("The window shows now:");
                self.list(&[String::new()], 3.0)?;
                return Err(wait.failed(&self.old, &names));
            }
            self.pause(look)?;
            self.follow_tabs()?;
        }
    }
}
