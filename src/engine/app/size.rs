//! --size: another state, size or place for a window. It never becomes the active one, and what it is then is read from Windows.

use super::desk::{self, answers, class, in_front, is_chromium, maximized, minimized, screens, title, topmost, user_is_in};
use super::input::{BUSY, QUIET, REFUSED};
use super::steps::in_use;
use super::{browsers, fail, seconds, App};
use crate::engine::page;
use crate::engine::run::{Run, Stop};
use crate::engine::text::{norm, quote};
use crate::engine::win;
use crate::hands::apps::has_more_rights;
use std::thread::sleep;
use std::time::Instant;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_STYLE, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME};

const WORDS: &str = "FAILED: --size takes maximize, minimize, restore, a size such as 1200x800, a place such as \"at 40,20\", or \"1200x800 at 40,20\", so the window was not changed";

/// The seconds in which a window takes its new state or size.
const TAKES: f64 = 1.0;

/// How much of the title bar must be on a screen, so that the user can take the window there.
const HANDLE: [i32; 2] = [100, 30];

const ABOVE: &str = "always lies above the others and would cover the windows of the user";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wish {
    Maximize,
    Minimize,
    Restore,
    Put { size: Option<[i32; 2]>, at: Option<[i32; 2]> },
}

impl Wish {
    fn of(text: &str) -> Option<Wish> {
        let text = norm(text);
        let pair = |text: &str, sign, least| {
            let (a, b) = text.split_once(sign)?;
            let number = |text: &str| text.trim().parse().ok().filter(|n| (least..=32_000).contains(n)); // Windows counts no further
            Some([number(a)?, number(b)?])
        };
        Some(match text.as_str() {
            "maximize" => Wish::Maximize,
            "minimize" => Wish::Minimize,
            "restore" => Wish::Restore,
            text => match text.split_once("at") {
                None => Wish::Put { size: Some(pair(text, 'x', 1)?), at: None },
                Some(("", at)) => Wish::Put { size: None, at: Some(pair(at, ',', -32_000)?) },
                Some((size, at)) => Wish::Put { size: Some(pair(size, 'x', 1)?), at: Some(pair(at, ',', -32_000)?) },
            },
        })
    }

    fn is_in(self, window: isize) -> bool {
        let r = win::rect(window);
        match self {
            Wish::Maximize => maximized(window) && !minimized(window),
            Wish::Minimize => minimized(window),
            Wish::Restore => !minimized(window) && !maximized(window),
            Wish::Put { size, at } => {
                Wish::Restore.is_in(window)
                    && size.is_none_or(|size| near(size, [r.right - r.left, r.bottom - r.top]))
                    && at.is_none_or(|at| near(at, [r.left, r.top]))
            }
        }
    }
}

/// Whether two pairs of numbers are the same, as far as Windows can do it: it enlarges the window of a program that knows nothing of scaling, and
/// rounds there.
fn near(a: [i32; 2], b: [i32; 2]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2)
}

/// What a window is now, in the words of the step.
fn now(window: isize) -> String {
    let RECT { left, top, right, bottom } = win::rect(window);
    match () {
        () if minimized(window) => "minimized".into(),
        () if maximized(window) => "maximized".into(),
        () => format!("{}x{} at {left},{top}", right - left, bottom - top),
    }
}

pub fn comes_in_front<T>(window: isize) -> Result<T, Stop> {
    fail(format!("FAILED: a browser, an app made like one and an app from the Store take the front when they come up from minimized, so the window was not changed. {} can be maximized or get a size while it is open", quote(&title(window), 200)))
}

/// Fails when the window cannot do it, or the user has it in front. Nothing has changed then.
fn check(window: isize, wish: Wish) -> Result<(), Stop> {
    let name = quote(&title(window), 200);
    if !answers(window) {
        return fail(format!("FAILED: {name} does not answer, so the window was not changed; the program hangs or is busy"));
    }
    if in_front(window) || user_is_in(window) {
        return fail(BUSY);
    }
    if has_more_rights(window) {
        return fail(REFUSED);
    }
    if !in_use(window) {
        return fail(format!(
            "FAILED: {name} waits for an answer in another window of it, so the window was not changed; --list shows the question"
        ));
    }
    let style = unsafe { GetWindowLongW(window as HWND, GWL_STYLE) } as u32;
    let lacks = |bits| style & bits != bits;
    let why = match wish {
        // on its way up from there it takes the front from the user
        _ if (is_chromium(window) || class(window) == "ApplicationFrameWindow") && minimized(window) != (wish == Wish::Minimize) => {
            return comes_in_front(window);
        }
        Wish::Maximize if lacks(WS_MAXIMIZEBOX) => "cannot be maximized",
        Wish::Minimize if lacks(WS_MINIMIZEBOX) => "cannot be minimized",
        Wish::Put { size: Some(_), .. } if lacks(WS_THICKFRAME) => "has a fixed size",
        Wish::Put { .. } if lacks(WS_CAPTION) && lacks(WS_THICKFRAME) => "has no frame that can be moved",
        Wish::Maximize | Wish::Put { .. } if topmost(window) => ABOVE,
        Wish::Restore if topmost(window) && minimized(window) => ABOVE,
        Wish::Put { size, at } => {
            let (stands, screens) = (desk::will_stand(window), screens());
            let in_reach = |[x, y]: [i32; 2], wide: i32| {
                let on =
                    |r: &RECT| (x + wide).min(r.right) - x.max(r.left) >= wide.min(HANDLE[0]) && y >= r.top && y + HANDLE[1] <= r.bottom;
                screens.iter().any(on)
            };
            let (corner, wide) = ([stands.left, stands.top], stands.right - stands.left);
            let [x, y] = at.unwrap_or(corner);
            // without a new place, one that was out of reach before gets no worse
            if in_reach([x, y], size.map_or(wide, |[wide, _]| wide)) || at.is_none() && !in_reach(corner, wide) {
                return Ok(());
            }
            let all: Vec<_> = screens.iter().map(|r| format!("{},{} to {},{}", r.left, r.top, r.right, r.bottom)).collect();
            return fail(format!(
                "FAILED: at {x},{y} nobody could reach the title bar of {name}, so the window was not changed. The screens go from {}",
                all.join(" and from ")
            ));
        }
        _ => return Ok(()),
    };
    fail(format!("FAILED: {name} {why}, so the window was not changed"))
}

/// Changes the window and says what it is then.
fn change(window: isize, wish: Wish) -> Result<String, Stop> {
    let before = now(window);
    let takes = |limit: f64| {
        let start = Instant::now();
        while !wish.is_in(window) && start.elapsed() < seconds(limit) {
            sleep(seconds(0.02));
        }
        wish.is_in(window)
    };
    match wish {
        Wish::Put { size, at } => {
            if !Wish::Restore.is_in(window) {
                desk::normal(window);
            }
            desk::put(window, size, at);
            if !takes(TAKES / 2.0) {
                desk::put(window, size, at); // on a screen with another scaling the program has given itself another size
            }
        }
        _ if wish.is_in(window) && wish != Wish::Restore => {}
        Wish::Maximize => desk::maximize(window),
        Wish::Minimize => desk::minimize(window),
        Wish::Restore if minimized(window) => desk::come_up(window),
        Wish::Restore => desk::normal(window),
    }
    let taken = takes(if wish == Wish::Restore { 0.0 } else { TAKES }); // a window that was maximized before it was minimized is that again
    let (name, after) = (quote(&title(window), 200), now(window));
    match wish {
        _ if taken => Ok(format!("the window {name} is now {after}")),
        Wish::Restore if after != before => Ok(format!("the window {name} is now {after}, as it was before")),
        Wish::Put { .. } if after != before => Ok(format!(
            "the window {name} is now {after}, which is not all that was asked for: its program sets the limits of its size and place"
        )),
        _ => fail(format!("FAILED: the window {name} is still {after}: its program does not take what was asked for")),
    }
}

impl App<'_, '_> {
    pub fn size(&mut self, what: &str) -> Result<(), Stop> {
        let Some(wish) = Wish::of(what) else { return self.run.wrong(WORDS) };
        let Some(window) = self.only_window("changed")? else { return fail("FAILED: the window has closed") };
        check(window, wish)?;
        self.listen(window)?;
        self.mark(QUIET);
        self.s.sent = true;
        desk::before_size(window, &self.run.caller.session, wish != Wish::Minimize);
        let text = browsers::of_job(window, || change(window, wish))?;
        self.run.say(&text);
        Ok(())
    }
}

impl Run<'_> {
    /// The same for the window of a page in Offhandy's own Chrome.
    pub fn size(&mut self, what: &str) -> Result<(), Stop> {
        let Some(wish) = Wish::of(what) else { return self.wrong(WORDS) };
        let Some(window) = self.tab().map(|tab| tab.window) else { return fail("FAILED: the window has closed") };
        check(window, wish)?;
        self.mark(page::QUIET);
        self.sent.set(true);
        desk::note_size(window, &self.caller.session, wish != Wish::Minimize);
        let text = change(window, wish)?;
        self.say(&text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_a_size_a_place_or_both() {
        let put = |size, at| Some(Wish::Put { size, at });
        for (text, wish) in [
            ("Maximize", Some(Wish::Maximize)),
            ("restore", Some(Wish::Restore)),
            ("1200x800", put(Some([1200, 800]), None)),
            ("at -40, 20", put(None, Some([-40, 20]))),
            ("1200 X 800 at 40,20", put(Some([1200, 800]), Some([40, 20]))),
            ("", None),
            ("at", None),
            ("big", None),
            ("1200", None),
            ("0x800", None),
            ("-5x800", None),
            ("1200x800 at 40", None),
            ("1200x800 at 40,99999999999", None),
            ("40,20", None),
        ] {
            assert_eq!(Wish::of(text), wish, "{text}");
        }
    }
}
