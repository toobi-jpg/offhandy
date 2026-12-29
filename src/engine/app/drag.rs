//! --drag in a window of an app, as the messages of a mouse. The mouse of the user stays where it is.
//!
//! A program can answer them with a drag and drop of Windows, as for a file. That drops at the cursor of the user as soon as their mouse moves over a
//! window of the same program (measured in Windows 11). So what programs carry that way is refused before the press, and all the rest gets Esc
//! at the moment in which such a drag begins.

use super::context::MOUSE_ORDER;
use super::desk::{class, exists, is_busy, pid_of, queue_of};
use super::input::QUIET;
use super::place::{as_counted_by, middle, part_at, window_at};
use super::uia::{uia, Control};
use super::{fail, picture::Picture, seconds, App};
use crate::engine::run::Stop;
use crate::engine::win;
use std::iter::successors;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The window of Windows that has the mouse during a drag and drop.
const CARRIER: &str = "CLIPBRDWNDCLASS";

/// What programs carry with a drag and drop of Windows: rows, files and chosen text.
const CARRIED: [&str; 5] = ["ListItem", "TreeItem", "DataItem", "Edit", "Document"];

/// What takes a click. A drag that is broken off goes back to where it began, and there it would be one.
const CLICKED: [&str; 6] = ["Button", "SplitButton", "CheckBox", "RadioButton", "Hyperlink", "MenuItem"];

/// So many moves make a way: a program must see it, and not only its end.
const MOVES: i32 = 16;

const RISK: &str =
    "Rows, files and texts can start a drag and drop of Windows, which could drop at the cursor of the user, so nothing was dragged";
const INSTEAD: &str =
    "Choose the rows (--set ROW on for each), then use Cut and Paste in their menu (--right), or the real mouse (offhandy hands)";

/// The window that has the mouse in the program of this one, or 0.
pub fn captor(window: isize) -> isize {
    queue_of(window).hwndCapture as isize
}

fn carries(window: isize) -> bool {
    class(captor(window)) == CARRIER
}

/// The cursor of the user when it is over the program of one of these windows: only there their mouse gets into the drag. A window and a part of it
/// can belong to two programs, as in a store app.
pub fn cursor_over(windows: [isize; 2]) -> Option<[i32; 2]> {
    let mut at = POINT { x: 0, y: 0 };
    let there = unsafe { GetCursorPos(&mut at) != 0 && windows.map(pid_of).contains(&pid_of(WindowFromPoint(at) as isize)) };
    there.then_some([at.x, at.y])
}

/// Whether the user has come to the program since their mouse was there, or was not over it.
fn user_comes(windows: [isize; 2], cursor: Option<[i32; 2]>) -> bool {
    is_busy(windows[0]) || cursor_over(windows).is_some_and(|now| Some(now) != cursor)
}

/// What the mouse lights up can come slowly.
const LIT: Duration = Duration::from_millis(150);

/// What a window shows of a drag.
enum Shown {
    There,
    Elsewhere,
    /// Another window has opened, or one has closed.
    Windows,
    Nothing,
}

/// One end of the way.
struct End {
    what: String,
    window: isize,
    spot: [i32; 2],
    control: Option<Control>,
}

impl App<'_, '_> {
    pub fn drag(&mut self, from: &str, to: &str) -> Result<(), Stop> {
        let (to, from) = (self.end(to)?, self.end(from)?); // the end can come late, and the beginning must be right at the press
        let window = from.window;
        if to.window != window {
            return fail("FAILED: the two places are in different windows, so nothing was dragged");
        }
        self.free(window)?;
        let Some(target) = window_at(window, from.spot) else {
            return fail(format!(
                "FAILED: the window takes no mouse at {} now, for example because a dialog of it is open, so nothing was dragged",
                from.what
            ));
        };
        if part_at(target, from.spot).is_some_and(|part| part != HTCLIENT) {
            return fail(format!(
                "FAILED: at {} is the frame, the title or a scroll bar of the window, which take only the real mouse (offhandy hands), so nothing was dragged",
                from.what
            ));
        }
        let (mut cursor, mut since) = (None, Instant::now());
        let rests = self.until(5.0, 0.01, |_| {
            let now = cursor_over([window, target]);
            if now != cursor {
                (cursor, since) = (now, Instant::now());
            }
            Ok(now.is_none() || since.elapsed() > seconds(0.3))
        })?;
        if !rests {
            return fail("FAILED: the user moves the mouse over this program, which would get into the drag, so nothing was dragged; try again when it is elsewhere");
        }
        self.can_drag(&from, target)?;
        let calm = self.picture_of(window)?;
        let mut restless = None;
        self.until(0.25, 0.04, |app| {
            restless = app.picture_of(window)?.changes(&calm);
            Ok(restless.is_some())
        })?;
        // before the mouse comes there, because that can change how a place looks
        for end in [&to, &from] {
            self.still_there(end)?;
        }
        // What the mouse lights up is no effect of the drag, neither where it begins nor where it ends.
        let mut before = Vec::new();
        for end in [&to, &from] {
            self.post(target, WM_MOUSEMOVE, 0, as_counted_by(target, end.spot)[1])?;
            sleep(LIT);
            before.push(self.picture_of(window)?);
        }
        let windows = self.windows()?;
        self.mark(QUIET);
        self.still_free(window)?;
        if user_comes([window, target], cursor) || !before[0].is_at(win::rect(window)) || window_at(window, from.spot) != Some(target) {
            return fail("FAILED: the user has come to this program, or the window has moved or changed, so nothing was dragged; --look and try again");
        }
        self.pull(window, target, from.spot, to.spot, cursor)?;
        let near = self.taken(window, &before, &windows, to.spot);
        if carries(target) {
            self.not_carried(target)?; // one that comes late
        }
        let why = match near? {
            Shown::There if restless.is_some_and(|part| calm.near(part, to.spot)) => {
                "the window changes there by itself, so it is not known whether it took the drag"
            }
            Shown::There => {
                self.settle()?;
                self.run.say(&format!(
                    "dragged {} to {}; the window looks different there now{}",
                    from.what,
                    to.what,
                    if restless.is_some() { ", but it also changes by itself, so --look" } else { "" }
                ));
                return Ok(());
            }
            Shown::Elsewhere => {
                "the window looks different now, but not at the end of the way, so the drag can be half done or not taken at all"
            }
            Shown::Windows => "a window of the program has opened or closed since then, so it is not known whether it took the drag",
            Shown::Nothing => "the window looks the same as before. A program that ignores it needs the real mouse (offhandy hands)",
        };
        fail(format!("FAILED: the drag from {} to {} was sent, but {why}; --look before you repeat it", from.what, to.what))
    }

    /// What the window shows after the drag that it has not shown before, with the mouse alone at either end of the way.
    fn taken(&mut self, window: isize, before: &[Picture], windows: &[isize], end: [i32; 2]) -> Result<Shown, Stop> {
        sleep(LIT);
        let mut shown = Shown::Nothing;
        self.until(1.0, 0.05, |app| {
            if !exists(window) || app.windows()? != windows {
                shown = Shown::Windows;
                return Ok(true);
            }
            let now = app.picture_of(window)?;
            let changes: Option<Vec<_>> = before.iter().map(|old| now.changes(old)).collect();
            shown = match changes {
                None => Shown::Nothing,
                Some(parts) if parts.iter().all(|part| before[0].near(*part, end)) => Shown::There,
                Some(_) => Shown::Elsewhere,
            };
            Ok(matches!(shown, Shown::There))
        })?;
        Ok(shown)
    }

    fn end(&mut self, name: &str) -> Result<End, Stop> {
        if let Some((window, spot)) = self.picture_place(name)? {
            self.run.targets.push(("Place", String::new()));
            return Ok(End { what: name.trim().into(), window, spot, control: None });
        }
        let c = self.find(name, &|c| c.enabled() && c.rect().is_some(), MOUSE_ORDER, 5.0)?;
        let Some(rect) = c.rect().filter(|_| !c.offscreen()) else {
            return fail(format!("FAILED: {} is not in sight in its window, so nothing was dragged", c.line(120)));
        };
        Ok(End { what: c.line(120), window: c.window, spot: middle(rect), control: Some(c) })
    }

    /// Fails when an end of the way is not any more where it was found: the step has waited since then.
    fn still_there(&mut self, end: &End) -> Result<(), Stop> {
        let now = match &end.control {
            Some(c) => c.fresh()?.rect().map(middle),
            None => self.picture_place(&end.what)?.map(|(_, spot)| spot),
        };
        if now == Some(end.spot) {
            return Ok(());
        }
        fail(format!("FAILED: {} has moved since the step has found it, so nothing was dragged; --look and try again", end.what))
    }

    /// Refuses what a program can carry with a drag and drop of Windows, and what does not take the messages for sure.
    fn can_drag(&mut self, from: &End, target: isize) -> Result<(), Stop> {
        let what = &from.what;
        let above = |window: &isize| Some(unsafe { GetAncestor(*window as HWND, GA_PARENT) } as isize).filter(|up| *up != 0);
        if successors(Some(target), above).any(|window| class(window).starts_with("Chrome_")) {
            return fail(format!("FAILED: what is made with Chromium can begin a drag and drop of Windows at any moment after the press, and that could drop at the cursor of the user, so nothing was dragged. {what} needs the real mouse (offhandy hands)"));
        }
        if class(target).starts_with("HwndWrapper[") {
            return fail(format!(
                "FAILED: {what} is in a WPF app, which takes a drag only from the real mouse (offhandy hands), so nothing was dragged"
            ));
        }
        // the edges of an entry in a classic tree are those of its text, and beside that it can be dragged too
        if class(target).to_lowercase().contains("systreeview32") {
            return fail(format!("FAILED: at {what} is a tree. {RISK}. {INSTEAD}"));
        }
        if from.control.as_ref().is_some_and(Control::ranged) {
            return fail(format!("FAILED: {what} is a value, so nothing was dragged; --set moves it"));
        }
        // also what has no name: a text field and a row need not have one
        let uia = uia()?;
        let every = self.each_root(false, |root| uia.everything(root))?;
        if self.s.missed {
            return fail(format!("FAILED: the window does not say what is at {what}, so nothing was dragged; try again"));
        }
        let [x, y] = from.spot;
        let holds = |c: &Control| {
            let there = |[left, top, right, bottom]: [i32; 4]| (left..right).contains(&x) && (top..bottom).contains(&y);
            // a list can say of a row that it has scrolled away where it would stand now, under another control
            let in_list = |own: isize| own == target || unsafe { IsChild(own as HWND, target as HWND) } != 0;
            c.window == from.window
                && !c.offscreen()
                && c.rect().is_some_and(there)
                && self.classic(c).ok().flatten().is_none_or(|(own, _)| in_list(own))
        };
        let carried = |c: &Control| c.is_row() || CARRIED.contains(&c.kind);
        let named = from.control.as_ref().and_then(|c| c.row().or(Some(c.clone())));
        let here: Vec<Control> = named.into_iter().chain(every.into_iter().filter(holds)).collect();
        if let Some(c) = here.iter().find(|c| carried(c)) {
            return fail(format!("FAILED: at {what} is {}. {RISK}. {INSTEAD}", c.line(120)));
        }
        if let Some(c) = here.iter().find(|c| CLICKED.contains(&c.kind)) {
            return fail(format!(
                "FAILED: at {what} is {}. A drag that is broken off there would click it, so nothing was dragged. It needs the real mouse (offhandy hands)",
                c.line(120)
            ));
        }
        Ok(())
    }

    /// Presses, goes the way and lets go. The button goes up in any case. When something stops the way, it goes up where it went down: so most
    /// programs put back what they have moved.
    fn pull(&mut self, window: isize, target: isize, from: [i32; 2], to: [i32; 2], cursor: Option<[i32; 2]>) -> Result<(), Stop> {
        let hears = || Some(captor(target)).filter(|w| *w != 0).unwrap_or(target);
        self.s.sent = true;
        self.post(target, WM_LBUTTONDOWN, 1, as_counted_by(target, from)[1])?;
        let go = |app: &mut Self, n: i32| {
            app.not_carried(target)?;
            if user_comes([window, target], cursor) {
                return fail("FAILED: the user has come to this program, so the drag was ended where it began; look before you repeat");
            }
            let at = [0, 1].map(|i| from[i] + (to[i] - from[i]) * n.min(MOVES) / MOVES);
            app.post(hears(), WM_MOUSEMOVE, 1, as_counted_by(hears(), at)[1])
        };
        // at the end the mouse stands still for a moment, as that of a hand does
        let mut way = (1..=MOVES + 2).try_for_each(|n| go(self, n)).and_then(|()| self.not_carried(target));
        let end = if way.is_ok() { to } else { from };
        if way.is_err() && exists(target) {
            let _ = self.post(hears(), WM_MOUSEMOVE, 1, as_counted_by(hears(), end)[1]); // the button goes up without it too
            way = self.not_carried(target).and(way); // that move can begin a drag and drop too, and the release would drop it
        }
        // the window that was pressed can have gone, and another one has its place
        let up = match if exists(target) { Some(hears()) } else { window_at(window, end) } {
            Some(hears) => self.post(hears, WM_LBUTTONUP, 0, as_counted_by(hears, end)[1]),
            None => Ok(()),
        };
        way.and(up)
    }

    /// Waits until the program has worked through the last message. When it has begun a drag and drop of Windows by that, Esc ends it at once, and
    /// the step fails.
    fn not_carried(&mut self, target: isize) -> Result<(), Stop> {
        for _ in 0..2 {
            // A sent message comes before the posted ones, but only when the program is done with the one that it has taken.
            sleep(seconds(0.005));
            self.send(target, WM_NULL, 0, 0)?;
        }
        if !carries(target) {
            return Ok(());
        }
        self.post(captor(target), WM_KEYDOWN, 27, 0x0001_0001)?;
        let ended = self.until(2.0, 0.005, |_| Ok(!carries(target)))?;
        let now = if ended { "it got Esc and has ended" } else { "it got Esc, but it has not ended" };
        fail(format!(
            "FAILED: the program has begun a drag and drop of Windows, which could drop at the cursor of the user, so {now}; --look whether anything was dropped. {INSTEAD}"
        ))
    }
}
