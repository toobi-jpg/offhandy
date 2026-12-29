//! --close for the window of an app, and the keys alt+f4: it hears what a click on its X tells it. Its program is never ended, and what it asks
//! then is for the next step.

use super::browsers::BROWSERS;
use super::desk::{answers, app_pid, class, exists, is_chrome, is_desktop, minimized, owner, pid_of, program, sleeps, title, windows};
use super::input::QUIET;
use super::list::lines_of;
use super::menu::program_windows;
use super::steps::in_use;
use super::uia::{uia, Control};
use super::{fail, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{norm, quote};
use crate::engine::watch;
use crate::refuse;
use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, STILL_ACTIVE};
use windows_sys::Win32::System::Threading::GetExitCodeProcess;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongW, IsWindowVisible, GWL_STYLE, SC_CLOSE, WM_SYSCOMMAND, WS_MINIMIZEBOX};

/// The seconds in which a window closes or asks something.
const CLOSES: f64 = 5.0;

/// The seconds in which a program ends after its last window.
const ENDS: f64 = 1.0;

/// The browsers beside those of `BROWSERS`. Each closes with all tabs of the user, and most do not ask.
pub const OTHER_BROWSERS: [&str; 11] =
    ["arc", "chromium", "floorp", "firefox", "librewolf", "opera", "thorium", "tor", "vivaldi", "waterfox", "zen"];

pub fn visible(window: isize) -> bool {
    exists(window) && unsafe { IsWindowVisible(window as HWND) } != 0
}

/// Whether Windows hides the window: one of an app from the Store that has closed, or that stands on another virtual desktop.
fn hidden(window: isize) -> bool {
    sleeps(window) && !minimized(window)
}

fn is_button(line: &str) -> bool {
    line.starts_with("Button ")
}

/// Whether it can be a question of its program, and no other window to work in: a dialog of Windows cannot be minimized.
fn is_question(window: isize) -> bool {
    !title(window).is_empty() && unsafe { GetWindowLongW(window as HWND, GWL_STYLE) } as u32 & WS_MINIMIZEBOX == 0
}

/// Whether a title is this name, or has it as a whole part: "Notes" is one of "Notes - File Explorer", but not of "Notes (old) - Mail".
pub fn is_named(title: &str, name: &str) -> bool {
    let marks = ['*', '•', '●', ' '];
    let title = norm(title).replace(" – ", " - ").replace(" — ", " - ");
    title == name || title.split(" - ").any(|part| part.trim_matches(marks) == name)
}

impl App<'_, '_> {
    pub fn close_window(&mut self) -> Result<(), Stop> {
        self.close_menus();
        self.windows()?;
        let window = self.only_window("closed")?;
        let Some(window) = window else {
            self.run.say(&format!("note: the window {} is closed already", quote(&self.s.window, 90)));
            return Ok(());
        };
        let name = quote(&title(window), 200);
        if self.s.there {
            return fail(format!("FAILED: {name} was open before this run, so it can be the user's own and was not closed. When it is for this job, close it in a run without --start: offhandy {name} --close"));
        }
        if let Some(said) = &self.s.by_file {
            return fail(format!(
                "FAILED: no window and no program is called {}, only the file of {} has that name, so {name} was not closed: it can be another window than the one you mean. When it is the right one, take its whole title as WINDOW",
                quote(said, 90),
                self.s.window
            ));
        }
        let (wanted, first) = (norm(&self.s.window), self.s.kept.iter().find(|(kept, _)| *kept == window).map_or("", |(_, first)| first));
        // OBS is obs64.exe
        let program = norm(&program(window));
        let by_title = norm(first).contains(&wanted)
            && wanted != program
            && wanted != program.trim_end_matches(|c: char| c.is_ascii_digit() || ".-_ ".contains(c));
        if by_title && !is_named(first, &wanted) && !is_named(&title(window), &wanted) {
            return fail(format!(
                "FAILED: {} is only a part of the title {name}, which can be another window than the one you mean, so it was not closed; take the whole title as WINDOW",
                quote(&self.s.window, 90)
            ));
        }
        if !answers(window) {
            return fail(format!("FAILED: {name} does not answer, so it was not closed; the program hangs or is busy"));
        }
        self.hold(vec![app_pid(window)])?;
        if !in_use(window) {
            // a click on its X does nothing now
            let dialog = self.windows()?.into_iter().find(|w| *w != window && owner(*w) == owner(window) && in_use(*w));
            let mut there = self.controls(true)?;
            there.retain(|c| Some(c.window) == dialog && !c.of_frame());
            let lines = lines_of(&there, 120).into_iter().map(|(line, _)| line).collect();
            return self.asks(&name, dialog, lines, "was not closed, because it waits for an answer");
        }
        let before: HashMap<String, usize> = self.lines()?.into_iter().collect();
        let (pid, others, small) = (pid_of(window), program_windows(window), minimized(window));
        let (process, unsaved) = (refuse::process(pid), self.unsaved());
        self.free(window)?;
        self.mark(QUIET);
        self.s.sent = true;
        let _acts = watch::acts(window); // what it asks must not take the front
        self.post(window, WM_SYSCOMMAND, SC_CLOSE as usize, 0)?;
        let (start, mut dialog, mut new) = (Instant::now(), None, Vec::new());
        let closed = self.until(CLOSES, 0.03, |app| {
            if !visible(window) || hidden(window) {
                return Ok(true);
            }
            dialog = program_windows(window).into_iter().find(|w| !others.contains(w) && !title(*w).is_empty());
            // a page or an app from the Store can ask in the window itself, and one that saves first only shows that
            let early = start.elapsed() < seconds(if dialog.is_some() { 0.1 } else { 0.5 });
            if early || app.last_change().is_some_and(|t| t.elapsed() < seconds(0.2)) || !answers(window) {
                return Ok(false);
            }
            let now = app.lines()?;
            new = now.into_iter().filter(|(line, n)| before.get(line).is_none_or(|old| n > old)).map(|(line, _)| line).collect();
            Ok(new.iter().any(|line| is_button(line)))
        })?;
        if !visible(window) || hidden(window) {
            let runs = || {
                let mut code = 0;
                let told = process.as_ref().is_some_and(|process| unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } != 0);
                told && code == STILL_ACTIVE as u32 && others.iter().all(|w| *w == window || !visible(*w))
            };
            // the frame of an app from the Store belongs to a program that goes on
            let mut asks = None;
            let ends = class(window) == "ApplicationFrameWindow"
                || self.until(ENDS, 0.02, |_| {
                    asks = windows(&[]).into_iter().find(|w| pid_of(*w) == pid && !others.contains(w) && is_question(*w));
                    Ok(asks.is_some() || !runs())
                })?;
            if let Some(dialog) = asks {
                let uia = uia()?;
                let there: Vec<Control> = uia.everything(&uia.window(dialog)?)?.into_iter().map(|e| Control::new(e, dialog)).collect();
                let there: Vec<Control> = there.into_iter().filter(|c| !c.of_frame()).collect();
                let lines = lines_of(&there, 120).into_iter().map(|(line, _)| line).collect();
                return self.asks(
                    &name,
                    asks,
                    lines,
                    "has closed, but its program asks something, and that is the WINDOW of the next run now,",
                );
            }
            let mut rest = String::new();
            if !ends {
                rest += ". Its program still runs without a window, as one with an icon beside the clock does";
            }
            if unsaved {
                rest += ". Its title had the mark for changes that are not saved, and it did not ask about them";
            }
            self.run.say(&format!("closed {name}{rest}"));
            return Ok(());
        }
        if closed || dialog.is_some() {
            return self.asks(&name, dialog, new, "is still open, because it asks something");
        }
        fail(format!(
            "FAILED: {name} is still open {CLOSES} s after it was told to close{}. Its program was not ended",
            match () {
                () if !answers(window) => ": it does not answer now",
                () if minimized(window) && !small => ": it has only minimized itself",
                () => ", and it asks nothing that --list can show; --look shows the window",
            }
        ))
    }

    /// The window that --close or --size means, and what the step would do with it. None when it has closed already.
    pub fn only_window(&mut self, done: &str) -> Result<Option<isize>, Stop> {
        let mut open: Vec<isize> = self.s.kept.iter().map(|(window, _)| *window).filter(|window| visible(*window)).collect();
        if !open.is_empty() && open.iter().all(|window| is_desktop(*window)) {
            return fail(format!("FAILED: this is the desktop of the user or their taskbar, so it was not {done}"));
            // it would ask whether to shut down the PC
        }
        open.retain(|window| !is_desktop(*window));
        if open.len() > 1 {
            // an app from the Store stands beside its frame while that is minimized
            open.retain(|window| class(*window) != "Windows.UI.Core.CoreWindow");
        }
        if open.len() > 1 {
            let titles: Vec<String> = open.iter().take(8).map(|window| quote(&title(*window), 200)).collect();
            let more = if open.len() > 8 { format!(" and {} more", open.len() - 8) } else { String::new() };
            return fail(format!(
                "FAILED: {} open windows match {}, so none was {done}: {}{more}; take the whole title of the right one as WINDOW",
                open.len(),
                quote(&self.s.window, 90),
                titles.join(", ")
            ));
        }
        let Some(window) = open.pop() else { return Ok(None) };
        let name = quote(&title(window), 200);
        if hidden(window) {
            return fail(format!("FAILED: Windows does not show {name} now, so nothing was {done}: it has closed already, or it stands on another virtual desktop"));
        }
        if let Some(browser) = BROWSERS
            .iter()
            .find(|browser| self.s.browser.is_none() && is_chrome(window) && program(window).eq_ignore_ascii_case(browser.program))
        {
            return fail(format!(
                "FAILED: {name} is a window of the user's {}, and its tabs can be theirs, so it was not {done}; WINDOW \"{}\" is the one of this session",
                browser.called, browser.window
            ));
        }
        if OTHER_BROWSERS.contains(&&*program(window).to_lowercase()) {
            return fail(format!("FAILED: {name} is a window of the user's browser, and its tabs can be theirs, so it was not {done}"));
        }
        Ok(Some(window))
    }

    /// Fails with the question of a window, and with its buttons for the next step.
    fn asks(&self, name: &str, dialog: Option<isize>, lines: Vec<String>, why: &str) -> Result<(), Stop> {
        let mut place = dialog.map_or(String::new(), |dialog| format!(" in the window {}", quote(&title(dialog), 90)));
        place += if lines.iter().any(|line| is_button(line)) {
            ". Answer it with --click and one of its buttons:"
        } else {
            "; --list or --look shows what it wants"
        };
        let shown: String = lines.iter().filter(|line| !line.starts_with("Window ")).take(25).map(|line| format!("\n  {line}")).collect();
        fail(format!("FAILED: {name} {why}{place}{shown}"))
    }
}

#[cfg(test)]
mod tests {
    use super::is_named;

    #[test]
    fn a_part_of_a_title_is_another_window() {
        for title in ["Report", "report - File Explorer", "*Report - Notepad", "Report — Any app"] {
            assert!(is_named(title, "report"), "{title}");
        }
        for title in ["Report (old)", "Report offer - Mail", "My report - Notepad"] {
            assert!(!is_named(title, "report"), "{title}");
        }
    }
}
