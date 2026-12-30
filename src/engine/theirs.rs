//! The user's own Chrome, Edge or Brave over DevTools, when they have switched on remote debugging there. It needs no focus, so they go on in
//! their own windows. The browser stays theirs: nothing here ends it, and pages that no job has opened are not looked at.

use crate::engine::app::browsers::{Browser, BROWSERS};
use crate::engine::app::desk::owner;
use crate::engine::cdp::{Chrome, Link};
use crate::engine::run::{fail, Engine, Run, Stop, GONE};
use crate::engine::tabs::{time, LASTS};
use crate::engine::{socket, watch, win};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, TryLockError};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::RECT;

/// The time that the user gets to press Allow.
const ASKS: Duration = Duration::from_secs(60);
/// So long after a step a window that opens in the browser can come from it.
const OPENS: Duration = Duration::from_secs(10);
/// So long a window is new: the user cannot have meant it yet.
const NEW: Duration = Duration::from_millis(500);

/// One of these browsers, when a job works in it.
#[derive(Default)]
pub struct Their {
    chrome: Mutex<Option<Arc<Chrome>>>,
    /// Locked while the browser asks the user: it does that for each connection, so there is only one. Then why the last one did not come.
    asks: Mutex<Option<(Instant, String)>>,
    /// Each run that waits for the answer holds it too.
    waits: Arc<()>,
    /// Since when no page of a job is open there.
    unused: Mutex<Option<Instant>>,
}

/// The processes in which the browser asks the user now whether Offhandy may connect. Nobody tells of a question that another program has raised.
static ASKING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

struct Asking(u32);

impl Asking {
    fn new(pid: u32) -> Asking {
        ASKING.lock().unwrap().push(pid);
        Asking(pid)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        ASKING.lock().unwrap().retain(|pid| *pid != self.0);
    }
}

/// Whether the browser of this window asks the user that now. Then no step may press anything there: it could be Allow.
pub fn asks_user(window: isize) -> bool {
    ASKING.lock().unwrap().contains(&win::process_of(window))
}

/// What is known of the windows in a browser of the user.
pub struct Guest {
    /// When a step last did something in a page, by its first tab, and "" for the browser itself.
    acted: Mutex<HashMap<String, Instant>>,
    /// The windows before the last steps, and when they were counted. Not the time of a step: while somebody types, that is always a new one.
    before: Mutex<(Instant, Vec<isize>)>,
    /// The last window of a job that has opened.
    newest: Mutex<Option<(isize, Instant)>>,
    /// Others hold it too while a page of a job opens and its window is not known yet.
    pub comes: Arc<()>,
}

impl Guest {
    pub fn new(pid: u32) -> Guest {
        Guest {
            acted: Mutex::new(HashMap::from([(String::new(), Instant::now())])),
            before: Mutex::new((Instant::now(), win::windows_of(pid))),
            newest: Mutex::default(),
            comes: Arc::default(),
        }
    }

    fn some_come(&self) -> bool {
        Arc::strong_count(&self.comes) > 1
    }

    /// Whether what happens now can come from a step.
    pub fn is_at_work(&self) -> bool {
        self.acted.lock().unwrap().values().any(|at| at.elapsed() < OPENS)
    }

    /// Whether the user, who has been idle for so long, has touched something since the last step in this page.
    fn is_touched(&self, root: &str, idle: Duration) -> bool {
        self.acted.lock().unwrap().get(root).is_none_or(|at| idle < at.elapsed())
    }

    pub fn forget(&self, root: &str) {
        self.acted.lock().unwrap().remove(root);
    }

    pub fn is_newest(&self, window: isize) -> bool {
        self.newest.lock().unwrap().is_some_and(|(newest, at)| newest == window && at.elapsed() < NEW)
    }
}

/// Where a browser takes connections: the port, the path, and its process. None when the user has not switched it on, or the browser does not
/// run. Its file can be an old one, so another program could have the port: that one is left alone.
pub fn door(browser: &Browser, args: &[String]) -> Option<(u16, String, u32)> {
    let folder = browser.folder_in(args);
    let (port, path) = read_door(&fs::read_to_string(folder.join("DevToolsActivePort")).ok()?)?;
    let pid = win::process_of(win::running(&folder));
    (pid != 0 && win::listens(port) == Some(pid)).then_some((port, path, pid))
}

fn read_door(file: &str) -> Option<(u16, String)> {
    let mut lines = file.lines().map(str::trim);
    let (port, path) = (lines.next()?.parse().ok()?, lines.next()?);
    (port != 0 && path.starts_with("/devtools/browser") && path.bytes().all(|b| b.is_ascii_graphic())).then(|| (port, path.into()))
}

/// How the user ends for good that a step has to wait for them in this browser.
pub fn beside(browser: &Browser, args: &[String]) -> String {
    let Browser { window, called, .. } = browser;
    if door(browser, args).is_some() {
        return format!(
            "Remote debugging is on in their {called} now: {window} --open URL opens a window there in which the steps work beside them"
        );
    }
    format!("To end this for good, ask the user whether they want to open {window}://inspect/#remote-debugging in their {called} once and switch on remote debugging. Then {window} --open URL works beside them")
}

impl Engine {
    pub fn their(&self, browser: &Browser) -> &Their {
        &self.theirs[BROWSERS.iter().position(|one| one.window == browser.window).unwrap_or(0)]
    }

    /// Offhandy's own Chrome, or the browser of the user in which a job works.
    pub fn chrome_of(&self, browser: Option<&Browser>) -> Option<Arc<Chrome>> {
        match browser {
            Some(browser) => self.their(browser).chrome(),
            None => self.chrome.lock().unwrap().clone(),
        }
    }

    /// Closes the finished pages in the browsers of the user, and a connection that no job has needed for a while. `now`: the engine has to end, so
    /// all pages close, except one that the user has gone into. Returns whether no connection is left.
    pub fn tidy_theirs(&self, now: bool) -> bool {
        let sessions: Vec<_> = self.sessions.lock().unwrap().values().cloned().collect();
        let mut none = true;
        for browser in &BROWSERS {
            let their = self.their(browser);
            let Some(chrome) = their.chrome() else { continue };
            let (mut left, mut unknown) = (false, self.busy.load(Ordering::SeqCst) > 0);
            for session in &sessions {
                let Ok(mut session) = session.try_lock() else {
                    unknown = true;
                    continue;
                };
                session.turn_to(browser);
                left |= session.close_over(&chrome, now);
                session.turn_to(browser);
            }
            let mut unused = their.unused.lock().unwrap();
            if left {
                *unused = None;
            } else if !unknown && (now || unused.get_or_insert_with(Instant::now).elapsed() > time("SESSION_LASTS", LASTS)) {
                chrome.detach();
                (*unused, *their.chrome.lock().unwrap()) = (None, None);
                continue;
            }
            none = false;
        }
        none
    }
}

impl Their {
    /// The connection, as long as it holds.
    pub fn chrome(&self) -> Option<Arc<Chrome>> {
        let mut slot = self.chrome.lock().unwrap();
        slot.take_if(|chrome| chrome.state().closed);
        slot.clone()
    }

    /// The same, or a new one.
    pub fn connect(&self, run: &Run, browser: &Browser) -> Result<Arc<Chrome>, Stop> {
        let (start, _waits) = (Instant::now(), self.waits.clone());
        let mut asks = loop {
            match self.asks.try_lock() {
                Ok(asks) => break asks,
                Err(TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(TryLockError::WouldBlock) => {}
            }
            run.alive()?;
            sleep(Duration::from_millis(50));
        };
        let mut unused = self.unused.lock().unwrap(); // `tidy_theirs` holds it too while it ends a connection
        if let Some(chrome) = self.chrome() {
            *unused = None;
            return Ok(chrome);
        }
        drop(unused);
        if let Some((_, why)) = asks.as_ref().filter(|(at, _)| *at > start) {
            return fail(why.clone()); // the user has just answered another session
        }
        let chrome = ask(run, browser, &self.waits).inspect_err(|stop| {
            if stop.text() != GONE {
                *asks = Some((Instant::now(), stop.text()));
            }
        })?;
        (*self.chrome.lock().unwrap(), *self.unused.lock().unwrap()) = (Some(chrome.clone()), None);
        run.alive()?; // it can have asked only for another session at the end
        Ok(chrome)
    }
}

/// Asks for a connection. The browser shows the user a question, which only they answer. When the caller has gone, it goes on as long as another
/// session waits for the answer: that one would ask them a second time.
fn ask(run: &Run, browser: &Browser, waits: &Arc<()>) -> Result<Arc<Chrome>, Stop> {
    let Browser { window, called, .. } = browser;
    let Some((port, path, pid)) = door(browser, &run.more) else {
        return fail(format!(
            "FAILED: remote debugging has just gone off in the user's {called}, or it has closed, so nothing was opened; run this again"
        ));
    };
    let (start, mut told, _asking) = (Instant::now(), false, Asking::new(pid));
    let answer = socket::open(port, &path, || {
        if Arc::strong_count(waits) < 3 {
            run.alive()?; // only the browser and this run hold it
        }
        if !std::mem::replace(&mut told, true) {
            run.tell(&format!("the user's {called} asks them now whether to allow remote debugging. Only they may answer: ask them to press Allow there. This waits {} s for it", ASKS.as_secs()));
        }
        if start.elapsed() > ASKS {
            return fail(format!("FAILED: the user has not pressed Allow in their {called} within {} s, so nothing was opened. The question can still stand there, but it does nothing any more: ask them to close it. Run this again when they are at the PC, or use Offhandy's own window: page --open URL", ASKS.as_secs()));
        }
        Ok(())
    })?;
    let broke = |why: &str| Stop::Fail(format!("FAILED: the user's {called} did not take the connection, so nothing was opened: {why}"));
    let (socket, head) = answer.map_err(|e| broke(&e.to_string()))?;
    if socket::is_refused(&head) {
        return fail(format!("REFUSED: the user has not allowed remote debugging in their {called}, so nothing was opened. Do not run {window} --open again unless they ask for it: it would ask them again. Offhandy's own window needs no permission: page --open URL"));
    }
    if !socket::is_open(&head) {
        return Err(broke("it gave another answer than DevTools"));
    }
    let chrome = Chrome::of_user(socket, pid).map_err(|why| broke(&why))?;
    watch::joins(&chrome);
    Ok(chrome)
}

/// Whether a page with this first tab can stand in this window. The user can have moved it into one of theirs. So one that belongs to no job counts
/// too, unless a window of the page is still open.
fn can_hold(windows: &[(isize, Option<String>)], window: isize, root: &str, is_open: impl Fn(isize) -> bool) -> bool {
    match windows.iter().find(|(known, _)| *known == window) {
        Some((_, page)) => page.as_deref().is_none_or(|page| page == root),
        None => !windows.iter().any(|(known, page)| page.as_deref() == Some(root) && is_open(*known)),
    }
}

/// Whether a window has this size in the units of the browser. How many pixels one of them has depends on the screen, but it is the same both ways.
fn has_size(r: RECT, [width, height]: [f64; 2]) -> bool {
    let [across, down] = [(r.right - r.left) as f64 / width, (r.bottom - r.top) as f64 / height];
    (0.9..6.0).contains(&across) && (across - down).abs() < 0.02 * across
}

impl Chrome {
    /// Before a step does something in a browser of the user, in the page with this first tab.
    pub fn acts(&self, root: &str) {
        let Some(guest) = self.guest() else { return };
        guest.acted.lock().unwrap().insert(root.into(), Instant::now());
        watch::steps_beside(); // before the windows are counted again: it asks which ones are new
        let mut before = guest.before.lock().unwrap();
        // not for each letter, and not while a window opens: it would count as one that was there
        if before.0.elapsed() > Duration::from_millis(200) && !guest.some_come() {
            *before = (Instant::now(), win::windows_of(self.pid));
            // Windows can give the number of a closed window to one of the user
            self.windows.lock().unwrap().retain(|(window, _)| win::is_window_of(*window, self.pid));
        }
    }

    /// "Leave site?" takes the keyboard, and here that can be the one of the user. So before the job itself leaves a page, page.js keeps the page and
    /// its frames from asking. `yes` false: it has left, or could not. Then a page that is still there asks again when the user leaves it.
    pub fn leaves(&self, sid: &str, yes: bool) {
        if !self.is_theirs() {
            return;
        }
        let of = |(id, link): (&str, &Link)| link.frames.iter().map(|f| (id.to_string(), f.context)).collect::<Vec<_>>();
        let frames: Vec<_> = self.state().family(sid).into_iter().flat_map(of).collect();
        let code = |context: i64| json!({"expression": format!("offhandy.leaves({yes})"), "contextId": context});
        if !yes {
            frames.into_iter().for_each(|(sid, context)| _ = self.post(&sid, "Runtime.evaluate", code(context)));
            return;
        }
        let calls: Vec<_> = frames.into_iter().map(|(sid, context)| (self.send(&sid, "Runtime.evaluate", code(context)), sid)).collect();
        let end = Instant::now() + Duration::from_secs(1); // a page that hangs asks nothing before it goes on
        calls.into_iter().for_each(|(call, sid)| _ = self.answer(&sid, call, end));
    }

    /// Whether a page of a job stands in this window, or in the one that it belongs to.
    pub fn has(&self, window: isize) -> bool {
        self.windows.lock().unwrap().iter().any(|(known, _)| *known == owner(window))
    }

    /// Whether this window has come since the last steps, and nobody knows yet whether a job has opened it.
    pub fn is_new(&self, window: isize) -> bool {
        let is_new = |guest: &Guest| guest.is_at_work() && !guest.before.lock().unwrap().1.contains(&owner(window));
        self.guest().is_some_and(is_new) && !self.has(window)
    }

    /// Waits until it is known whether a job has opened this window, when it has just come.
    pub fn meet(&self, window: isize) {
        let (Some(guest), start, is_new) = (self.guest(), Instant::now(), self.is_new(window)) else { return };
        // the browser tells of a page before it shows the window
        while is_new && !self.has(window) && start.elapsed() < Duration::from_millis(if guest.some_come() { 1000 } else { 100 }) {
            sleep(Duration::from_millis(2));
        }
    }

    /// The window that has opened for this page, and none when it is a tab in the window of `opener`. The browser has other numbers for its windows
    /// than Windows, so the size tells it, and only when one alone among those that were not there `before` has it.
    pub fn window_for(&self, target: &str, opener: Option<&str>, before: &[isize], lasts: Duration) -> Option<isize> {
        let (guest, end) = (self.guest()?, Instant::now() + lasts);
        let place = |target: &str| self.call("", "Browser.getWindowForTarget", json!({"targetId": target}), 1.0).unwrap_or_default();
        while Instant::now() < end {
            let its = place(target); // there is none for a moment
            if its["windowId"].is_number() {
                if opener.is_some_and(|opener| place(opener)["windowId"] == its["windowId"]) {
                    return None;
                }
                let size = ["width", "height"].map(|side| its["bounds"][side].as_f64().unwrap_or(0.0));
                let mut new = win::windows_of(self.pid);
                new.retain(|window| !before.contains(window) && !self.has(*window) && has_size(win::rect(*window), size));
                if let [window] = new[..] {
                    *guest.newest.lock().unwrap() = Some((window, Instant::now()));
                    self.windows.lock().unwrap().push((window, None));
                    return Some(window);
                }
            }
            sleep(Duration::from_millis(5));
        }
        None
    }

    /// A page of a job has opened this one. When it has a window of its own, that gets its place as in Offhandy's Chrome.
    pub fn place(self: &Arc<Self>, target: &str, opener: &str) {
        let Some(guest) = self.guest() else { return };
        let (chrome, comes, target, opener) = (self.clone(), guest.comes.clone(), target.to_string(), opener.to_string());
        let before = guest.before.lock().unwrap().1.clone();
        spawn(move || {
            if let Some(window) = chrome.window_for(&target, Some(&opener), &before, Duration::from_secs(1)) {
                win::put_beside(window);
            }
            drop(comes);
        });
    }

    /// Whether the user is where the page with this first tab can stand, and has touched something since the last step in it. Then what it opens is
    /// theirs.
    pub fn is_of_user(&self, root: &str) -> bool {
        let front = owner(win::front());
        let is_open = |window| win::is_window_of(window, self.pid);
        front != 0
            && win::process_of(front) == self.pid
            && can_hold(&self.windows.lock().unwrap(), front, root, is_open)
            && self.guest().is_some_and(|guest| guest.is_touched(root, win::idle()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_door_is_a_port_and_a_path() {
        for (file, door) in [
            ("9222\n/devtools/browser/0a1b", Some((9222, "/devtools/browser/0a1b"))),
            ("9222\r\n/devtools/browser\r\n", Some((9222, "/devtools/browser"))),
            ("", None),
            ("9222", None),
            ("0\n/devtools/browser", None),
            ("99999\n/devtools/browser", None),
            ("9222\n/json/version", None),
            ("9222\n/devtools/browser HTTP/1.1", None),
        ] {
            assert_eq!(read_door(file), door.map(|(port, path)| (port, path.to_string())), "{file:?}");
        }
    }

    #[test]
    fn a_step_in_one_page_says_nothing_about_another_one() {
        let guest = Guest::new(0);
        let before = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds)).unwrap();
        guest.acted.lock().unwrap().extend([("a".to_string(), before(5)), ("b".to_string(), before(1))]);
        let touched = |root: &str| guest.is_touched(root, Duration::from_secs(3));
        assert!(touched("a") && !touched("b") && touched("no step yet"));
    }

    #[test]
    fn a_page_can_have_gone_into_a_window_of_the_user() {
        let windows = [(1, Some("a".to_string())), (2, Some("b".to_string())), (3, None)];
        let holds = |window: isize, root: &str, open: &[isize]| can_hold(&windows, window, root, |window| open.contains(&window));
        assert!(holds(1, "a", &[1, 2, 3]) && holds(3, "a", &[1, 2, 3]), "its own, and a small one that nobody has named yet");
        assert!(!holds(2, "a", &[1, 2, 3]) && !holds(9, "a", &[1, 2, 3]), "its window is open elsewhere");
        assert!(holds(9, "a", &[2, 3]) && holds(9, "unknown", &[1, 2, 3]));
    }

    #[test]
    fn a_question_counts_as_long_as_it_stands() {
        let asks = |pid: u32| ASKING.lock().unwrap().contains(&pid);
        let asking = Asking::new(u32::MAX);
        assert!(asks(u32::MAX) && !asks(u32::MAX - 1));
        drop(asking);
        assert!(!asks(u32::MAX));
    }

    #[test]
    fn a_window_is_known_by_its_size_on_any_screen() {
        let window = |w: i32, h: i32| RECT { left: -1900, top: 16, right: w - 1900, bottom: 16 + h };
        assert!(has_size(window(1280, 918), [1280.0, 918.0]) && has_size(window(1601, 1148), [1280.0, 918.0]));
        assert!(!has_size(window(1280, 800), [1280.0, 918.0]) && !has_size(window(160, 28), [1280.0, 918.0]));
        assert!(!has_size(window(1280, 918), [0.0, 0.0]));
    }
}
