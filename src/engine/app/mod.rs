//! The steps of a run in the windows of a desktop app, by UI Automation and window messages. Nothing here takes the front window,
//! the keyboard or the mouse from the user, not for a moment: there is no call in this folder that could.

pub mod browsers;
pub mod close;
mod context;
pub mod desk;
mod drag;
mod drawn;
pub mod files;
mod hold;
mod input;
mod keys;
mod list;
mod menu;
mod path;
mod picture;
mod place;
pub mod remembered;
mod rows;
mod scroll;
mod size;
pub mod start;
mod steps;
pub mod uia;
pub mod verbs;
mod words;
pub mod worked;

use crate::engine::args::{Job, Where};
use crate::engine::run::{fail, Run, Stop};
use crate::engine::split::{self, Room};
use crate::engine::text::{cut, has, host_and_path, norm, quote};
use crate::engine::theirs::beside;
use crate::engine::wait::seconds;
use crate::engine::watch;
use crate::engine::win::Spot;
use crate::refuse;
use crate::start::wide;
use browsers::{Browser, BROWSERS};
use desk::{answers, is_chrome, is_chromium, last_change, minimized, pid_of, program, title, windows, with_dialogs, Watch};
use drawn::Drawn;
use std::collections::{HashMap, HashSet};
use std::iter::successors;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{mem, ptr};
use steps::behind;
use uia::{is_silent, replies, uia, Control, GONE, MUTE, SILENT};
use windows::Win32::UI::Accessibility::{IUIAutomationElement, UIA_ValueValuePropertyId};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::GetProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible};

/// What stays of the apps of a session between its runs.
#[derive(Default)]
pub struct Kept {
    /// The controls that have a number, for --click @12, and where they stood when the output named them.
    controls: HashMap<usize, (Control, list::Place)>,
    /// The last --look.
    picture: Option<picture::Picture>,
    /// The page of each window that takes keys and clicks for sure.
    drawn: HashMap<isize, Arc<str>>,
    /// The entries of the menus that were open: the window, the path of each, "File > Save", and its keys.
    menus: Vec<(isize, String, String)>,
    /// The window and the path of each of these menus whose entries the output has shown.
    told: HashSet<(isize, String)>,
    /// The last context menu, as long as no other step has come after it.
    context: Option<context::Known>,
}

/// The state of a run.
#[derive(Default)]
pub struct State {
    pub window: String,
    /// The WINDOW that only the file of a program has as its name. That is not enough to close a window.
    by_file: Option<String>,
    /// The browser of the user in which the session has a window of its own, when WINDOW names one.
    browser: Option<&'static Browser>,
    began: Option<Instant>,
    /// The windows with that name, and their titles at the start.
    kept: Vec<(isize, String)>,
    /// The name of the first one's program, also when it has closed.
    program: String,
    /// Their programs. Whatever opens later in another one is not meant, also when its name fits.
    pub pids: Vec<u32>,
    /// The app of --start was open before.
    there: bool,
    /// This is a later look of --every. When none of the windows is there any more, another one with their name is the user's.
    again: bool,
    /// The programs around Claude, and the windows that are not for the user only.
    hosts: Vec<u32>,
    allowed: HashSet<isize>,
    /// These and their dialogs at the last look.
    seen: Vec<isize>,
    watches: Vec<(u32, Option<Watch>)>,
    /// Windows did not let the run listen to one of the programs, so nothing tells that a step has changed nothing.
    deaf: bool,
    /// Windows that have not answered: the output says it once.
    silent: Vec<isize>,
    /// The last look got no answer from a window that is still there.
    missed: bool,
    /// The windows that have opened the ones of the run, the nearest first. When a dialog has closed, the steps that only look go on there.
    above: Vec<isize>,
    /// The step only looks.
    looks: bool,
    /// A window of this run is one of a browser or has shown a website.
    site: bool,
    /// The windows above count too: what they show before an action is old for a --wait that goes on there.
    with_above: bool,
    /// The window in which the looks have gone on.
    left: Option<isize>,
    acted: Option<Acted>,
    /// The last action of this run.
    last_act: Option<Instant>,
    /// The step has sent something: then it is never done again.
    sent: bool,
    /// So long the step has waited for the user to stop typing.
    waited: Duration,
    /// The step opens or closes a branch of a tree.
    branch: bool,
    /// Chrome gives no controls for its page yet.
    no_page: bool,
    /// The run has a --size.
    sizes: bool,
    /// It begins with --front, so a window that is minimized comes up.
    comes: bool,
    /// Browsers draw their pages also where other windows cover them.
    drawn: Option<Drawn>,
    /// The long lists that the step has moved. Before `hold`, so that they go back while no other session can act there.
    stood: Vec<rows::Stood>,
    /// No other session acts in these programs until a --wait or the end of the run.
    hold: Option<hold::Hold>,
    /// The control that the step uses.
    shown: Option<Control>,
    /// The text in the picture that the step uses, because no control has its name.
    text: Option<words::Text>,
    /// When the step looks for such a text next. None: it takes only controls.
    text_at: Option<Instant>,
    /// A place in the picture can get a name in this step.
    names: bool,
    /// The name that it got, and its line in places.md or why it has none.
    named: Option<(String, Result<String, String>)>,
    /// The menus that the run has opened.
    menus: Vec<menu::Open>,
    context: Option<context::Context>,
    /// The controls with a list of their own that a click can have opened, and the windows of the program before that.
    lists: Vec<(Control, Vec<isize>)>,
    /// The step has shown the entries of a menu and done nothing else.
    menu_told: bool,
    /// The step has pressed Enter already: in the field for the new name of a file, or in an address bar.
    entered: bool,
    /// The run has gone through a long list, so what is new there comes from that.
    leafed: bool,
    /// Before an action the title had the mark for changes that are not saved.
    unsaved: bool,
    /// The controls as `lines` has just seen them, and when that look began and ended.
    read: Option<(Instant, Instant, Vec<Control>)>,
}

/// From an action on, the controls can be old until nothing has changed for the quiet time.
struct Acted {
    at: Instant,
    quiet: f64,
    noisy: bool,
    /// The first window, when it was in use then.
    used: Option<isize>,
}

impl State {
    /// The window above the ones of the run that is open.
    fn open_above(&self, open: &[isize]) -> Option<isize> {
        self.above.iter().rev().copied().find(|window| open.contains(window))
    }

    fn has_closed(&self, above: isize) -> String {
        let name = self.kept.first().map_or("", |(_, name)| name);
        format!("note: the window {} has closed. It belonged to the window {}", quote(name, 200), quote(&title(above), 200))
    }
}

pub struct App<'r, 'a> {
    run: &'r mut Run<'a>,
    s: &'r mut State,
}

const ACTIONS: [&str; 11] = ["click", "right", "double", "tap", "drag", "scroll", "set", "type", "enter", "key", "size"];

pub use desk::{put_back, used};

/// A notification that is on the screen now. Windows leaves it out when it counts the windows.
fn notifications() -> Vec<isize> {
    let class = wide("Windows.UI.Core.CoreWindow".as_ref());
    let next = |after: &isize| {
        let window = unsafe { FindWindowExW(ptr::null_mut(), *after as HWND, class.as_ptr(), ptr::null()) } as isize;
        Some(window).filter(|window| *window != 0)
    };
    let seen = |w: &isize| unsafe { IsWindowVisible(*w as HWND) != 0 } && !desk::sleeps(*w) && program(*w) == "ShellExperienceHost";
    successors(next(&0), next).take(100).filter(seen).collect()
}

impl Run<'_> {
    /// Works with the app of this run, if it has one.
    pub fn app<T>(&mut self, work: impl FnOnce(&mut App) -> T) -> Option<T> {
        let mut state = self.app.take()?;
        let answer = work(&mut App { run: self, s: &mut state });
        self.app = Some(state);
        Some(answer)
    }

    /// Offhandy's own Chrome is only for "page", and where the user signs in nobody else looks.
    fn own_chrome(&self) -> Vec<u32> {
        let chrome = Some(watch::CHROME_PID.load(Ordering::SeqCst)).filter(|pid| *pid != 0); // the lock is held while it starts
        let sign_in = self.engine.sign_in.lock().unwrap().as_ref().map(|process| unsafe { GetProcessId(process.as_raw_handle()) });
        chrome.into_iter().chain(sign_in).collect()
    }

    pub fn list_windows(&mut self) {
        let open = self.open_windows();
        self.say(&open.join("\n"));
    }

    /// For the error that WINDOW is only a part of the title of the page: how to reach the open program that has this name in its file.
    pub fn told_in_file(&mut self, window: &str) -> String {
        let open = self.all_windows().into_iter().filter(|w| !title(*w).is_empty()).collect();
        let found = App { run: self, s: &mut State::default() }.in_file(&norm(window), open);
        found.map_or(String::new(), |(its, name, windows)| {
            format!(
                " The program {its} is {} too, and the title of its window means it: {}.",
                quote(&name, 90),
                quote(&title(windows[0]), 200)
            )
        })
    }

    /// The windows without those of Offhandy, and first the notification that is on the screen now.
    fn all_windows(&self) -> Vec<isize> {
        [notifications(), windows(&self.own_chrome())].concat()
    }

    /// A line for each open window: its program and its title.
    pub fn open_windows(&self) -> Vec<String> {
        let line =
            |w: &isize| format!("{}: {}{}", cut(&program(*w), 90), quote(&title(*w), 200), if minimized(*w) { " (minimized)" } else { "" });
        self.all_windows().iter().filter(|w| !title(**w).is_empty() && !desk::sleeps(**w)).map(line).collect()
    }

    /// The steps in the windows with this title or program name. None when there is no such window, but a page of this session.
    pub fn run_app(&mut self, job: &Job, steps: &[(&'static str, Vec<String>)], window: &str) -> Option<Result<(), Stop>> {
        let goes_on = self.started.is_some() || steps[0].0 == "start";
        let state =
            self.started.take().unwrap_or_else(|| State { window: window.into(), browser: browsers::browser(window), ..State::default() });
        self.app = Some(State { began: Some(Instant::now()), ..state });
        let result = self.app_steps(job, steps, window);
        // one with --every does not count, nor one that only saves a note, and without an app the page of this session is meant
        let counts = self.lines.is_none()
            && job.every.is_none()
            && !steps.iter().all(|(step, _)| matches!(*step, "note" | "fault"))
            && !matches!(result, Ok(None));
        let topic = if counts { self.add_work(result.is_ok()) } else { None };
        if self.lines.is_some() && !matches!(result, Ok(None)) {
            let topic = self.site();
            self.session.work.entry(topic).or_default().every = true;
        }
        self.app(|app| {
            app.close_menus();
            app.close_lists();
        });
        if steps.last().is_some_and(|(step, _)| matches!(*step, "click" | "double" | "key" | "enter")) {
            // the mark goes only when the file is written
            self.app(|app| app.until(0.6, 0.02, |app| Ok(!app.s.unsaved || !app.unsaved())));
        }
        let saved = self.app(|app| app.s.unsaved && !app.unsaved()).unwrap_or(false);
        if let Some(state) = self.app.take() {
            for (window, first) in &state.kept {
                let title = title(*window);
                if !title.is_empty() && (title != *first || saved) {
                    let mark = if saved { ", without the mark for changes that are not saved" } else { "" };
                    self.say(&format!("note: this window is now called {}{mark}", quote(&title, 200)));
                }
            }
            if state.left.is_none() && !state.kept.iter().any(|(window, _)| desk::exists(*window)) {
                if let Some(above) = state.open_above(&windows(&self.own_chrome())) {
                    self.say(&state.has_closed(above));
                }
            }
            if goes_on && !state.kept.is_empty() {
                let State { window, by_file, kept, pids, program, there, .. } = state;
                self.started = Some(State { window, by_file, kept, pids, program, there, again: true, ..State::default() });
            }
        }
        self.session.app.controls.retain(|_, (c, _)| desk::exists(c.window));
        self.session.app.drawn.retain(|window, _| desk::exists(*window));
        self.session.app.menus.retain(|(window, ..)| desk::exists(*window));
        self.session.app.told.retain(|(window, _)| desk::exists(*window));
        if matches!(result, Ok(Some(()))) && (job.done || job.close) {
            self.end_in_app(job, steps.last().is_some_and(|(step, _)| *step == "close"), topic);
        }
        result.transpose()
    }

    fn app_steps(&mut self, job: &Job, steps: &[(&'static str, Vec<String>)], window: &str) -> Result<Option<()>, Stop> {
        let starting = steps[0].0 == "start";
        let opening = starting || steps[0].0 == "open"; // only a browser of the user comes here with that
        let browser = self.app.as_ref().and_then(|app| app.browser);
        if let Some(browser) = browser {
            browsers::go_on(&self.caller.session, browser);
        }
        // an app that starts gets its windows from that step
        let there = self.app(|app| if starting { Ok(Vec::new()) } else { app.windows() }).unwrap_or(Ok(Vec::new()))?;
        if let Some(Browser { called, .. }) = browser.filter(|_| there.is_empty() && !opening) {
            return fail(format!("FAILED: this session has no window in the user's {called}; start with {window} --open URL"));
        }
        if steps.iter().all(|(step, _)| matches!(*step, "note" | "fault")) {
            let topic = self.site();
            return steps.iter().try_for_each(|(step, v)| self.save(step, &topic, &v[0])).map(Some);
        }
        if there.is_empty() && !opening {
            // without a WINDOW it is the app of an earlier --start
            if job.window.is_some() && self.engine.chrome.lock().unwrap().is_some() && self.page().is_some() {
                return Ok(None); // it can be the title of the page of this session
            }
            self.show_notes();
            let (mut open, name) = (self.open_windows(), quote(window, 90));
            let more = if open.len() > 12 { format!("\n  ... {} more", open.len() - 12) } else { String::new() };
            open.truncate(12);
            return fail(format!("FAILED: no open window matches {name}. The open windows are:\n  {}{more}", open.join("\n  ")));
        }
        let acts = steps.iter().any(|(step, _)| ACTIONS.contains(step));
        self.app(|app| {
            app.s.sizes = steps.iter().any(|(step, _)| *step == "size");
            app.s.comes = steps.iter().find(|(step, _)| *step != "start").is_some_and(|(step, _)| *step == "front");
        });
        if (acts || steps.iter().any(|(step, _)| *step == "close")) && there.iter().any(|w| refuse::shows_notifications(*w)) {
            return fail(format!("{}. --list shows what it says", refuse::NOTIFICATION));
        }
        // else the next look would find another page, or load its own over what was typed here
        if let Some(Browser { called, .. }) =
            browser.filter(|browser| (acts || opening) && browsers::looked_at(&self.caller.session, Some(browser), &self.watch))
        {
            return fail(format!("FAILED: a run of this session with --every looks at its window in the user's {called} again and again, so nothing was done there. Begin this one with a name of its own, --as NAME, and it gets a window of its own with {window} --open URL"));
        }
        let ready = self.app(|app| if starting { Ok(()) } else { app.get_ready(acts) }).unwrap_or(Ok(()));
        let result = ready.and_then(|()| self.steps(job, steps, opening)).map_err(|stop| match (stop, browser) {
            (Stop::Fail(text), Some(browser)) if text.starts_with(input::BUSY) => {
                Stop::Fail(format!("{text}. {}", beside(browser, &self.more)))
            }
            (stop, _) => stop,
        });
        let learned = steps.iter().any(|(step, _)| *step == "note");
        let looked = steps.iter().all(|(step, _)| matches!(*step, "list" | "wait" | "gone" | "read" | "look"));
        if let Some(browser) = browser {
            if self.lines.is_some() {
                browsers::look_at(&self.caller.session, browser, &self.watch);
            }
            self.app(|app| {
                app.tell_sign_in();
                let _ = app.own_tab(); // the last step can have opened a tab
            });
        }
        let seen = self.app.as_ref().is_some_and(|state| !state.kept.is_empty()); // no window has opened
        if !learned && seen && (result.is_err() || opening || looked) {
            self.show_notes();
        }
        self.name_faults();
        result.map(Some)
    }
}

impl App<'_, '_> {
    /// The windows with the name of this run, then their dialogs and menus.
    fn windows(&mut self) -> Result<Vec<isize>, Stop> {
        let (every, t) = (self.run.all_windows(), norm(&self.s.window));
        if self.s.browser.is_some() {
            let own: Vec<isize> = self.own_window().into_iter().collect();
            if self.s.kept.is_empty() {
                self.s.kept = own.iter().map(|w| (*w, title(*w))).collect();
            }
            return Ok(with_dialogs(own, &every));
        }
        if t.is_empty() {
            return fail("FAILED: the WINDOW has no name, and that would fit every window; offhandy alone lists the open ones");
        }
        let closed = self.s.again && !self.s.kept.iter().any(|(kept, _)| desk::exists(*kept));
        let mine = |w: &isize| !closed && (self.s.kept.is_empty() || self.s.pids.contains(&pid_of(*w)));
        let named: Vec<(isize, String, String)> = every
            .iter()
            .filter(|w| mine(w))
            .map(|w| (*w, norm(&title(*w)), norm(&program(*w))))
            .filter(|(_, title, _)| !title.is_empty())
            .collect();
        let these =
            |test: &dyn Fn(&(isize, String, String)) -> bool| named.iter().filter(|w| test(w)).map(|(w, ..)| *w).collect::<Vec<_>>();
        let known = |w: isize| self.s.kept.iter().any(|(kept, _)| *kept == w);
        let mut main = Vec::new();
        if named.iter().any(|(w, ..)| known(*w)) {
            // their titles can change during a run
            // and a WINDOW that was a whole title means no other window of the program
            let whole = self.s.kept.iter().all(|(_, first)| norm(first) == t);
            main = these(&|(w, _, program)| known(*w) || *program == t || !whole && program.contains(&t));
        }
        if main.is_empty() {
            main = these(&|(_, title, program)| *title == t || *program == t);
        }
        if main.is_empty() {
            main = these(&|(_, title, program)| title.contains(&t) || program.contains(&t));
        }
        if main.is_empty() {
            // "Calculator" on a PC in another language, and "File Explorer" for the program Explorer
            let bare = |text: &str| norm(text).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
            let wanted = bare(&t);
            main = these(&|(w, _, program)| {
                let program = bare(program);
                program.contains(&wanted) || bare(&desk::package(*w)).contains(&wanted) || program.len() > 4 && wanted.ends_with(&program)
            });
            main.retain(|_| wanted.len() > 2);
        }
        if main.is_empty() && self.s.kept.is_empty() && !self.is_page() {
            main = self.by_name_in_file(&t, named.iter().map(|(w, ..)| *w).collect());
        }
        // the title of a terminal can hold any words, so such a window does not stand in the way of another one
        let refused: Vec<(isize, String)> = main.iter().filter_map(|w| Some((*w, self.refused(*w)?))).collect();
        main.retain(|w| refused.iter().all(|(other, _)| other != w));
        // nor does one that shows no page now, unless it is the one of this job
        let asleep = |w: &isize| desk::asleep(*w) && !self.s.kept.iter().any(|(kept, _)| kept == w);
        if !self.s.sizes && !main.iter().all(asleep) {
            main.retain(|w| !asleep(w));
        }
        if let Some((_, why)) = refused.into_iter().next().filter(|_| main.is_empty()) {
            return fail(why);
        }
        if self.s.kept.is_empty() {
            self.s.pids = main.iter().map(|w| pid_of(*w)).collect();
            self.s.program = main.first().map(|w| program(*w).to_lowercase()).unwrap_or_default();
        }
        for window in &main {
            if !self.s.kept.iter().any(|(kept, _)| kept == window) {
                self.s.kept.push((*window, title(*window)));
                self.s.above.extend(desk::above(*window));
            }
        }
        if self.s.with_above || self.s.looks && main.is_empty() {
            let above = self.s.open_above(&every).filter(|above| !main.contains(above));
            if above.is_some() && main.is_empty() && self.s.left != above {
                self.s.left = above;
                self.run.say(&above.map_or(String::new(), |above| self.s.has_closed(above) + ", so the steps that only look go on there"));
            }
            main.extend(above);
        }
        let all = with_dialogs(main, &every);
        match all.iter().find_map(|w| self.refused(*w)) {
            Some(why) => fail(why),
            None => Ok(all),
        }
    }

    /// Whether the WINDOW is the title of a page of this session, or a part of one. The agent can mean that page, and "File Manager" for one called
    /// "File Manager - cPanel" would else find 7-Zip and the files of the user.
    fn is_page(&mut self) -> bool {
        self.run.chrome = self.run.engine.chrome.lock().unwrap().clone(); // a run has it only when no app is meant
        let is = self.run.chrome.is_some() && self.run.page_called(&self.s.window, true).is_some();
        self.run.chrome = None;
        is
    }

    /// "7-Zip" for 7zFM.exe, whose window has the name of a folder: the windows of the one program whose file has this name. From then on the run
    /// goes by the name of the program.
    fn by_name_in_file(&mut self, wanted: &str, windows: Vec<isize>) -> Vec<isize> {
        let Some((its, name, found)) = self.in_file(wanted, windows) else { return Vec::new() };
        self.run.say(&format!("note: no window is called {}, but the program {its} is {}", quote(&self.s.window, 90), quote(&name, 90)));
        self.s.by_file = Some(mem::replace(&mut self.s.window, its));
        found
    }

    /// That program, the name in its file, and its windows.
    fn in_file(&mut self, wanted: &str, windows: Vec<isize>) -> Option<(String, String, Vec<isize>)> {
        let fits = |w: isize| Some((w, desk::names_in_file(w).into_iter().find(|name| has(wanted, name))?));
        let fits: Vec<(isize, String)> = windows.into_iter().filter_map(fits).collect();
        let (first, name) = fits.first()?;
        let (its, name) = (program(*first), name.clone());
        if wanted.chars().count() < 3 || fits.iter().any(|(w, _)| program(*w) != its || self.refused(*w).is_some()) {
            return None;
        }
        Some((its, name, fits.into_iter().map(|(w, _)| w).collect()))
    }

    /// Why only the user may use this window. What it is does not change, so a run asks once, but the next notification comes in the same window.
    fn refused(&mut self, window: isize) -> Option<String> {
        if self.s.allowed.contains(&window) {
            return None;
        }
        if self.s.hosts.is_empty() {
            self.s.hosts = refuse::hosts(self.run.caller.pid());
        }
        let why = refuse::window(window, &self.s.hosts);
        if why.is_none() && !refuse::shows_notifications(window) {
            self.s.allowed.insert(window);
        }
        why
    }

    /// The place where the user can watch the steps.
    fn spot(&self) -> Option<Spot> {
        if self.run.place == Where::Background {
            None
        } else if self.run.caller.chrome.iter().any(|a| a == "--offhandy-hidden") {
            Some(Spot { x: 40, y: 40, w: 1000, h: 700, scale: 1.0 }) // only for the tests
        } else if self.run.visible {
            split::spot(self.run.place)
        } else {
            None
        }
    }

    /// The same for this window, which goes there now: the windows of the user make room.
    fn room(&self, window: isize) -> Option<Room> {
        let spot = self.spot()?;
        if self.run.visible {
            split::make_room(window, self.run.place)
        } else {
            Some(spot.into())
        }
    }

    /// Before the first step: show the window to the user, and wait for its page.
    fn get_ready(&mut self, acts: bool) -> Result<(), Stop> {
        let windows = self.windows()?;
        if let Some(window) = windows.iter().find(|w| self.s.sizes && desk::asleep(**w)) {
            self.only_window("changed")?;
            return size::comes_in_front(*window);
        }
        if let Some(window) = windows.iter().find(|w| !self.s.comes && desk::asleep(**w) && answers(**w)) {
            let other = match self.s.browser {
                Some(browser) => format!("Or say {0} --done, and begin again with {0} --open URL", browser.window),
                None => "For a website, --open URL without a WINDOW needs no window of the user".into(),
            };
            return fail(format!("FAILED: {} is minimized. A browser or an app made like one shows no page then, and it takes the front when it comes up, so no step was done in it. Ask the user to open this window; it can stay behind others. {other}", quote(&title(*window), 200)));
        }
        // on the side screen --size would find another size
        let can_go = acts && !self.s.sizes && self.spot().is_some();
        if can_go && desk::show(&windows, self.run.place == Where::Front, |window| self.room(window), &self.run.caller.session) {
            self.until(0.6, 0.02, |app| {
                Ok(!windows.first().is_some_and(|w| is_chrome(*w) && !app.page_of(*w).is_ok_and(|page| page.is_some())))
            })?;
            self.run.say("note: the user can watch this window now; run --done when the whole job is finished");
        }
        if windows.iter().any(|w| is_chromium(*w)) {
            self.keep_drawn();
        }
        if let Some(window) = windows.first() {
            if is_chromium(*window) && answers(*window) {
                // Chromium names its controls only from the first question on
                self.until(0.9, 0.02, |app| Ok(app.page_of(*window).is_ok_and(|page| page.is_some())))?;
            }
            self.run.work_in(*window);
        }
        Ok(())
    }

    /// From now on until the end of the run the pages are drawn, also behind other windows.
    fn keep_drawn(&mut self) {
        self.s.drawn.get_or_insert_with(Drawn::new).again();
    }

    /// Waits until the test is true, and returns its last answer.
    fn until(&mut self, limit: f64, pause: f64, mut test: impl FnMut(&mut Self) -> Result<bool, Stop>) -> Result<bool, Stop> {
        let end = Instant::now() + seconds(limit);
        loop {
            let answer = test(self)?;
            if answer || Instant::now() > end {
                return Ok(answer);
            }
            sleep(seconds(pause));
        }
    }

    // ---------------------------------------------------------------- what changed

    /// Whether the title says that something is not saved.
    fn unsaved(&self) -> bool {
        let marked = |title: String| title.starts_with(['*', '•', '●']) || title.ends_with(['*', '•', '●']);
        self.s.kept.first().is_some_and(|(window, _)| marked(title(*window)))
    }

    /// Call it right before an action.
    fn mark(&mut self, quiet: f64) {
        self.remember();
        self.s.unsaved |= self.unsaved();
        self.s.read = None;
        let noisy = last_change(&self.s.seen).is_some_and(|t| t.elapsed() < seconds(0.25));
        let first = self.s.seen.first().copied().or(self.s.kept.first().map(|(window, _)| *window));
        let at = Instant::now();
        (self.s.acted, self.s.last_act) = (Some(Acted { at, quiet, noisy, used: first.filter(|window| !behind(*window)) }), Some(at));
        self.own_window().inspect(|window| browsers::acts(*window));
    }

    /// Before a second look at a text that seems to be gone: the window can just draw itself anew, so it has to become quiet first.
    fn calm(&mut self) {
        self.s.acted = Some(Acted { at: Instant::now(), quiet: input::QUIET, noisy: false, used: None });
    }

    /// Whether the windows have reported any change since the last mark.
    fn changed(&self) -> bool {
        self.s.acted.as_ref().is_some_and(|acted| last_change(&self.s.seen).is_some_and(|t| t > acted.at))
    }

    /// Whether it is sure that nothing has changed since then, so that a second way can do no harm.
    fn unchanged(&self) -> bool {
        !self.s.deaf && !self.changed()
    }

    /// After an action: wait until the windows have reported their changes. False when they reported none.
    pub fn settle(&mut self) -> Result<bool, Stop> {
        let Some(at) = self.s.acted.as_ref().map(|acted| acted.at) else { return Ok(true) };
        let changed = self.until(0.13 - at.elapsed().as_secs_f64().min(0.13), 0.004, |app| Ok(app.changed()))?;
        let Some(acted) = self.s.acted.take() else { return Ok(true) };
        let cap = at + seconds(if acted.noisy && acted.quiet < 0.1 { 0.25 } else { 0.8 });
        while changed && Instant::now() < cap && self.last_change().is_some_and(|t| t.elapsed() < seconds(acted.quiet)) {
            sleep(seconds(0.005));
        }
        if acted.used.is_some_and(|window| desk::exists(window) && behind(window)) {
            // its dialog can come a moment later, and until then there is nothing that a step could use
            self.until(1.5, 0.02, |app| Ok(app.top_window()?.is_none_or(|top| !behind(top))))?;
        }
        Ok(changed)
    }

    /// Windows that have reported no change yet have not changed since the run began.
    pub fn last_change(&self) -> Option<Instant> {
        last_change(&self.s.seen).or(self.s.began.filter(|_| !self.s.seen.is_empty()))
    }

    // ---------------------------------------------------------------- the controls

    /// The web page in a window of Chromium; None while it loads.
    fn page_of(&self, window: isize) -> Result<Option<Control>, Stop> {
        Ok(uia()?.page(window)?.map(|e| Control::new(e, window)))
    }

    /// The controls that `work` finds in every window of the run, or in the web page in it; again while a page is changing.
    fn each_root(
        &mut self,
        page: bool,
        work: impl Fn(&IUIAutomationElement) -> windows::core::Result<Vec<IUIAutomationElement>>,
    ) -> Result<Vec<Control>, Stop> {
        let mut out = Vec::new();
        self.s.seen = self.windows()?;
        (self.s.no_page, self.s.missed) = (false, false);
        // the window that opened a dialog comes before it
        let mut order = self.s.seen.clone();
        order.sort_by_key(|window| desk::above(*window).len());
        for (i, window) in order.into_iter().enumerate() {
            if !answers(window) {
                // UI Automation would wait for it again and again
                self.s.missed |= desk::exists(window);
                self.no_answer(window, "it hangs or is busy");
                continue;
            }
            if is_silent(window) {
                self.s.missed = true;
                self.no_answer(window, MUTE);
                continue;
            }
            self.watch(window);
            let end = Instant::now() + seconds(2.0);
            loop {
                let look = || -> windows::core::Result<Option<Vec<IUIAutomationElement>>> {
                    let uia = uia().map_err(|_| windows::core::Error::empty())?;
                    if page && is_chrome(window) {
                        if let Some(page) = uia.page(window)? {
                            return work(&page).map(Some);
                        }
                        if i == 0 && !title(window).is_empty() {
                            return Ok(None);
                        }
                    }
                    work(&uia.window(window)?).map(Some)
                };
                match look() {
                    Ok(Some(found)) => out.extend(found.into_iter().map(|e| Control::new(e, window))),
                    Ok(None) => self.s.no_page = true, // it still loads
                    Err(e) => {
                        let (code, changing) = (e.code().0, [0x80004005u32 as i32, GONE].contains(&e.code().0));
                        if changing && Instant::now() < end {
                            sleep(seconds(0.05));
                            continue;
                        }
                        self.s.missed |= desk::exists(window);
                        if code == SILENT.0 && (is_silent(window) || !replies(window)) {
                            self.no_answer(window, MUTE);
                        } else if code != GONE {
                            self.no_answer(window, &format!("{code:#x}"));
                        }
                    }
                }
                break;
            }
        }
        if self.s.seen.len() > 1 {
            // a dialog is also a part of the window that opened it, so its controls come twice: the last one is right
            let mut known = HashSet::new();
            out.reverse();
            out.retain(|c: &Control| known.insert(c.runtime_id()));
            out.reverse();
            // Some programs name them as other controls there, and nothing in the window behind a dialog can be used. Another window of the program
            // can have the same controls at the same places, and they are not these.
            let same = |c: &Control| Some((desk::owner(c.window), c.kind, c.name.clone(), c.rect()?));
            let usable: HashSet<_> = out.iter().filter(|c| !behind(c.window)).filter_map(same).collect();
            out.retain(|c| !behind(c.window) || same(c).is_none_or(|same| !usable.contains(&same)));
        }
        Ok(out)
    }

    /// From now on the program of this window tells what changes in it.
    fn watch(&mut self, window: isize) {
        for pid in [pid_of(window), desk::app_pid(window)] {
            if !self.s.watches.iter().any(|(known, _)| *known == pid) {
                let watch = Watch::new(pid);
                self.s.deaf |= watch.is_none();
                self.s.watches.push((pid, watch));
            }
        }
    }

    /// The same, when the run may not have looked at anything yet.
    fn listen(&mut self, window: isize) -> Result<(), Stop> {
        self.watch(window);
        self.s.seen = self.windows()?;
        Ok(())
    }

    fn no_answer(&mut self, window: isize, why: &str) {
        if desk::exists(window) && !self.s.silent.contains(&window) {
            // a list or a dialog can close at any moment
            self.s.silent.push(window);
            self.run.say(&format!("note: no answer from {} ({why})", quote(&title(window), 200)));
        }
    }

    /// Everything with a name in the windows; with `page` in Chrome only what is in its page, because a tab or a bookmark can
    /// contain any text, and also what has no name but a use.
    fn controls(&mut self, page: bool) -> Result<Vec<Control>, Stop> {
        let uia = uia()?;
        let every = self.each_root(page, |root| uia.everything(root))?;
        Ok(Self::told(every, page))
    }

    /// Those of these controls that tell something.
    fn told(mut every: Vec<Control>, page: bool) -> Vec<Control> {
        every.retain(|c| {
            (!c.name.is_empty() || page && (c.can_use() || c.kind == "Edit" || c.kind == "Document" && !is_chromium(c.window)))
                && !matches!(c.kind, "TitleBar" | "ScrollBar" | "Thumb" | "Separator")
        });
        rows::tell_apart(&mut every);
        every
    }

    /// The address of the web page in a window.
    fn address(&self, window: isize) -> Option<String> {
        let page = if answers(window) { self.page_of(window).ok()?? } else { return None };
        let url: windows::core::BSTR = page.now(UIA_ValueValuePropertyId).ok()??;
        Some(url.to_string())
    }

    /// The heading in the notes: the site of a page in a browser, or the program.
    pub fn topic(&mut self) -> String {
        let windows = self.windows().unwrap_or_default();
        let programs: Vec<String> = windows.iter().map(|w| program(*w).to_lowercase()).collect();
        let Some(browser) = programs.iter().find(|program| BROWSERS.iter().any(|browser| *program == browser.program)) else {
            let known = Some(self.s.program.clone()).filter(|program| !program.is_empty());
            return programs.into_iter().next().or(known).unwrap_or(norm(&self.s.window));
        };
        let site = |window: &isize| Some(host_and_path(&self.address(*window)?).0).filter(|host| !host.is_empty());
        windows.iter().filter(|w| is_chrome(**w)).find_map(site).unwrap_or(browser.clone())
    }

    /// Whether this is an app, and no browser with a website. Offhandy keeps the steps that worked only there, and only this place decides it.
    pub fn is_app(&mut self) -> bool {
        let windows = self.windows().unwrap_or_default();
        self.s.site = self.s.site || self.shows_site(&windows);
        !self.s.site
    }

    /// Nobody knows the names of all browsers, so the address counts too. Only a window with the engine of Chrome is asked for it: the search goes
    /// through all controls, and that is slow in a large app.
    fn shows_site(&self, windows: &[isize]) -> bool {
        let shows_sites = |program: String| {
            let program = program.to_lowercase();
            BROWSERS.iter().any(|browser| program == browser.program) || close::OTHER_BROWSERS.contains(&&*program)
        };
        self.s.browser.is_some()
            || windows.iter().map(|w| program(*w)).chain([self.s.program.clone()]).any(shows_sites)
            || windows.iter().any(|w| is_chromium(*w) && self.address(*w).is_some_and(|url| url.starts_with("http")))
    }

    fn show_rect(&self, [left, top, right, bottom]: [i32; 4], scrolled: bool) {
        self.run.show_place([left, top, right, bottom], scrolled);
    }
}
