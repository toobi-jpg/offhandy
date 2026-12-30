//! Offhandy's own Chrome and the windows of the sessions in it: opening, following new tabs, closing, signing in. The windows in a browser of
//! the user are opened, followed and closed here too, see theirs.rs.

use crate::engine::app::browsers::{self, Browser, Own, BROWSERS};
use crate::engine::app::desk::{exists, in_front, owner};
use crate::engine::args::Where;
use crate::engine::cdp::{self, taken, user_data_dir, Chrome, Fault, State};
use crate::engine::run::{fail, Engine, Run, Session, Stop};
use crate::engine::split;
use crate::engine::text::{norm, quote};
use crate::engine::win::{self, Spot};
use crate::name;
use crate::start::start;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::iter::once;
use std::mem::{replace, swap};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard, Weak};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::GetProcessId;

/// A tab that the engine or a page of the engine opened.
pub struct Tab {
    pub target: String,
    pub sid: Arc<str>,
    pub window: isize,
}

/// The window of a session, and the tabs that its pages have opened.
#[derive(Default)]
pub struct Page {
    /// Its first tab: all that a page of it opens has the same one. See `Target`.
    pub root: String,
    pub tabs: Vec<Tab>,
    /// The tab that --tab went to. None: the newest one that is open is in use.
    chosen: Option<String>,
    pub close_at: Option<Instant>,
    /// The plain drop-down that a click "opened": its document and element. Chrome's own list would lie over other windows.
    pub opened_list: Option<(Arc<str>, i64)>,
    pub picture: Option<Picture>,
    /// When the last action on it began, also one of an earlier run, or when it was opened.
    pub acted: Option<Instant>,
    pub watch: Watch,
    /// Steps have clicked or typed here, so loading another address can lose something. What a run with --every did in a page that it has
    /// opened itself does not count: else each of these runs would leave a window. What the user can have typed does.
    pub used: bool,
}

impl Page {
    /// Whether it stays for the user, also after --done: they have it in front, or have left it for less than `WAITS`.
    fn is_theirs(&self, chrome: &Chrome) -> bool {
        chrome.visits.lock().unwrap().get(&self.root).is_some_and(|at| at.elapsed() < time("SESSION_WAITS", WAITS))
    }

    /// Before the next run. That one can only look, or open another page, so the visit of the user still counts.
    pub fn go_on(&mut self, chrome: &Chrome) {
        self.close_at = None;
        self.used |= chrome.visits.lock().unwrap().contains_key(&self.root);
    }
}

/// The runs with --every that look at a window again and again, as long as they run.
#[derive(Default)]
pub struct Watch(Vec<Weak<()>>);

impl Watch {
    pub fn add(&mut self, run: &Weak<()>) {
        if !self.by(run) {
            self.0.push(run.clone());
        }
    }

    pub fn by(&self, run: &Weak<()>) -> bool {
        self.0.iter().any(|one| one.ptr_eq(run))
    }

    pub fn by_other(&self, run: &Weak<()>) -> bool {
        self.0.iter().any(|one| one.strong_count() > 0 && !one.ptr_eq(run))
    }

    /// Whether runs have looked at it, and all of them have ended.
    pub fn is_over(&self) -> bool {
        !self.0.is_empty() && self.0.iter().all(|one| one.strong_count() == 0)
    }

    /// Whether the window ends with this run. `own`: a run with --every ends only what it has looked at, the rest is other work of the session.
    pub fn ends_with(&self, run: &Weak<()>, own: bool) -> bool {
        !self.by_other(run) && (!own || self.by(run))
    }
}

/// The last --look: its size, the page's pixels for one of its own, and what the page was then.
pub struct Picture {
    pub size: [f64; 2],
    pub scale: f64,
    pub of: View,
    /// The time on the clock of the page right before it was made.
    pub at: Value,
}

/// The document of a page, how far it is scrolled, and its size.
pub type View = (Option<Arc<str>>, [f64; 4]);

/// The time that a finished page stays, so that the next job of the session can go on in it, and the time without a run of the session after
/// which the windows of an app leave the side screen.
pub const CLOSE_AFTER: Duration = Duration::from_secs(45);

/// The time that a download gets when its page should close, and a session that never says --done.
pub const LASTS: Duration = Duration::from_secs(600);

/// The same for a window in which steps have clicked or typed. There the agent can wait for the OK of the user, who can be away, and what was
/// filled in would be lost. Also the time that a page stays after the user has left it: they can have typed there and fetch a code or a file.
const WAITS: Duration = Duration::from_secs(3600);

/// The time that a Chrome without a window gets to end. It is on its way out, and on a busy PC that has taken 36 s.
const CLOSES: Duration = Duration::from_secs(45);

/// Whether somebody still waits for the run: an error when not.
type Alive<'a> = &'a dyn Fn() -> Result<(), Stop>;

/// Only a test can change these times.
pub fn time(setting: &str, usual: Duration) -> Duration {
    name::test_var(setting).and_then(|s| s.to_str()?.parse().ok()).map_or(usual, Duration::from_secs)
}

const PROFILE_IN_USE: &str = "FAILED: another Chrome still uses Offhandy's profile: a window for signing in that is still open, or a page of another copy or an older version of Offhandy. Run this again in a minute; if it stays so, ask the user to close that Chrome";
const SIGNING_IN: &str =
    "FAILED: the window for signing in is still open in Offhandy's Chrome. The user closes it when they are done; run this again after that";
const OF_OTHERS: &str =
    "FAILED: another session still has a page open in this Chrome, or the user has gone into one, and signing in would close it; try again when that session is done, or ask the user to close the page";
const OF_THE_USER: &str =
    "FAILED: the user has tabs of their own open in Offhandy's Chrome, and signing in would close them; ask them first";
const DOWNLOADS: &str = "FAILED: Offhandy's Chrome still downloads a file, and signing in would stop that; try again when it is complete";

fn own() -> Result<Own, Stop> {
    browsers::own().map_err(|why| Stop::Fail(format!("FAILED: {why}")))
}

/// Chrome lets others read this file while it runs, so only who wants it alone gets an error.
fn in_use(profile: &Path) -> bool {
    let alone = File::options().read(true).share_mode(0).open(profile.join("lockfile"));
    matches!(alone, Err(e) if e.raw_os_error() == Some(32))
}

impl Engine {
    /// The running Chrome, or a new one.
    fn chrome(&self, more: &[String], alive: Alive) -> Result<Arc<Chrome>, Stop> {
        let mut slot = self.free_profile(alive)?;
        if let Some(chrome) = &*slot {
            return Ok(chrome.clone());
        }
        let chrome =
            Chrome::start(&own()?, &self.home.join("downloads"), &self.downloads, more).map_err(|e| Stop::Fail(format!("FAILED: {e}")))?;
        *slot = Some(chrome.clone());
        Ok(chrome)
    }

    /// The place for a new Chrome when no other one uses the profile any more, or with the running one. Two Chromes cannot share a
    /// profile: the second one would only open a window in the first one. Between two looks it is not locked: other sessions need it too.
    fn free_profile(&self, alive: Alive) -> Result<MutexGuard<'_, Option<Arc<Chrome>>>, Stop> {
        let start = Instant::now();
        loop {
            let mut slot = self.chrome.lock().unwrap();
            if slot.as_ref().is_some_and(|c| c.state().closed) {
                *slot = None;
            }
            if slot.is_some() || self.profile_is_free(start, &own()?.profile)? {
                return Ok(slot);
            }
            drop(slot);
            alive()?;
            sleep(Duration::from_millis(50));
        }
    }

    /// One look. An error when it is no use to wait on, `start`: since when.
    fn profile_is_free(&self, start: Instant, profile: &Path) -> Result<bool, Stop> {
        if browsers::is_users_profile(profile) {
            return fail(format!(
                "REFUSED: {} belongs to the user's own browser, and Offhandy's Chrome never uses that; set OFFHANDY_HOME to another folder",
                profile.display()
            ));
        }
        let mut sign_in = self.sign_in.lock().unwrap();
        if let Some(process) = sign_in.as_ref().filter(|process| !win::ended(process, 0)) {
            let pid = unsafe { GetProcessId(process.as_raw_handle()) };
            if !win::windows_of(pid).is_empty() || start.elapsed() > CLOSES {
                return fail(SIGNING_IN);
            }
            return Ok(false);
        }
        *sign_in = None;
        if in_use(profile) {
            // an older engine closes its Chrome before it ends: that takes up to 11 s
            let works = !win::windows_of(win::process_of(win::running(profile))).is_empty();
            if start.elapsed() > if works { Duration::from_secs(12) } else { CLOSES } {
                return fail(PROFILE_IN_USE);
            }
            return Ok(false);
        }
        // Brave opens the pages of its last window again, and Chrome and Edge do by a setting or a policy: also the one of a sign-in. For
        // the engine that is a tab of the user, so it would never close it, and never end.
        for saved in [r"Default\Sessions", r"Default\Sessions_Encrypted"] {
            let _ = fs::remove_dir_all(profile.join(saved));
        }
        Ok(true)
    }

    /// Deletes what Chrome has saved and no page has asked for. Not while a Chrome runs, also one of another engine.
    pub fn clear_downloads(&self) {
        if browsers::own().is_ok_and(|own| !in_use(&own.profile)) {
            cdp::clear(&self.home.join("downloads"));
        }
    }

    /// Notes the page that the user has in front. Returns whether they are in a window of this Chrome that no page knows, such as a small one
    /// that a page has opened since the last run.
    pub fn see_user(&self) -> bool {
        let front = owner(win::front());
        if front == 0 || !in_front(front) {
            return false;
        }
        let mut all = once(None).chain(BROWSERS.iter().map(Some)).filter_map(|browser| self.chrome_of(browser));
        let Some(chrome) = all.find(|chrome| chrome.pid == win::process_of(front)) else { return false };
        let known = chrome.windows.lock().unwrap().iter().find(|(window, _)| *window == front).map(|(_, page)| page.clone());
        if known.is_none() && chrome.is_theirs() {
            return false; // a window of their own
        }
        known.flatten().map(|page| chrome.visits.lock().unwrap().insert(page, Instant::now())).is_none()
    }

    /// Closes the pages whose time has come, and Chrome when no page is left and no download runs. Never a tab that the user opened. What a
    /// run with --every looks at has no closing time.
    pub fn tidy(&self) {
        let unknown = self.see_user();
        let sessions: Vec<_> = self.sessions.lock().unwrap().iter().map(|(name, session)| (name.clone(), session.clone())).collect();
        for (name, session) in &sessions {
            let Some(over) = session.try_lock().ok().map(|session| session.over()) else { continue };
            browsers::finish(|of, by, used| of == name && over[usize::from(used)] && !by.by_other(&Weak::new()), Instant::now());
        }
        browsers::close_finished();
        if unknown {
            return; // the page of that window would take it along
        }
        self.tidy_theirs(false);
        let mut slot = self.chrome.lock().unwrap();
        let Some(chrome) = slot.clone() else { return };
        let mut left = 0;
        for (_, session) in sessions {
            let Ok(mut session) = session.try_lock() else { return };
            left += usize::from(session.close_over(&chrome, false));
        }
        let (closed, unused, downloading) = {
            let state = chrome.state();
            (state.closed, state.targets.is_empty(), state.downloading(None))
        };
        if self.busy.load(Ordering::SeqCst) == 0 && left == 0 && (closed || unused && !downloading) {
            if !closed {
                chrome.close();
            }
            *slot = None;
            if !downloading {
                self.clear_downloads(); // else a file can still be on its way to the user's folder
            }
        }
    }

    /// Whether the engine may end: not while the user has tabs of their own in this Chrome, or a page waits for them. `now`: it has to end, so
    /// all pages close.
    pub fn close_all(&self, now: bool) -> bool {
        if now {
            browsers::finish(|_, _, _| true, Instant::now());
        }
        if let Some(chrome) = self.chrome.lock().unwrap().clone().filter(|_| now) {
            for session in self.sessions.lock().unwrap().values() {
                let Ok(mut session) = session.try_lock() else { return false };
                session.close_pages(&chrome, true);
            }
        }
        self.tidy();
        self.tidy_theirs(now) && self.chrome.lock().unwrap().is_none() && browsers::none_left()
    }
}

impl Session {
    /// Leaves only the page that a run with --every looks at again. Returns the others, and where it stood among them.
    pub fn only_watched(&mut self, watch: &Weak<()>) -> (usize, Vec<Page>) {
        let mut others = std::mem::take(&mut self.pages);
        let at = others.iter().position(|page| page.watch.by(watch));
        self.pages.extend(at.map(|at| others.remove(at)));
        (at.unwrap_or(0), others)
    }

    /// Whether nothing has run in it for so long that nobody will say --done any more: for a window in which steps have only looked, and for one
    /// in which they have clicked or typed.
    fn over(&self) -> [bool; 2] {
        [time("SESSION_LASTS", LASTS), time("SESSION_WAITS", WAITS)].map(|lasts| self.last_run.is_some_and(|end| end.elapsed() > lasts))
    }

    /// Exchanges the pages in Offhandy's Chrome with those in this browser of the user. Everything works with `pages`, so a run there does this first,
    /// and once more at its end.
    pub fn turn_to(&mut self, browser: &Browser) {
        let (pages, moved) = self.theirs.entry(browser.window).or_default();
        swap(pages, &mut self.pages);
        swap(moved, &mut self.moved);
    }

    /// The pages in all browsers.
    pub fn all_pages(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().chain(self.theirs.values().flat_map(|(pages, _)| pages))
    }

    /// Closes the finished pages, and those of a session that nobody goes on with. `now`: all of them. Returns whether one is left, without those
    /// that `now` leaves to the user.
    pub fn close_over(&mut self, chrome: &Chrome, now: bool) -> bool {
        let (over, watched) = (self.over(), self.pages.iter().any(|page| page.watch.by_other(&Weak::new())));
        // one that stays gets no closing time, because the next run would take that for a --done
        for page in self.pages.iter_mut().filter(|page| now || over[usize::from(page.used)] && !watched && !page.is_theirs(chrome)) {
            page.close_at.get_or_insert_with(Instant::now);
            if now {
                page.close_at = Some(Instant::now());
            }
        }
        self.close_pages(chrome, false);
        self.pages.iter().any(|page| !now || !page.is_theirs(chrome))
    }

    /// Closes the finished pages of this session, or all of them. One of the user stays, unless all close. One with a download that still runs
    /// stays until it is complete, also when it has closed its window itself: else nobody would hear of the file.
    pub fn close_pages(&mut self, chrome: &Chrome, all: bool) {
        let lasts = time("DOWNLOAD_LASTS", LASTS);
        let used = self.pages.last().filter(|page| page.close_at.is_none()).map(|page| page.root.clone());
        self.pages.retain_mut(|page| {
            let now = Instant::now();
            let open = chrome.state().of(&page.root);
            page.tabs.retain(|tab| open.contains(&tab.target));
            if all {
                page.close_at = Some(page.close_at.map_or(now, |at| at.min(now)));
            }
            let over = page.close_at.filter(|_| all || !page.is_theirs(chrome)).and_then(|at| now.checked_duration_since(at));
            let (loads, gets_name) = {
                let state = chrome.state();
                (!state.closed && state.downloading(Some(&page.root)), state.gets_name(&page.root))
            };
            if over.map_or(loads || !open.is_empty(), |over| loads && over < lasts) || gets_name {
                return true;
            }
            self.news.extend(chrome.stop_downloads(&page.root).iter().map(|name| {
                let minutes = LASTS.as_secs() / 60;
                format!("note: the download of {} was stopped and is not saved: it was not complete {minutes} minutes after the end of its job, or nothing came for a minute", quote(name, 90))
            }));
            self.news.extend(chrome.state().downloaded(&page.root));
            close(chrome, &page.root);
            false
        });
        // The last one is the one in use, so none without a window.
        self.pages.sort_by_cached_key(|page| !chrome.state().of(&page.root).is_empty());
        self.moved |= !all && self.pages.last().is_some_and(|page| used.is_some_and(|used| used != page.root));
    }
}

/// Closes this page and all that it has opened, also what comes in the meantime.
fn close(chrome: &Chrome, root: &str) {
    let mut asked = Vec::new();
    let pages: Vec<String> = {
        let state = chrome.state();
        state.links.keys().filter(|sid| state.top(sid) == **sid && state.root_of(sid) == Some(root)).cloned().collect()
    };
    pages.iter().for_each(|sid| chrome.leaves(sid, true));
    chrome.until(3.0, |state| {
        let open = state.of(root);
        for target in open.iter().filter(|target| !asked.contains(*target)) {
            if let Some((sid, link)) = state.links.iter_mut().find(|(_, link)| link.target == *target) {
                link.leaving = true;
                if link.dialog.take().is_some() {
                    chrome.post(sid, "Page.handleJavaScriptDialog", json!({"accept": true}));
                }
            }
            chrome.post("", "Target.closeTarget", json!({"targetId": target}));
        }
        asked = open;
        asked.is_empty()
    });
    pages.iter().for_each(|sid| chrome.leaves(sid, false));
    if let Some(guest) = chrome.guest() {
        guest.forget(root);
        // the window can still be there, with tabs of the user
        chrome.windows.lock().unwrap().retain(|(_, page)| page.as_deref() != Some(root));
    }
}

impl Run<'_> {
    pub fn page(&self) -> Option<&Page> {
        self.session.pages.last()
    }

    /// The tab in use.
    pub fn tab(&self) -> Option<&Tab> {
        self.tab_of(self.page()?)
    }

    pub fn tab_of<'p>(&self, page: &'p Page) -> Option<&'p Tab> {
        let state = self.chrome.as_ref()?.state();
        let open = |tab: &&Tab| state.links.contains_key(&*tab.sid);
        page.tabs.iter().filter(open).find(|tab| page.chosen.as_ref() == Some(&tab.target)).or_else(|| page.tabs.iter().rev().find(open))
    }

    /// Whether a newer tab lies over the one in use. The user sees that one then, so nothing may point into it.
    pub fn is_behind(&self) -> bool {
        let (Some(tab), Some(page)) = (self.tab(), self.page()) else { return false };
        let newer = page.tabs.iter().rev().take_while(|one| one.target != tab.target);
        newer
            .filter(|one| one.window == tab.window)
            .any(|one| self.chrome.as_ref().is_some_and(|c| c.state().links.contains_key(&*one.sid)))
    }

    /// The DevTools session of the tab in use.
    pub fn sid(&self) -> Result<Arc<str>, Stop> {
        self.tab()
            .map(|tab| tab.sid.clone())
            .ok_or_else(|| Stop::Fail(format!("FAILED: the page has closed; start again with {}--open URL", self.prefix())))
    }

    /// What stands before --open for the browser of this run.
    pub fn prefix(&self) -> String {
        self.theirs.map_or(String::new(), |browser| format!("{} ", browser.window))
    }

    /// The WINDOW that means the page of this run.
    pub fn called(&self) -> &'static str {
        self.theirs.map_or("page", |browser| browser.window)
    }

    fn attach(&self, chrome: &Chrome, target: &str) -> Result<Arc<str>, Stop> {
        let answer = chrome.call("", "Target.attachToTarget", json!({"targetId": target, "flatten": true}), 10.0)?;
        let sid = answer["sessionId"].as_str().unwrap_or("");
        chrome.until(5.0, |s| s.links.get(sid).is_none_or(|link| !link.frames.is_empty()));
        Ok(sid.into())
    }

    /// Waits until a new page has taken what `Chrome::prepare` sends it. On a busy PC its process can need longer than `attach` waits. With an
    /// address that comes before that, the page can stay empty, or its process crashes: Chrome 159 then ends the focus emulation in a document
    /// that is gone.
    fn prepared(&self, chrome: &Chrome, sid: Arc<str>) -> Result<Arc<str>, Stop> {
        let end = Instant::now() + Duration::from_secs(30);
        while !chrome.until(0.25, |s| s.links.get(&*sid).is_none_or(|link| !link.frames.is_empty())) {
            self.alive()?;
            if Instant::now() > end {
                return fail("FAILED: the new page of Chrome did not start within 35 s, because the PC is very busy; run this again");
            }
        }
        Ok(sid)
    }

    fn new_page(&mut self, chrome: &Chrome) -> Result<(), Stop> {
        let room = split::make_room(0, self.place); // it can take a while, so before the others have to wait
        let one = self.engine.opening.lock().unwrap(); // so that the new window is the one of this page
        let comes = chrome.guest().map(|guest| guest.comes.clone());
        let (before, spot) = (win::windows_of(chrome.pid), room.as_ref().map(|room| room.spot));
        let mut params = json!({"url": "about:blank", "newWindow": true, "background": true});
        if let Some(Spot { x, y, w, h, scale }) = spot {
            for (name, value) in [("left", x), ("top", y), ("width", w), ("height", h)] {
                params[name] = json!((value as f64 / scale) as i32);
            }
        }
        let answer = chrome.call("", "Target.createTarget", params, 15.0)?;
        let target = answer["targetId"].as_str().unwrap_or("").to_string();
        self.session.pages.push(Page { root: target.clone(), ..Page::default() }); // so that it gets closed whatever happens now
        let end = Instant::now() + Duration::from_secs(5);
        let window = loop {
            if chrome.is_theirs() {
                break chrome.window_for(&target, None, &before, Duration::from_secs(5)).unwrap_or(0);
                // the user can open one at the same time
            }
            let new = win::windows_of(chrome.pid).into_iter().find(|w| !before.contains(w));
            if new.is_some() || Instant::now() > end {
                break new.unwrap_or(0);
            }
            sleep(Duration::from_millis(1));
        };
        {
            let mut windows = chrome.windows.lock().unwrap(); // the watcher does not touch a window that is in this list
            windows.retain(|(known, _)| *known != window);
            windows.push((window, Some(target.clone())));
            match spot {
                Some(spot) => win::put(window, spot),
                None => win::put_behind(window),
            }
        }
        drop((one, comes));
        let sid = self.attach(chrome, &target).and_then(|sid| self.prepared(chrome, sid)).inspect_err(|_| {
            // else the empty window stays until --done
            self.session.pages.iter_mut().filter(|page| page.root == target).for_each(|page| page.close_at = Some(Instant::now()));
            self.session.close_pages(chrome, false);
        })?;
        if let Some(page) = self.session.pages.last_mut() {
            page.tabs.push(Tab { target, sid, window });
        }
        Ok(())
    }

    /// The window of a tab that the page `root` has opened. `opener` is a tab of the window `around`.
    fn window_of(&self, chrome: &Chrome, root: &str, target: &str, opener: &str, around: isize) -> isize {
        let number = |target: &str| {
            chrome.call("", "Browser.getWindowForTarget", json!({"targetId": target}), 3.0).ok().and_then(|a| a["windowId"].as_i64())
        };
        let own = number(target);
        let end = Instant::now() + Duration::from_secs(1); // the watcher can see it a moment later
        while own.is_some() && own != number(opener) && Instant::now() < end {
            let is_new = |(window, page): &&mut (isize, Option<String>)| page.is_none() && win::is_window_of(*window, chrome.pid);
            if let Some((window, page)) = chrome.windows.lock().unwrap().iter_mut().rev().find(is_new) {
                *page = Some(root.into());
                return *window;
            }
            sleep(Duration::from_millis(5));
        }
        around
    }

    /// A page can open another tab or a small window, for example to allow something, and close it again.
    pub fn follow_tabs(&mut self) -> Result<(), Stop> {
        let Some(page) = self.page() else { return Ok(()) };
        let chrome = self.chrome()?;
        let root = page.root.clone();
        let mut new = chrome.state().of(&root);
        new.retain(|target| !page.tabs.iter().any(|tab| tab.target == *target));
        for target in new {
            let sid = match self.attach(&chrome, &target) {
                Err(Stop::Lost(_)) => continue, // it has closed already, as a tab does that only downloads a file
                sid => sid?,
            };
            let window = self.tab().map_or(0, |tab| self.window_of(&chrome, &root, &target, &tab.target, tab.window));
            if let Some(page) = self.session.pages.last_mut() {
                page.tabs.push(Tab { target, sid: sid.clone(), window });
                page.chosen = None;
            }
            // the event for a page that was complete before `attach` does not come any more, and an empty one waits for its address
            let complete = json!({"expression": "document.readyState == 'complete' && location.href != 'about:blank'"});
            if chrome.call(&sid, "Runtime.evaluate", complete, 0.5).is_ok_and(|answer| answer["result"]["value"] == true) {
                chrome.state().links.entry(sid.to_string()).and_modify(|link| link.loaded = true);
            }
            self.turned = true;
            self.say("note: the page has opened another tab, so the next steps work there until it closes. --tab NAME goes back to the one before");
        }
        Ok(())
    }

    /// --tab: goes to another tab of this job, by its title or its address. The window goes on showing the tab that it shows: to change that,
    /// Chrome would take the front from the user.
    pub fn go_to_tab(&mut self, name: &str) -> Result<(), Stop> {
        self.settle()?; // the step before can have opened it
        self.follow_tabs()?;
        let (chrome, wanted) = (self.chrome()?, norm(name));
        // each one by itself: Chrome would tell of all tabs, also of those of the user
        let mut infos = Vec::new();
        for tab in self.session.pages.iter().flat_map(|page| &page.tabs) {
            match chrome.call("", "Target.getTargetInfo", json!({"targetId": tab.target}), 5.0) {
                Err(Fault::Lost(_)) => {} // it has closed
                answer => infos.push(taken(answer?, "/targetInfo")),
            }
        }
        let all: Vec<[&str; 3]> =
            infos.iter().map(|info| ["targetId", "title", "url"].map(|part| info[part].as_str().unwrap_or(""))).collect();
        let named = |tabs: &[[&str; 3]]| {
            let names: Vec<_> = tabs.iter().map(|[_, title, url]| format!("{} at {}", quote(title, 90), quote(url, 90))).collect();
            names.join(", ")
        };
        let whole: Vec<_> = all.iter().filter(|[_, title, _]| norm(title) == wanted).copied().collect();
        let part = |i: usize| all.iter().filter(|tab| norm(tab[i]).contains(&wanted)).copied().collect();
        let found: Vec<_> = [whole, part(1), part(2)].into_iter().find(|found| !found.is_empty()).unwrap_or_default();
        let name = quote(name, 90);
        let [one] = found[..] else {
            return fail(match found.len() {
                0 => format!("FAILED: no tab of the browser in this job matches {name}. Its tabs are: {}. A tab that the page itself shows is a control: --click it", named(&all)),
                n => format!("FAILED: {n} tabs match {name}: {}", named(&found)),
            });
        };
        if let Some(at) = self.session.pages.iter().position(|page| page.tabs.iter().any(|tab| tab.target == one[0])) {
            let mut page = self.session.pages.remove(at);
            (page.chosen, page.opened_list, page.picture) = (Some(one[0].into()), None, None);
            page.go_on(&chrome);
            self.session.pages.push(page);
        }
        let others: Vec<_> = all.into_iter().filter(|tab| *tab != one).collect();
        let others = if others.is_empty() { String::new() } else { format!(". The other tabs of this job: {}", named(&others)) };
        self.say(&format!("went to the tab {}{others}", named(&[one])));
        self.show_window();
        Ok(())
    }

    pub fn open_page(&mut self, url: &str, fresh: bool, last: bool) -> Result<(), Stop> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return self.wrong("FAILED: --open needs an address that starts with https://");
        }
        let chrome = match self.theirs {
            // it never asks them again by itself
            Some(browser) => self
                .engine
                .their(browser)
                .connect(self, browser)
                .inspect_err(|_| self.ends = Some("the next look would ask the user again"))?,
            None => self.engine.chrome(&self.more, &|| self.alive())?,
        };
        chrome.acts("");
        self.chrome = Some(chrome.clone());
        let before = replace(&mut self.session.moved, false);
        self.session.close_pages(&chrome, false);
        let moved = replace(&mut self.session.moved, before); // the window in use has closed in this run, and the other one can hold other work
                                                              // a run in the background does not load its page over a form that nobody has finished
        let beside = !fresh && self.lines.is_some() && self.page().is_some_and(|page| page.used && !page.watch.by(&self.watch));
        let mut free = None;
        if beside {
            self.tell(&format!("note: this session has clicked or typed in its page, so this run with --every works in another window. \"{}\" still means the first one{}", self.called(), if self.theirs.is_some() { "" } else { ", and the title of the other one names that" }));
            self.beside = self.page().map(|page| page.root.clone());
            // from an earlier run like this one
            let visits = chrome.visits.lock().unwrap();
            free = self.session.pages.iter().position(|page| page.watch.is_over() && !page.used && !visits.contains_key(&page.root));
        }
        if let Some(at) = free {
            let page = self.session.pages.remove(at);
            self.session.pages.push(page);
        }
        let watched = !beside && self.page().is_some_and(|page| page.watch.by_other(&self.watch));
        if watched {
            self.say(&format!("note: a run with --every looks at the page of this session again and again, so this one gets a window of its own, and \"{}\" means that now", self.called()));
        }
        let new = fresh || moved || watched || beside && free.is_none() || self.tab().is_none();
        if new {
            self.new_page(&chrome)?;
        } else if let Some(page) = self.session.pages.last_mut() {
            page.close_at = None;
        }
        self.show_window();
        if !self.load(&chrome, url, "Page.navigate", json!({"url": url}))? {
            let text = "this address is a file, so it downloads, and the window shows what it showed before";
            if !last {
                return self.wrong(&format!("FAILED: {text}; the steps after it were not done"));
            }
            self.say(&format!("note: {text}"));
            return Ok(());
        }
        if let Some(page) = self.session.pages.last_mut() {
            page.used = false;
            chrome.visits.lock().unwrap().remove(&page.root);
        }
        let text = match (new, self.theirs) {
            (true, None) => "a new Chrome window".into(),
            (true, Some(browser)) => {
                format!("a new window of the user's {}, and they can go on in their own windows of it", browser.called)
            }
            (false, None) => "the same window".into(),
            (false, Some(browser)) => format!("the same window of the user's {}", browser.called),
        };
        self.say(&format!("opened {url} in {text}"));
        Ok(())
    }

    /// --back, --forward and --reload
    pub fn go(&mut self, step: &str) -> Result<(), Stop> {
        self.settle()?; // the step before can be on its way to another page
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let end = Instant::now() + Duration::from_secs(1);
        // A new page tells that it is there a moment before Chrome has it in the history: until then "back" would go one page too far.
        let history = loop {
            let shown = self.ask_main(&sid, "location.href");
            match chrome.call(&sid, "Page.getNavigationHistory", json!({}), 5.0) {
                Err(Fault::Lost(_)) if Instant::now() < end => {}
                history => {
                    let history = history?;
                    let at = history["currentIndex"].as_u64().unwrap_or(0) as usize;
                    if shown.is_ok_and(|shown| shown == history["entries"][at]["url"]) || Instant::now() > end {
                        break history;
                    }
                }
            }
            sleep(Duration::from_millis(20));
        };
        let by = match step {
            "back" => -1,
            "forward" => 1,
            _ => 0,
        };
        let at = usize::try_from(history["currentIndex"].as_i64().unwrap_or(0) + by).ok();
        let Some(entry) = at.and_then(|at| history["entries"].get(at)).filter(|entry| entry["url"] != "about:blank") else {
            let what = if by == 0 { "load again".into() } else { format!("go {step} to") };
            return self.wrong(&format!("FAILED: this tab has no page to {what}, so nothing was done"));
        };
        let address = entry["url"].as_str().unwrap_or("");
        let url = quote(address, 200);
        if by != 0 {
            self.load(&chrome, &url, "Page.navigateToHistoryEntry", json!({"entryId": entry["id"]}))?;
            self.say(&format!("went {step} to {url}"));
            return Ok(());
        }
        let shown = chrome.call(&sid, "Page.getFrameTree", json!({}), 5.0)?;
        let id = shown["frameTree"]["frame"]["loaderId"].as_str().unwrap_or("").to_string();
        let by_form = chrome.state().links.get(&*sid).and_then(|link| link.asked.get(&id).copied());
        let loaded = match by_form {
            Some(true) => {
                return self.wrong(
                    "FAILED: this page is the answer to a form, and loading it again would send the form again, so nothing was done",
                )
            }
            Some(false) => self.load(&chrome, &url, "Page.reload", json!({}))?,
            // It has asked before anybody listened, as a new tab does, so it can be the answer to a form too. Its address alone never sends one.
            None => {
                let whole = address.split('#').next().unwrap_or("");
                // the second one goes to a place in the page that is there then
                self.load(&chrome, &url, "Page.navigate", json!({"url": whole}))?
                    && (whole == address || self.load(&chrome, &url, "Page.navigate", json!({"url": address}))?)
            }
        };
        if !loaded {
            return fail(format!("FAILED: {url} is a file now, so the window shows what it showed before"));
        }
        self.say(&format!("loaded {url} again"));
        Ok(())
    }

    /// Loads another page in this tab and answers what the old one asks about that. False: the address is a file, so Chrome downloads it.
    fn load(&mut self, chrome: &Chrome, url: &str, method: &str, params: Value) -> Result<bool, Stop> {
        let sid = self.sid()?;
        let start = Instant::now();
        let old = loop {
            let mut state = chrome.state();
            let Some(link) = state.links.get_mut(&*sid) else { return Err(Stop::Lost("the page has closed".into())) };
            link.leaving = true;
            let old = link.frames.iter().find(|f| f.id == link.target).map(|f| f.document.clone());
            let Some(dialog) = link.dialog.take() else { break old };
            chrome.post(&sid, "Page.handleJavaScriptDialog", json!({"accept": dialog.kind == "beforeunload"}));
            drop(state);
            // The script goes on now and can ask again. When the next page is on its way, nobody can answer that any more, and both hang.
            if !matches!(chrome.call(&sid, "Runtime.evaluate", json!({"expression": "0"}), 2.0), Err(Fault::Dialog)) {
                break old;
            }
            if start.elapsed() > Duration::from_secs(5) {
                chrome.state().links.entry(sid.to_string()).and_modify(|link| link.leaving = false);
                return fail(format!("FAILED: Chrome did not load {url}, because the page asks one question after the other"));
            }
        };
        if let Some(page) = self.session.pages.last_mut() {
            page.acted = Some(Instant::now());
            chrome.acts(&page.root);
        }
        chrome.leaves(&sid, true);
        if let Some(link) = chrome.state().links.get_mut(&*sid) {
            link.opens = params["url"].as_str().map(String::from);
        }
        let result = self.navigate(chrome, &sid, url, (method, params), old);
        chrome.leaves(&sid, false);
        if let Some(link) = chrome.state().links.get_mut(&*sid) {
            link.leaving = false;
            if !matches!(result, Ok(true)) {
                link.opens = None;
            }
        }
        if result? {
            (self.acted, self.opened) = (None, true);
            if let Some(page) = self.session.pages.last_mut() {
                (page.opened_list, page.picture) = (None, None);
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether the page of this address has come. False: Chrome downloads it.
    fn navigate(&self, chrome: &Chrome, sid: &str, url: &str, by: (&str, Value), old: Option<Arc<str>>) -> Result<bool, Stop> {
        let within = |s: &State| s.links.get(sid).map_or(0, |link| link.within);
        let (before, answers, entry) = (within(&chrome.state()), by.0 == "Page.navigate", by.1["entryId"].clone());
        let (call, end) = (chrome.send(sid, by.0, by.1), Instant::now() + Duration::from_secs(15));
        let slow = || Stop::Fail(format!("FAILED: Chrome did not load {url} within 15 s"));
        let has_new = |s: &State| {
            s.links.get(sid).is_none_or(|link| link.frames.iter().any(|f| f.id == link.target && Some(&f.document) != old.as_ref()))
        };
        while !chrome.until(0.25, |s| s.answered(call) || s.links.get(sid).is_none_or(|l| l.dialog.is_some())) && Instant::now() < end {
            self.alive()?;
        }
        let answer = match chrome.answer(sid, call, end) {
            Err(Fault::Slow) => return Err(slow()),
            Err(Fault::Dialog) => Value::Null, // the new page shows it at once
            answer => answer?,
        };
        if answer["isDownload"] == true {
            // Chrome names the download only after this answer. Without it the run would end and say nothing about the file.
            chrome.until(2.0, |s| s.links.get(sid).is_none_or(|link| link.opens.is_none()));
            return Ok(false);
        }
        // After a crash of its process the page is on its way for the second time. After any other error Chrome shows a page of its own.
        let again = || chrome.until(0.5, |s| s.links.get(sid).is_some_and(|link| link.opens.is_none()));
        let error = answer["errorText"].as_str();
        if let Some(error) = error.filter(|error| *error != "net::ERR_ABORTED" || !again()) {
            return fail(format!("FAILED: Chrome did not load {url}: {error}"));
        }
        if answer["loaderId"].is_string() {
            chrome.until(3.0, |s| has_new(s));
        }
        if !answers || error.is_some() {
            // Chrome says at once that it goes, and not where it came to. The old page can change its address too, for example to keep how far it
            // was scrolled.
            let is_there = || match chrome.call(sid, "Page.getNavigationHistory", json!({}), 5.0) {
                Err(Fault::Dialog) => true, // the page asks something about the way that it has gone
                history => {
                    let history = history.unwrap_or_default();
                    history["currentIndex"].as_u64().is_some_and(|at| history["entries"][at as usize]["id"] == entry)
                }
            };
            let mut seen = before;
            while !chrome.until(0.25, |s| has_new(s) || within(s) != seen) || !has_new(&chrome.state()) {
                seen = within(&chrome.state());
                if seen != before && is_there() {
                    break;
                }
                self.alive()?;
                if Instant::now() > end {
                    return Err(slow());
                }
            }
            let shown = match chrome.call(sid, "Page.getFrameTree", json!({}), 5.0) {
                Err(Fault::Dialog) => Value::Null,
                shown => shown?, // the tab can close meanwhile
            };
            if shown["frameTree"]["frame"]["unreachableUrl"].is_string() {
                return fail(format!("FAILED: Chrome did not load {url}"));
            }
        }
        Ok(true)
    }

    /// Ends the pages of this session in all browsers now, or gives them their closing time. `own`: see `Watch::ends_with`.
    pub fn finish(&mut self, now: bool, own: bool) {
        self.theirs.inspect(|here| self.session.turn_to(here)); // back to those in Offhandy's Chrome
        self.finish_in(None, now, own);
        for browser in &BROWSERS {
            self.session.turn_to(browser);
            self.finish_in(Some(browser), now, own);
            self.session.turn_to(browser);
        }
        self.theirs.inspect(|here| self.session.turn_to(here));
    }

    fn finish_in(&mut self, browser: Option<&Browser>, now: bool, own: bool) {
        let Some(chrome) = self.engine.chrome_of(browser) else {
            if let Some(Browser { called, .. }) = browser {
                // the connection has ended, so nobody here can close them
                let tabs: Vec<_> = self.session.pages.drain(..).flat_map(|page| page.tabs).collect();
                if tabs.iter().any(|tab| tab.window == 0 || exists(tab.window)) {
                    self.say(&format!("note: the window of this job in the user's {called} stays open, because the connection to that browser has ended. Ask them to close it"));
                }
            }
            return;
        };
        for page in self.session.pages.iter_mut().filter(|page| page.watch.ends_with(&self.watch, own)) {
            page.close_at = Some(Instant::now() + if now { Duration::ZERO } else { time("CLOSE_AFTER", CLOSE_AFTER) });
            if now {
                chrome.visits.lock().unwrap().remove(&page.root); // --close closes one of the user too
            }
        }
        self.session.close_pages(&chrome, false);
    }

    /// The user signs in themselves, in a normal window of the same profile: some sites refuse a Chrome that a program drives.
    pub fn sign_in(&mut self, url: &str) -> Result<(), Stop> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return fail("FAILED: --sign-in needs an address that starts with https://");
        }
        let unknown = self.engine.see_user();
        let mut slot = self.engine.chrome.lock().unwrap();
        if let Some(chrome) = slot.clone() {
            // Nothing closes before it is clear that all may close.
            if chrome.state().downloading(None) {
                return fail(DOWNLOADS);
            }
            // the other sessions stay locked until all is closed
            let sessions: Vec<_> =
                self.engine.sessions.lock().unwrap().iter().map(|(name, session)| (name.clone(), session.clone())).collect();
            let mut others = Vec::new();
            let visits = chrome.visits.lock().unwrap().clone();
            let over =
                |page: &Page| page.close_at.is_some() && !visits.contains_key(&page.root) && !unknown && !page.watch.by_other(&self.watch);
            for (_, session) in sessions.iter().filter(|(name, _)| *name != self.caller.session) {
                match session.try_lock() {
                    Ok(session) if session.pages.iter().all(over) => others.push(session),
                    Ok(_) => return fail(OF_OTHERS),
                    Err(_) => {} // it is at work, perhaps only in an app
                }
            }
            let of_a_job =
                |root: &str| others.iter().flat_map(|session| &session.pages).chain(&self.session.pages).any(|page| page.root == root);
            let _opening = self.engine.opening.lock().unwrap(); // a page that opens now gets its window first
            let left: Vec<_> = chrome.state().targets.iter().map(|target| target.root.clone()).filter(|root| !of_a_job(root)).collect();
            if !chrome.state().closed && !left.is_empty() {
                let of_one_at_work =
                    chrome.windows.lock().unwrap().iter().any(|(_, page)| page.as_ref().is_some_and(|page| left.contains(page)));
                return fail(if of_one_at_work { OF_OTHERS } else { OF_THE_USER });
            }
            self.session.close_pages(&chrome, true);
            others.iter_mut().for_each(|session| session.close_pages(&chrome, true));
            if !self.session.pages.is_empty() || others.iter().any(|session| !session.pages.is_empty()) {
                return fail(DOWNLOADS); // one has begun in this moment
            }
            chrome.close();
            *slot = None;
        }
        drop(slot);
        let slot = self.engine.free_profile(&|| self.alive())?; // locked until the window is known
        if slot.is_some() {
            return fail(OF_OTHERS); // it has opened one in this moment
        }
        let own = own()?;
        let mut args: Vec<_> = ["--no-first-run", "--no-default-browser-check", "--hide-crash-restore-bubble", "--disable-background-mode"]
            .map(Into::into)
            .into();
        if let Some(Spot { x, y, w, h, scale }) = split::spot(Where::Auto) {
            let dip = |n: i32| (n as f64 / scale) as i32;
            args.push(format!("--window-position={},{}", dip(x), dip(y)).into());
            args.push(format!("--window-size={},{}", dip(w), dip(h)).into());
        }
        args.extend(self.more.iter().map(Into::into));
        args.extend([user_data_dir(&own.profile), "--new-window".into(), url.into()]);
        let (process, _) = start(&own.program, &args, None, &[], Some(win::SHOW_NO_ACTIVATE))
            .map_err(|e| Stop::Fail(format!("FAILED: Chrome did not start: {e}")))?;
        *self.engine.sign_in.lock().unwrap() = Some(process);
        self.say(&format!("opened {url} in a normal window of Offhandy's Chrome. Ask the user to sign in there and to close that window; until then --open does not work"));
        Ok(())
    }
}
