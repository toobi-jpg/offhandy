//! `edge` and `chrome`: the window of a session in the user's own Edge or Chrome, for sites that need their sign-ins. The steps in it are
//! those of any app. What is said about Chrome here is true for both; only an Edge that the engine has started activates no window.
//!
//! A running Chrome opens a window only as the active one: no switch and no way to start it changes that, and the window is there before
//! anything could be done to it. While the user works in another program, Windows keeps it from the front. While they work in Chrome,
//! it would take their letters, so then nothing opens and no question of a page may come up.

use super::desk::{
    answers, exists, in_front, is_busy, is_chrome, is_chromium, minimized, owner, pid_of, placement, shares_front, stand_at, title,
    user_is_in, windows, works_in,
};
use super::hold::Hold;
use super::input::{BUSY, QUIET};
use super::start::works_on_desktop;
use super::uia::{all, uia, Control};
use super::{fail, seconds, App};
use crate::engine::page::Press;
use crate::engine::run::Stop;
use crate::engine::tabs::Watch;
use crate::engine::text::{host_and_path, quote};
use crate::engine::win::running;
use crate::engine::{watch, win};
use crate::hands::controls::addresses;
use crate::start::{start, start_from};
use crate::{name, settings};
use serde_json::Value;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{absolute, Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{fs, io};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_CREATE_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, PostMessageW, WM_CLOSE};

/// A browser of the user, in which each session can have a window.
pub struct Browser {
    /// The WINDOW with this name is the one of the session.
    pub window: &'static str,
    pub called: &'static str,
    /// The name of the program without ".exe".
    pub program: &'static str,
    /// The folder of the user's profile in their AppData.
    folder: &'static str,
    /// Where the policies of a company stand in the registry.
    policies: &'static str,
}

impl Browser {
    fn profile(&self) -> PathBuf {
        win::local().unwrap_or_default().join(self.folder) // whatever the environment of the caller says
    }

    /// The file of the program, when it is installed.
    fn file(&self) -> Option<PathBuf> {
        win::browser_path(self.program).filter(|file| file.is_file())
    }
}

/// What Offhandy's own window runs in.
pub struct Own {
    pub program: PathBuf,
    pub called: String,
    pub profile: PathBuf,
}

/// By the setting `own-browser`; with auto the browser that has a profile with the sign-ins of the user goes first. No two programs share a profile: it holds sign-ins, and the other one could not read it.
pub fn own() -> Result<Own, String> {
    let (setting, folder) = (settings::get("own-browser"), |name: &str| name::home().join(name));
    let program = PathBuf::from(&setting);
    if program.is_absolute() {
        let called = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // two copies can have the same name
        let number = setting.to_lowercase().bytes().fold(5381u32, |sum, byte| sum.wrapping_mul(33) ^ u32::from(byte));
        let profile = folder(&format!("chrome-{}-{number:08x}", called.to_lowercase()));
        return if program.is_file() {
            Ok(Own { program, called, profile })
        } else {
            Err(format!("there is no {setting}, which the setting own-browser names"))
        };
    }
    let here = |browser: &'static Browser| {
        let name = if browser.window == "chrome" { "chrome".into() } else { format!("chrome-{}", browser.window) };
        Some(Own { program: browser.file()?, called: browser.called.into(), profile: folder(&name) })
    };
    let all = BROWSERS.iter().filter(|browser| setting == "auto" || setting == browser.window).filter_map(here);
    all.min_by_key(|own| !own.profile.is_dir()).ok_or_else(|| {
        if setting == "auto" {
            "Offhandy's own window needs Chrome, Edge or Brave, and none is installed".into()
        } else {
            missing(&setting)
        }
    })
}

/// Says that a browser is not there, and which ones are.
fn missing(window: &str) -> String {
    let called = browser(window).map_or(window, |browser| browser.called);
    let there: Vec<_> = BROWSERS.iter().filter(|browser| browser.file().is_some()).map(|browser| browser.window).collect();
    format!(
        "{called} is not installed. Installed are: {}",
        if there.is_empty() { "none that Offhandy knows".into() } else { there.join(", ") }
    )
}

/// Whether this folder is the profile of the user in one of their browsers, or lies in it or around it.
pub fn is_users_profile(folder: &Path) -> bool {
    let whole = |path: &Path| {
        PathBuf::from(
            fs::canonicalize(path)
                .or_else(|_| Ok(fs::canonicalize(path.parent().unwrap_or(path))?.join(path.file_name().unwrap_or_default())))
                .or_else(|_: io::Error| absolute(path))
                .unwrap_or_default()
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_lowercase(),
        )
    };
    let own = whole(folder);
    BROWSERS.iter().map(|browser| whole(&browser.profile())).any(|theirs| own.starts_with(&theirs) || theirs.starts_with(&own))
}

pub static BROWSERS: [Browser; 3] = [
    Browser { window: "chrome", called: "Chrome", program: "chrome", folder: r"Google\Chrome\User Data", policies: r"Google\Chrome" },
    Browser { window: "edge", called: "Edge", program: "msedge", folder: r"Microsoft\Edge\User Data", policies: r"Microsoft\Edge" },
    Browser {
        window: "brave",
        called: "Brave",
        program: "brave",
        folder: r"BraveSoftware\Brave-Browser\User Data",
        policies: r"BraveSoftware\Brave",
    },
];

pub fn browser(window: &str) -> Option<&'static Browser> {
    BROWSERS.iter().find(|browser| browser.window.eq_ignore_ascii_case(window))
}

/// The time without input after which the user has left a window of Chrome that is still in front. Longer than for an app, because a new
/// window of a job takes the front from it for a moment.
pub const LOCKED: Duration = Duration::from_secs(200);

const SIGN_IN: &str = "REFUSED: this is a page for signing in, and only the user fills it in";

/// Stands for a program in `Hold`: one session at a time opens a window.
const OPENING: u32 = u32::MAX;

struct Opened {
    browser: &'static Browser,
    window: isize,
    pid: u32,
    session: String,
    /// Where it was put, and where it stands when it is not minimized. In another place it is the user's, but a page can move a small one.
    place: [[i32; 4]; 2],
    /// The page of the job, and how many tabs the window has with it.
    page: Option<Arc<str>>,
    tabs: usize,
    /// How many of them are of the job for sure: the first one, and one that a step opened while nobody was at the PC. With more of them one can
    /// be of the user, also when it came right after a step.
    own: usize,
    close_at: Option<Instant>,
    /// The user went there after the last run of the job, so something of theirs can be in it.
    visited: bool,
    /// The same since the last --open: they can have left a tab behind the page, which nobody has counted.
    been: bool,
    /// How often it did not close.
    tries: u8,
    watch: Watch,
    /// A small window without tabs, which a page of the job has opened.
    small: bool,
    /// The windows of the browser at the last look.
    around: Vec<isize>,
    /// The last action of the job there, until the user goes to this browser: a small window that opens later can be theirs.
    acted: Option<Instant>,
    /// Steps have clicked or typed there since the last --open, so something that waits for the OK of the user can be in it.
    used: bool,
}

impl Opened {
    /// A window that has just opened, with one tab, in its place.
    fn new(browser: &'static Browser, window: isize, session: String) -> Opened {
        let pid = pid_of(window);
        Opened {
            browser,
            window,
            pid,
            session,
            place: place_of(window),
            page: None,
            tabs: 1,
            own: 1,
            close_at: None,
            visited: false,
            been: false,
            tries: 0,
            watch: Watch::default(),
            small: false,
            around: win::windows_of(pid),
            acted: None,
            used: false,
        }
    }
}

/// The window of a session that is in use stands behind its other ones.
static ALL: Mutex<Vec<Opened>> = Mutex::new(Vec::new());
/// The process of the last window that has closed, which ends a moment later when it was the last one there.
static CLOSED: Mutex<Option<(u32, Instant)>> = Mutex::new(None);

/// Changes what is known about this window. None when no job has opened it.
fn known<T>(window: isize, change: impl FnOnce(&mut Opened) -> T) -> Option<T> {
    ALL.lock().unwrap().iter_mut().find(|m| m.window == window).map(change)
}

/// Whether a session has opened this window, or the one that this dialog belongs to.
pub fn has_opened(window: isize) -> bool {
    let main = owner(window);
    ALL.lock().unwrap().iter().any(|m| m.window == main)
}

/// The windows of a session in this browser, the one in use last.
fn windows_of(session: &str, browser: &Browser) -> Vec<isize> {
    let mut all = ALL.lock().unwrap();
    all.retain(|m| pid_of(m.window) == m.pid);
    all.iter().filter(|m| m.session == session && m.browser.window == browser.window).map(|m| m.window).collect()
}

/// The one in use.
pub fn window_of(session: &str, browser: &Browser) -> Option<isize> {
    windows_of(session, browser).pop()
}

/// Says when the windows close whose session and `Watch` fit, and returns them with the names of their browsers. The last value for `ends`: whether
/// steps have clicked or typed there.
pub fn finish(ends: impl Fn(&str, &Watch, bool) -> bool, at: Instant) -> Vec<(&'static str, isize)> {
    let mut all = ALL.lock().unwrap();
    let due = all.iter_mut().filter(|m| ends(&m.session, &m.watch, m.used));
    due.map(|m| {
        m.close_at = Some(at);
        (m.browser.called, m.window)
    })
    .collect()
}

/// Notes that this run looks at the window of the session again and again.
pub fn look_at(session: &str, browser: &Browser, run: &Weak<()>) {
    for window in windows_of(session, browser) {
        known(window, |m| m.watch.add(run));
    }
}

/// Whether another run looks so at a window of the session, in this browser or in any.
pub fn looked_at(session: &str, browser: Option<&Browser>, run: &Weak<()>) -> bool {
    let fits = |m: &Opened| m.session == session && browser.is_none_or(|browser| m.browser.window == browser.window);
    ALL.lock().unwrap().iter().any(|m| fits(m) && m.watch.by_other(run))
}

/// The job goes on in this browser, so its window there stays.
pub fn go_on(session: &str, browser: &Browser) {
    for window in windows_of(session, browser) {
        let front = in_front(window); // the user can be there still, and Windows tells only when they come
        known(window, |m| (m.close_at, m.visited, m.tries) = (None, front, 0));
    }
}

/// The user has gone to a window.
pub fn visited(window: isize) {
    known(owner(window), |m| (m.visited, m.been) = (true, true));
    let pid = pid_of(window);
    ALL.lock().unwrap().iter_mut().filter(|m| m.pid == pid).for_each(|m| m.acted = None);
}

/// Before an action of the job in this window.
pub fn acts(window: isize) {
    known(window, |m| (m.acted, m.used) = (Some(Instant::now()), true));
}

/// Whether no window of a job is open any more, also none that has gone in another way than by `close`.
pub fn none_left() -> bool {
    let mut all = ALL.lock().unwrap();
    all.retain(|m| pid_of(m.window) == m.pid);
    all.is_empty()
}

fn forget(window: isize) {
    ALL.lock().unwrap().retain(|m| m.window != window);
}

/// Whether a tab of this window can be one of the user. After a visit of theirs the number alone proves nothing: one of the job can have closed.
fn has_theirs(window: isize) -> Result<bool, Stop> {
    let n = tabs(window)?;
    let theirs = known(window, |m| {
        let theirs = n > m.own || n > 1 && m.been;
        m.own = m.own.min(n); // a tab that has closed does not come back
        theirs
    });
    Ok(theirs != Some(false))
}

/// Closes the windows whose time has come. One that the user has moved, has been in or has given a tab is theirs and stays. While
/// they work in Chrome, or another session does, it waits: the question "Leave site?" would take the keyboard there.
pub fn close_finished() {
    let due = |m: &&Opened| m.close_at.is_some_and(|at| Instant::now() >= at);
    let all: Vec<_> = ALL.lock().unwrap().iter().filter(due).map(|m| (m.window, m.pid, m.place)).collect();
    for (window, pid, place) in all {
        let left = || {
            let ours = known(window, |m| !m.visited && (m.small && !m.been || stands(window, place))) == Some(true);
            ours && pid_of(window) == pid && !in_front(window)
        };
        if left() {
            if user_is_in(window) || !answers(window) {
                continue;
            }
            let Some(_hold) = Hold::of(vec![pid]) else { continue };
            let theirs = has_theirs(window);
            // a busy window takes seconds for that: a run can go on in it now, or the user can have come
            if known(window, |m| due(&&*m)) != Some(true) || left() && user_is_in(window) {
                continue;
            }
            let theirs = if left() { theirs } else { Ok(true) };
            if theirs.as_ref().is_ok_and(|theirs| !theirs) {
                close(window);
            }
            let again = || {
                known(window, |m| {
                    m.tries += 1;
                    m.tries < 3
                }) == Some(true)
            };
            if exists(window) && left() && !theirs.unwrap_or(false) && again() {
                continue; // a page that is just changing, or a question that nobody has answered
            }
        }
        forget(window);
    }
}

/// Why the window of a job is still open after its end, None when it has closed.
pub fn still_open(window: isize) -> Option<&'static str> {
    let later = has_opened(window);
    exists(window).then(|| match later {
        true if user_is_in(window) => "closes when they have left that browser, because they work there now",
        true => "closes a little later: it does not answer now, or another session works in that browser",
        false => "stays open: they have moved it, have been in it, or have a tab there",
    })
}

fn close(window: isize) {
    let (_acts, start, old, pid) = (watch::acts(window), Instant::now(), dialogs(window), pid_of(window));
    unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
    while exists(window) && start.elapsed() < seconds(4.0) {
        sleep(seconds(0.02));
        if start.elapsed() > seconds(0.3) {
            let _ = leave_page(window, &old, true);
        }
    }
    *CLOSED.lock().unwrap() = Some((pid, Instant::now()));
}

fn dialogs(window: isize) -> Vec<isize> {
    windows(&[]).into_iter().filter(|w| *w != window && owner(*w) == window && is_chromium(*w)).collect()
}

/// Answers "Leave site?" with leave: a page asks it when the job typed something there and did not save it. Its words are in the
/// language of the browser, so it is known by its form: a message box that belongs to the window. A question of the page itself does
/// not belong to it, and the one about a running download is no message box. The first of the two buttons leaves. Brave has a question of
/// its own before a window with more than one tab closes, and there the first button closes them all. When the engine is not `closing` the
/// window, only the user can have raised that one.
fn leave_page(window: isize, old: &[isize], closing: bool) -> Result<(), Stop> {
    let uia = uia()?;
    let button = uia.is(UIA_ControlTypePropertyId, UIA_ButtonControlTypeId.0)?;
    let form = |class: &str| uia.is(UIA_ClassNamePropertyId, class);
    let mut question = form("MessageBoxView")?;
    if closing {
        question = unsafe { uia.api.CreateOrCondition(&question, &form("WindowClosingConfirmDialogView")?)? };
    }
    for dialog in dialogs(window).into_iter().filter(|w| !old.contains(w)) {
        let whole = uia.window(dialog)?;
        let buttons = all(&unsafe { whole.FindAllBuildCache(TreeScope_Descendants, &button, &uia.one)? })?;
        if let ([leave, stay], Some(_)) = (&buttons[..], uia.first(&whole, &question)?) {
            // Chrome ignores every click in the first half second of the question
            sleep(seconds(0.55));
            // Meanwhile they can have been here, or a link of theirs has opened a tab: then the window stays. To count the tabs can take
            // seconds, so it comes before the last look at the user
            let stays = closing && {
                let theirs = has_theirs(window);
                known(window, |m| m.visited |= matches!(theirs, Ok(true)));
                theirs.is_err() || known(window, |m| m.visited) != Some(false)
            };
            let theirs = if closing { user_is_in(window) } else { is_busy(window) };
            if theirs {
                return Ok(()); // they answer
            }
            let answer = if stays { stay } else { leave };
            unsafe { Control::new(answer.clone(), dialog).pattern::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()? };
        }
    }
    Ok(())
}

fn place_of(window: isize) -> [[i32; 4]; 2] {
    [win::rect(window), placement(window).rcNormalPosition].map(|r| [r.left, r.top, r.right, r.bottom])
}

/// Does this with a window. When it is one of a job and stood where the job has put it, its new place is of the job too.
pub fn of_job(window: isize, work: impl FnOnce() -> Result<String, Stop>) -> Result<String, Stop> {
    let stood = known(window, |m| m.place).is_some_and(|place| stands(window, place));
    let done = work();
    if stood {
        known(window, |m| m.place = place_of(window));
    }
    done
}

/// Whether the window still stands there. A minimized one does when it would come back there.
fn stands(window: isize, place: [[i32; 4]; 2]) -> bool {
    let (now, i) = (place_of(window), usize::from(minimized(window)));
    now[i] == place[i]
}

/// How many tabs the window has. A new one has one before it tells so.
fn tabs(window: isize) -> Result<usize, Stop> {
    Ok(tabs_named(window)?.max(1))
}

/// The tabs that the window tells of, without what a page calls a tab. A page that is just changing gives an error for a moment.
fn tabs_named(window: isize) -> Result<usize, Stop> {
    let uia = uia()?;
    let tab = uia.is(UIA_ControlTypePropertyId, UIA_TabItemControlTypeId.0)?;
    let count = |root: &IUIAutomationElement| -> windows::core::Result<usize> {
        Ok(unsafe { root.FindAll(TreeScope_Descendants, &tab)?.Length()? } as usize)
    };
    let look = || -> windows::core::Result<usize> {
        Ok(count(&uia.window(window)?)?.saturating_sub(uia.page(window)?.map_or(Ok(0), |page| count(&page))?))
    };
    let start = Instant::now();
    loop {
        match look() {
            Err(_) if exists(window) && start.elapsed() < seconds(2.0) => sleep(seconds(0.05)),
            answer => return Ok(answer?),
        }
    }
}

/// Whether the user, or before them a policy, has set it to go on where they left off: their old tabs then come with the first window, and no
/// switch stops that.
fn brings_tabs_back(browser: &Browser, folder: &Path) -> bool {
    if let Some(policy) = win::policy(browser.policies, "RestoreOnStartup") {
        return matches!(policy, 1 | 6);
    }
    let setting = |profile: PathBuf| {
        let file: Value = serde_json::from_slice(&fs::read(profile.join("Secure Preferences")).ok()?).ok()?;
        // Brave does 1 as long as the user has chosen nothing. The other two folders are not for them.
        let brave = browser.window == "brave" && !profile.ends_with("System Profile") && !profile.ends_with("Guest Profile");
        file["session"]["restore_on_startup"].as_i64().or(brave.then_some(1))
    };
    // 1: the old tabs, 6: these and some pages
    fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| matches!(setting(entry.path()), Some(1 | 6)))
}

/// Whether a page is one for signing in, as far as its address says so. Some pages have their path behind "#/".
pub fn is_sign_in(address: &str) -> bool {
    let (host, path) = host_and_path(address);
    let route = address.split_once('#').map_or("", |(_, part)| part);
    let route = if route.starts_with(['/', '!']) { route.split('?').next().unwrap_or_default() } else { "" };
    // "signing-commits" and "design-inspiration" are no pages for signing in, "weblogin" is one
    let plain = |word: &str| {
        let name = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        let begins = ["design", "blog", "catalog", "analog"].iter().find_map(|start| word.strip_prefix(start));
        if name.ends_with("signing") {
            word[name.len()..].to_string()
        } else {
            begins.unwrap_or(word).to_string()
        }
    };
    let whole = (host + &path + route).to_lowercase();
    let place: String = whole.split_inclusive(|c: char| !c.is_alphanumeric()).map(plain).collect();
    // in other languages the word can also be a part of the name of an article, so there only a whole part of the path counts
    const WHOLE: &str =
        "signing-in anmelden einloggen connexion se-connecter iniciar-sesion acceder accedi entrar inloggen logga-in logowanie zaloguj";
    ["signin", "sign-in", "sign_in", "login", "log-in", "logon", "auth/authorize"].iter().any(|word| place.contains(word))
        || whole.split(['/', '.']).any(|part| WHOLE.split(' ').any(|word| word == part))
}

fn busy<T>() -> Result<T, Stop> {
    fail(format!("{BUSY}. Or use Offhandy's own window: page --open URL"))
}

impl App<'_, '_> {
    /// Opens the address in the window of this session, or in a new one.
    pub fn open(&mut self, url: &str) -> Result<(), Stop> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return self.run.wrong("FAILED: --open needs an address that starts with https://");
        }
        let Some(browser) = self.s.browser else { return fail("FAILED: --open works in a browser only") };
        let mut old = windows_of(&self.run.caller.session, browser).into_iter().find(|window| known(*window, |m| m.small) == Some(false));
        if let Some(window) = old {
            // the user can have a tab there, and the address would go into it
            if has_theirs(window)? {
                forget(window);
                old = None;
            }
        }
        let asked = old.map(dialogs).unwrap_or_default();
        let (window, was) = match old {
            Some(window) => (window, self.go_to(window, url)?),
            None => (self.new_window(browser, url)?, None),
        };
        self.s.hold = None;
        // Chrome keeps the document, and tells its old address, when only the part after the # is new.
        let document = |address: &str| address.split('#').next().map(str::to_string);
        let part = url.contains('#') && was.as_ref().is_some_and(|(_, address)| document(address) == document(url));
        let start = Instant::now();
        let address = loop {
            self.run.alive()?;
            self.keep_drawn();
            if !exists(window) {
                return fail("FAILED: the window has closed");
            }
            let page =
                self.page_now(window).filter(|page| (part || Some(page) != was.as_ref()) && !matches!(page.1.as_str(), "" | "about:blank"));
            if let Some((_, address)) = page {
                break address;
            }
            if start.elapsed() > seconds(15.0) {
                return fail(format!("FAILED: {} did not load {url} within 15 s", browser.called));
            }
            if was.is_some() && start.elapsed() > seconds(0.25) {
                let _ = leave_page(window, &asked, false);
            }
            sleep(seconds(0.01));
        };
        if address.starts_with("chrome-error:") {
            return fail(format!("FAILED: {} did not load {url} and shows an error page", browser.called));
        }
        self.s.kept = vec![(window, title(window))];
        let mut all = ALL.lock().unwrap();
        if let Some(at) = all.iter().position(|m| m.window == window) {
            let used = all.remove(at);
            all.push(used);
        }
        drop(all);
        self.keep_page(window);
        let front = in_front(window);
        known(window, |m| (m.been, m.used) = (front, false)); // it has typed only the address
        self.run.say(&format!(
            "opened {url} in {} of the user's {}",
            if was.is_some() { "the same window" } else { "a new window" },
            browser.called
        ));
        Ok(())
    }

    /// The document in a window, and its address.
    fn page_now(&self, window: isize) -> Option<(Arc<str>, String)> {
        Some((self.page_of(window).ok()??.runtime_id(), self.address(window)?))
    }

    /// Notes which page the job works in.
    fn keep_page(&self, window: isize) {
        if let (Ok(Some(page)), Ok(tabs)) = (self.page_of(window), tabs(window)) {
            known(window, |m| (m.page, m.tabs) = (Some(page.runtime_id()), tabs));
        }
    }

    /// Fails when a new tab is in front that did not come right after an action of the job: a link that the user clicks in another program can open
    /// in this window, and their page is not for the job.
    pub fn own_tab(&mut self) -> Result<(), Stop> {
        self.take_small();
        let Some(window) = self.own_window() else { return Ok(()) };
        let Ok(Some(page)) = self.page_of(window) else { return Ok(()) };
        let Some((Some(before), count)) = known(window, |m| (m.page.clone(), m.tabs)) else { return Ok(()) };
        if page.runtime_id() == before {
            return Ok(());
        }
        let act = self.s.last_act.map(|at| at.elapsed()).filter(|act| *act < seconds(5.0));
        if act.is_none() && tabs(window)? > count {
            let browser = self.s.browser.map_or("", |browser| browser.window);
            return fail(format!("FAILED: a new tab is in front in this window, and it can be one of the user, so nothing was read or done there. --open URL goes on in another window; or ask the user to close that tab, and go on with {browser}"));
        }
        self.keep_page(window);
        if act.is_some_and(|act| win::idle() > act) {
            // nobody was there who could have opened it
            known(window, |m| m.own += usize::from(m.tabs == count + 1 && !m.been));
        }
        Ok(())
    }

    /// A small window that comes after an action of the job is one of the page, and the steps go on there until it closes. The user opens
    /// theirs with tabs, or is in it, or has been in the browser since then. A page can ask its server first, so it can come after the run.
    fn take_small(&mut self) {
        let (Some(main), Some(browser)) = (self.own_window(), self.s.browser) else { return };
        let _ = self.settle();
        let acted = known(main, |m| m.acted.is_some_and(|at| at.elapsed() < seconds(60.0))) == Some(true);
        let end = Instant::now() + seconds(1.0);
        loop {
            let mut now = win::windows_of(pid_of(main));
            let known_ones = known(main, |m| m.around.clone()).unwrap_or_default();
            let new = now.iter().copied().find(|w| !known_ones.contains(w) && !has_opened(*w)).filter(|w| acted && !user_is_in(*w));
            let loads = new.is_some_and(|w| !matches!(self.page_of(w), Ok(Some(_))));
            if loads && Instant::now() < end {
                sleep(seconds(0.02));
                continue;
            }
            now.retain(|w| !loads || Some(*w) != new);
            known(main, |m| m.around = now);
            let Some(window) = new.filter(|w| !loads && tabs_named(*w).is_ok_and(|n| n == 0)) else { return };
            let session = self.run.caller.session.clone();
            ALL.lock().unwrap().push(Opened { small: true, ..Opened::new(browser, window, session) });
            self.keep_page(window);
            self.s.kept = vec![(window, title(window))];
            self.run.work_in(window);
            self.run.say(&format!(
                "note: the page has opened a small window, {}, and the next steps work there until it closes",
                quote(&title(window), 200)
            ));
            return;
        }
    }

    /// The window of the session in the browser that WINDOW names.
    pub fn own_window(&self) -> Option<isize> {
        window_of(&self.run.caller.session, self.s.browser?)
    }

    fn new_window(&mut self, browser: &'static Browser, url: &str) -> Result<isize, Stop> {
        let Browser { window: name, called, .. } = browser;
        let folder = self.run.more.iter().find_map(|a| a.strip_prefix("--user-data-dir=")).map(PathBuf::from); // only in the tests
        let folder = folder.unwrap_or_else(|| browser.profile());
        let program = browser.file().ok_or_else(|| Stop::Fail(format!("FAILED: {}", missing(name))))?;
        self.leave_desktop()?;
        // The process can change while the first window opens, and then a second session would take that window for its own. It lets go of the
        // browser first: else two runs could wait for each other.
        self.s.hold = None;
        let mut opening = self.turn(vec![OPENING])?;
        let mut chrome = running(&folder);
        if chrome != 0 {
            let pid = pid_of(chrome);
            self.hold(vec![pid])?; // first, because it can end while this waits for another session
            let closed = CLOSED.lock().unwrap().is_some_and(|(last, at)| last == pid && at.elapsed() < seconds(1.0));
            if closed && win::windows_of(pid).is_empty() {
                self.until(0.6, 0.02, |_| Ok(running(&folder) != chrome))?;
            }
            chrome = running(&folder);
        }
        if win::windows_of(pid_of(chrome)).is_empty() && brings_tabs_back(browser, &folder) {
            return fail(format!("FAILED: the user's {called} has no window, and with a new one it would open their tabs of the last time. Ask them to open {called}, or use Offhandy's own window: page --open URL"));
        }
        let mut started = false;
        loop {
            if chrome == 0 {
                (chrome, started) = (self.start_without_window(browser, &program, &folder)?, true);
            }
            self.hold(vec![pid_of(chrome)])?;
            if !works_on_desktop() {
                break;
            }
            self.s.hold = None; // the user has come back to the desktop, and the other sessions go on meanwhile
            drop(opening);
            self.leave_desktop()?;
            opening = self.turn(vec![OPENING])?;
            chrome = running(&folder); // without a window it soon ends
        }
        let pid = pid_of(chrome);
        if works_in(chrome, LOCKED) {
            return busy();
        }
        let (before, mut opens, end) = (win::windows_of(pid), (chrome, watch::opens(chrome)), Instant::now() + seconds(15.0));
        let address = ["--new-window", url];
        if started {
            self.start_by_explorer(browser, &program, &address)?;
        } else {
            let args: Vec<_> = self.run.more.iter().map(String::as_str).chain(address).map(Into::into).collect();
            start(&program, &args, None, &[], None).map_err(|e| Stop::Fail(format!("FAILED: {called} did not start: {e}")))?;
        }
        let window = loop {
            // a Chrome without a window soon ends, and when the address comes too late for it, the second one is the browser
            chrome = running(&folder);
            if chrome != 0 && chrome != opens.0 {
                opens = (chrome, watch::opens(chrome));
            }
            if let Some(new) = win::windows_of(pid_of(chrome)).into_iter().find(|w| !before.contains(w)) {
                break new;
            }
            if Instant::now() > end {
                return fail(format!("FAILED: {called} opened no new window"));
            }
            sleep(Duration::from_millis(1));
        };
        let pid = pid_of(window);
        self.hold(vec![pid])?;
        if works_in(chrome, LOCKED) {
            // the user has come in the meantime, and the new window has their keyboard: closing it gives that back
            unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
            return busy();
        }
        match self.spot() {
            Some(spot) => stand_at(window, spot),
            None => win::put_behind(window), // it can hang
        }
        ALL.lock().unwrap().push(Opened::new(browser, window, self.run.caller.session.clone()));
        self.run.work_in(window);
        Ok(window)
    }

    /// Returns the window in which it takes orders.
    fn start_without_window(&mut self, browser: &Browser, program: &Path, folder: &Path) -> Result<isize, Stop> {
        self.start_by_explorer(browser, program, &["--no-startup-window"])?;
        if !self.until(15.0, 0.002, |_| Ok(running(folder) != 0))? {
            return fail(format!("FAILED: {} did not start within 15 s", browser.called));
        }
        Ok(running(folder))
    }

    /// Starts the user's browser in such a way that its windows open without becoming the active one. Explorer is its parent as after a
    /// click of the user: what a packaged app starts, such as Claude's, sees a private copy of AppData, and there the profile has none of their sign-ins.
    fn start_by_explorer(&self, browser: &Browser, program: &Path, more: &[&str]) -> Result<(), Stop> {
        let args: Vec<_> = self.run.more.iter().map(String::as_str).chain(more.iter().copied()).map(Into::into).collect();
        let test = self.run.caller.chrome.iter().find_map(|a| a.strip_prefix("--offhandy-shell=")?.parse().ok()); // their desktop has no Explorer
        let shell = test.unwrap_or_else(|| pid_of(unsafe { GetShellWindow() } as isize));
        let wrong = |e| Stop::Fail(format!("FAILED: {} did not start: {e}", browser.called));
        let shell = unsafe { OpenProcess(PROCESS_CREATE_PROCESS, 0, shell) };
        if shell.is_null() {
            return Err(wrong(io::Error::last_os_error()));
        }
        let shell = unsafe { OwnedHandle::from_raw_handle(shell) };
        start_from(shell.as_raw_handle(), program, &args, None, &[], Some(win::SHOW_NO_ACTIVATE)).map_err(wrong)?;
        Ok(())
    }

    /// Types the address into the address bar. Returns the page that was there.
    fn go_to(&mut self, window: isize, url: &str) -> Result<Option<(Arc<str>, String)>, Stop> {
        self.hold(vec![pid_of(window)])?;
        if is_busy(window) && !shares_front(window) {
            return busy();
        }
        self.free(window)?;
        let (uia, was) = (uia()?, self.page_now(window));
        let Some((bar, in_web)) = uia.browser_bar(window)? else { return fail("FAILED: this window shows no address bar") };
        self.type_address(&Control::new(bar, window), in_web, url)?;
        Ok(Some(was.unwrap_or_default()))
    }

    /// Types it into this address bar and presses Enter. `in_web`: the bar is a field of a web page.
    pub fn type_address(&mut self, bar: &Control, in_web: bool, url: &str) -> Result<(), Stop> {
        let window = bar.window;
        if in_web {
            // with the focus alone it shows the address, but Enter mostly does nothing
            self.activate(window)?;
            let spot = self.aim(bar)?;
            self.press_at(window, spot, Press::Left)?;
            if !self.until(0.6, 0.004, |app| Ok(app.focused(bar)))? {
                return fail("FAILED: the address bar was clicked, but does not take the focus, so nothing was opened");
            }
        } else {
            self.focus(bar)?;
        }
        let value = bar.pattern::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
        let address = url.into();
        self.act(bar, move || unsafe { value.SetValue(&address) })?;
        // The bar can show it a moment later, and with the rest of an address that the user often opens. In a web page that rest comes later still,
        // and Enter would open it, so the address has to stand there alone for a moment.
        let rest = seconds(if in_web { 0.15 } else { 0.0 });
        let (mut shown, mut since) = (String::new(), Instant::now());
        let alone = self.until(2.0, 0.004, |app| {
            let now = app.text_of(bar)?;
            if now != shown {
                (shown, since) = (now, Instant::now());
            }
            if since.elapsed() < rest || in_web && !app.focused(bar) {
                return Ok(false);
            }
            if shown != url && shown.starts_with(url) {
                app.key(window, "delete")?;
                since = Instant::now();
            }
            Ok(shown == url)
        })?;
        if !alone {
            return fail("FAILED: the address bar does not take this address, so nothing was opened");
        }
        self.mark(QUIET);
        self.key(window, "enter")
    }

    /// Nothing types on a page for signing in, also not a name, and nothing on a page that does not tell its address: a busy one
    /// does not for a moment. It counts for each window of a browser, also when WINDOW is its title.
    pub fn no_sign_in(&mut self, step: &str) -> Result<(), Stop> {
        if !matches!(step, "set" | "type" | "enter" | "key") {
            return Ok(());
        }
        for window in self.windows()?.into_iter().filter(|w| is_chrome(*w) && owner(*w) == *w) {
            let mut address = String::new();
            self.until(3.0, 0.02, |app| {
                address = app.address(window).unwrap_or_default();
                Ok(!address.is_empty() || !exists(window))
            })?;
            if is_sign_in(&address) {
                return fail(SIGN_IN);
            }
            if address.is_empty() && exists(window) {
                return fail("FAILED: the page does not tell its address, so nothing was typed");
            }
        }
        Ok(())
    }

    /// The same for the page around a control and the pages around that: a frame in a page is a page too.
    pub fn no_sign_in_around(&self, c: &Control) -> Result<(), Stop> {
        if is_chrome(c.window) && addresses(c)?.iter().any(|address| is_sign_in(address)) {
            return fail("REFUSED: this is a frame for signing in, and only the user fills it in");
        }
        Ok(())
    }

    /// Tells the caller when the user has to sign in.
    pub fn tell_sign_in(&mut self) {
        let (Some(browser), Some(window)) = (self.s.browser, self.own_window()) else { return };
        let secret = || -> Result<bool, Stop> {
            let uia = uia()?;
            let page = self.page_of(window)?;
            Ok(page.map_or(Ok(None), |page| uia.first(&page.e, &uia.is(UIA_IsPasswordPropertyId, true)?))?.is_some())
        };
        if is_sign_in(&self.address(window).unwrap_or_default()) || secret().unwrap_or(false) {
            self.run.say(&format!("note: this page has a password field or the address of a sign-in page. When it wants a sign-in, ask the user to do that in this window, and then go on with {}", browser.window));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_tabs_come_back_by_choice_and_in_brave_without_one() {
        let folder = std::env::temp_dir().join(format!("offhandy-tabs-{}", std::process::id()));
        let back = |window: &str| brings_tabs_back(browser(window).unwrap(), &folder);
        assert!(!back("brave"), "before its first start");
        for (profile, file, chrome, brave) in [
            ("System Profile", "{}", false, false),
            ("Default", r#"{"session":{"restore_on_startup":5}}"#, false, false),
            ("Default", "{}", false, true),
            ("Default", r#"{"session":{"restore_on_startup":1}}"#, true, true),
        ] {
            fs::create_dir_all(folder.join(profile)).unwrap();
            fs::write(folder.join(profile).join("Secure Preferences"), file).unwrap();
            assert_eq!((back("chrome"), back("brave")), (chrome, brave), "{profile}: {file}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_page_for_signing_in_is_known_by_its_address() {
        for (address, is) in [
            ("https://login.example.com/", true),
            ("https://example.com/en/Sign-In?next=/", true),
            ("https://example.com/#/login?next=/", true),
            ("https://example.com/de/anmelden.html", true),
            ("https://example.com/fr/connexion-internet", false),
            ("https://example.com/news?from=login", false),
            ("https://example.com/news#login", false),
            ("https://example.com/author/", false),
            ("https://example.com/", false),
            ("https://example.com/signing-commits", false),
            ("https://account.example.com/signing-in?next=/", true),
            ("https://designinspiration.com/", false),
            ("https://example.com/design-inspiration/blog-insights", false),
            ("https://example.com/assigning-issues?a=1", false),
            ("https://weblogin.example.edu/", true),
            ("https://example.com/auth/signInGoogle", true),
            ("https://example.com/bloglogin", true),
        ] {
            assert_eq!(is_sign_in(address), is, "{address}");
        }
    }

    #[test]
    fn the_profile_of_the_user_is_not_ours() {
        let theirs = browser("chrome").unwrap().profile();
        assert!(is_users_profile(&theirs) && is_users_profile(&theirs.join("Default")) && is_users_profile(theirs.parent().unwrap()));
        assert!(!is_users_profile(&std::env::temp_dir().join("offhandy")));
    }
}
