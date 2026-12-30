//! The steps in a window of an app: here the way of a step, and --wait. Each action is sent once. A second way follows only when the
//! first one had no effect at all: the control shows none, and the window has reported no change.
//! The others are in the files of steps/. Those of a website are in ../steps.rs.

mod click;
mod fields;
mod find;

pub use find::{Usable, CLICK_ORDER};

use super::desk::{app_pid, bare_dialog, can_come_up, is_chrome, is_desktop, minimized, title, windows};
use super::hold::Hold;
use super::rows::Stood;
use super::uia::uia;
use super::words::{Seen, MARK};
use super::{fail, seconds, worked, App, ACTIONS};
use crate::engine::run::Stop;
use crate::engine::text::{norm, quote};
use crate::engine::wait::{Wait, STILL};
use crate::refuse;
use fields::takes;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

/// Seconds that a step waits until the session that acts in the same program is done.
const HOLD: f64 = 20.0;

/// Whether the window takes input. An app puts it out of use while a dialog of it waits for an answer.
pub fn in_use(window: isize) -> bool {
    unsafe { IsWindowEnabled(window as HWND) != 0 }
}

/// Whether a dialog waits for an answer before this window can be used again.
pub fn behind(window: isize) -> bool {
    !in_use(window) || bare_dialog(window).is_some()
}

impl App<'_, '_> {
    /// One step. When the window replaced the control before anything was sent to it, the step runs once more.
    pub fn step(&mut self, step: &str, v: &[String], limit: f64) -> Result<(), Stop> {
        (self.s.sent, self.s.shown, self.s.menu_told, self.s.entered) = (false, None, false, false);
        self.s.waited = Duration::ZERO;
        (self.s.text, self.s.named) = (None, None);
        self.s.names = matches!(step, "click" | "tap" | "right" | "double");
        self.s.branch = step == "set" && matches!(norm(&v[1]).as_str(), "open" | "closed");
        self.s.looks = matches!(step, "list" | "read" | "look" | "wait" | "gone");
        if let Some(drawn) = &self.s.drawn {
            drawn.again();
        }
        if step != "open" {
            self.own_tab()?;
        }
        if step != "click" {
            self.close_context(); // it lies over the windows of the user
        }
        if ACTIONS.contains(&step) {
            if step != "click" {
                self.close_menus();
                self.run.session.app.context = None;
            }
            let windows = self.windows()?;
            for window in &windows {
                self.unasked(*window)?;
                if is_chrome(*window) && self.address(*window).is_some_and(|address| refuse::has_switch(&address)) {
                    return fail(refuse::SWITCH);
                }
            }
            self.s.site = self.s.site || self.shows_site(&windows); // after the step its window can be closed
            let pids = windows.into_iter().map(app_pid).collect();
            self.hold(pids)?;
            self.run.began = Instant::now(); // what it waited for another session is not its own time
        } else if matches!(step, "wait" | "gone") {
            self.s.hold = None;
        }
        let mut result = self.one(step, v, limit);
        if matches!(result, Err(Stop::Lost(_))) && !self.s.sent {
            self.lists_back();
            sleep(seconds(0.15));
            self.s.text = None;
            result = self.one(step, v, limit);
        }
        if let Err(Stop::Fail(why)) = &mut result {
            let is_down = |w: isize| minimized(w) && can_come_up(w);
            let could_help = ACTIONS.contains(&step) && !matches!(step, "size" | "front") && !why.contains("controls match");
            if could_help && !self.s.sent && self.windows()?.first().is_some_and(|w| is_down(*w)) {
                why.push_str("\nnote: this window is minimized, and some apps show and take less then. --size restore brings it up behind the other windows");
            }
        }
        if result.is_ok() {
            self.s.stood.iter_mut().for_each(Stood::stay);
            if let Some((name, line)) = self.s.named.take() {
                self.keep_place(&name, line);
            }
            // a click that has only shown a menu is a look
            if !self.s.menu_told || step == "right" {
                self.run.worked.extend(worked::step(step, v, &self.run.targets));
            }
        }
        self.lists_back();
        self.run.sent.set(self.s.sent); // for --every
        if let (Ok(()), Some(c)) = (&result, self.s.shown.take()) {
            // new text can move the field, and a page scrolls to the focus
            if let Some((r, false)) = c.fresh().ok().and_then(|c| Some((c.rect()?, c.offscreen()))) {
                self.show_rect(r, false);
            }
        }
        result
    }

    /// The lists that the step has moved go back, the last one first: a list can be there twice.
    fn lists_back(&mut self) {
        self.s.stood.drain(..).rev().for_each(drop);
    }

    /// Keeps the other sessions out of the programs of this run.
    pub fn hold(&mut self, pids: Vec<u32>) -> Result<(), Stop> {
        if self.s.hold.as_ref().is_some_and(|hold| hold.has(&pids)) {
            return Ok(());
        }
        self.s.hold = None;
        self.s.hold = Some(self.turn(pids)?);
        Ok(())
    }

    /// Waits until no other session is there.
    pub fn turn(&mut self, pids: Vec<u32>) -> Result<Hold, Stop> {
        let mut mine = None;
        self.until(HOLD, 0.02, |app| {
            app.run.alive()?;
            mine = Hold::of(pids.clone());
            Ok(mine.is_some())
        })?;
        mine.ok_or_else(|| {
            Stop::Fail(format!(
                "FAILED: another session works in this app, and it was not done after {HOLD} s, so nothing was sent; try again later"
            ))
        })
    }

    fn one(&mut self, step: &str, v: &[String], limit: f64) -> Result<(), Stop> {
        match step {
            "click" => self.click(&v[0], false),
            "tap" => self.click(&v[0], true),
            "right" => self.right(&v[0]),
            "double" => self.double(&v[0]),
            "drag" if self.s.browser.is_none() => self.drag(&v[0], &v[1]),
            "scroll" => self.scroll(v),
            "set" => self.set_value(&v[0], &v[1], true),
            "type" => self.type_step(&v[0], &v[1]),
            "enter" => {
                if let Some(window) = self.windows()?.first() {
                    self.free(*window)?; // before the text, not between the text and the key
                }
                self.set_value(&v[0], &v[1], false)?; // a drop-down list shows the entry only after the key
                if self.s.entered {
                    return Ok(());
                }
                self.press(&v[0], "enter", &|c| takes(c, &v[1])) // and not to a link that has the name of the field
            }
            "key" => self.press(&v[0], &v[1], &|c| {
                c.can_set() || c.can_click() || c.can_type() || unsafe { c.e.CurrentIsKeyboardFocusable() }.is_ok_and(|yes| yes.as_bool())
            }),
            "size" => self.size(&v[0]),
            "front" => match self.windows()?.into_iter().find(|w| !is_desktop(*w)) {
                Some(window) => self.run.front(window),
                None => fail("FAILED: the window has closed"),
            },
            "wait" | "gone" => self.wait_text(&v[0], v.get(1).and_then(|s| s.parse().ok()).unwrap_or(60.0), step == "gone"),
            "list" => self.list(v, limit),
            "read" => self.read(&v[0]),
            "look" => self.look(),
            "open" => self.open(&v[0]),
            "start" => self.start(&v[0]),
            "close" => self.close_window(),
            "new" => fail("FAILED: a session has one window in each browser of the user; use --open"),
            "back" | "forward" | "reload" | "tab" | "save" => fail(format!(
                "FAILED: --{step} works only in Offhandy's own window (page --open URL). In the user's browser --open ADDRESS goes to a page"
            )),
            _ if self.s.browser.is_some() => fail(format!(
                "FAILED: --{step} works on websites only in Offhandy's own window (page --open URL); in the user's browser it needs the real mouse (offhandy hands)"
            )),
            _ => fail(format!("FAILED: --{step} works on websites only; in an app it needs the real mouse (offhandy hands)")),
        }
    }

    // ---------------------------------------------------------------- waiting

    /// Whether the window shows a progress bar.
    fn loading(&mut self) -> Result<bool, Stop> {
        let uia = uia()?;
        let bar = uia.is(UIA_ControlTypePropertyId, UIA_ProgressBarControlTypeId.0)?;
        Ok(self.each_root(true, |root| Ok(uia.first(root, &bar)?.into_iter().collect()))?.iter().any(|c| !c.offscreen()))
    }

    /// `gone`: until none of the texts is there any more. One with a ! stops it then too.
    pub fn wait_text(&mut self, texts: &str, limit: f64, gone: bool) -> Result<(), Stop> {
        let mut wait = Wait::new(texts, limit, gone);
        let words = wait.words();
        let mut seen = Seen::new(gone);
        let (mut there, mut look_at) = (wait.start, wait.start + seconds(1.0));
        loop {
            self.run.alive()?;
            if Instant::now() > look_at {
                look_at = Instant::now() + seconds(1.0);
                if let Some(drawn) = &self.s.drawn {
                    drawn.again();
                }
                match self.own_tab() {
                    Err(Stop::Lost(_)) => continue, // the page is just changing
                    known => known?,
                }
            }
            let open = !self.windows()?.is_empty();
            if open {
                there = Instant::now();
            } else if there.elapsed() > seconds(2.0) {
                let open: Vec<String> =
                    windows(&self.run.own_chrome()).into_iter().map(title).filter(|t| !t.is_empty()).map(|t| quote(&t, 200)).collect();
                return fail(format!("FAILED: the window has closed. Open windows: {}", open.join(", ")));
            }
            let look = Instant::now();
            let mut names = self.names_with(&words)?;
            let mark = if self.add_drawn(&mut names, &words, &mut seen) { MARK } else { "" };
            if let Some(end) = wait.end(&self.run.old, &names, !self.s.no_page && !self.s.missed).filter(|_| open) {
                let again = end.is_ok() && wait.looks_again();
                if again {
                    self.calm();
                }
                if again || self.s.acted.is_some() {
                    self.settle()?; // that can be the old page
                    continue;
                }
                let line = end.map_err(|stop| Stop::Fail(stop.text() + mark))?;
                self.run.say(&(line + mark));
                return Ok(());
            }
            let since = self.last_change().unwrap_or(wait.start).max(wait.start);
            if wait.is_over() || wait.is_short() && since.elapsed().as_secs_f64() > STILL && !self.loading()? {
                self.run.say("The window shows now:");
                self.list(&[String::new()], 3.0)?;
                return Err(wait.failed(&self.run.old, &names));
            }
            sleep((look.elapsed() * 3 / 2).clamp(Duration::from_millis(30), Duration::from_millis(250)));
        }
    }
}
