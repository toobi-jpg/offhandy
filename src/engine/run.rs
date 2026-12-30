//! One run of the client: its steps in order, what it says, and what the user sees of it.

use crate::engine::app::browsers::{self, Browser};
use crate::engine::app::remembered;
use crate::engine::app::worked::{self, Used, Work};
use crate::engine::args::{self, Job, Where};
use crate::engine::cdp::{Chrome, Fault};
use crate::engine::faults::{self, Noticed};
use crate::engine::page::{Acted, Control, Tree};
use crate::engine::steps::{lines_of, Place};
use crate::engine::tabs::{time, Page, CLOSE_AFTER, LASTS};
use crate::engine::text::{cut, host_and_path, norm, nth, quote};
use crate::engine::theirs::{door, Their};
use crate::engine::wait::Old;
use crate::engine::{app, clipboard, notes, pictures, split, watch, win};
use crate::hands::Hands;
use crate::name;
use crate::settings;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Weak};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;

pub struct Engine {
    /// The folder of the notes and the list of faults.
    pub home: PathBuf,
    pub downloads: PathBuf,
    pub chrome: Mutex<Option<Arc<Chrome>>>,
    /// The browsers of the user, in the order of `BROWSERS`.
    pub theirs: [Their; 3],
    /// The normal Chrome in which the user signs in.
    pub sign_in: Mutex<Option<OwnedHandle>>,
    pub opening: Mutex<()>,
    pub sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    pub busy: AtomicUsize,
    pub last_run: Mutex<Instant>,
    /// The real mouse and keyboard, for `offhandy hands`.
    pub hands: Mutex<Hands>,
    pub view: Sender<String>,
    pub count: AtomicU64,
}

/// What stays of a session between its runs.
#[derive(Default)]
pub struct Session {
    /// The windows in which the live view showed steps of this job.
    shown: Vec<isize>,
    pub pages: Vec<Page>,
    /// The pages in the browsers of the user, by WINDOW, and what `moved` is there. See `turn_to`.
    pub theirs: HashMap<&'static str, (Vec<Page>, bool)>,
    /// The controls that have a number, for --click @12: a number stays the same for as long as the page keeps the control.
    pub numbers: Vec<((Arc<str>, i64), String)>,
    /// Where they stood when the output named them.
    pub places: HashMap<usize, Place>,
    /// The sites and apps whose notes this job has seen.
    noted: HashSet<String>,
    /// When its last run has ended.
    pub last_run: Option<Instant>,
    /// The window in use has closed, but nobody ended the job, so "page" is another one now. The next run says it.
    pub moved: bool,
    /// What became of its downloads after the last run. The next one says it.
    pub news: Vec<String>,
    pub app: app::Kept,
    /// --where counts until the job is done.
    place: Option<Where>,
    /// What this job has done in each app, by its heading in the notes.
    pub work: HashMap<String, Work>,
}

/// Why a run stops.
pub enum Stop {
    Fail(String),
    /// A --wait saw none of its texts. For --every that is no fault: it looks again later.
    NotYet(String),
    /// The page has replaced the control or itself, and nothing was sent to it.
    Lost(String),
    /// Something covers the control, and nothing was sent.
    Covered(String),
    /// The page shows an alert() or another dialog.
    Dialog,
}

pub fn fail<T>(text: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Fail(text.into()))
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        match fault {
            Fault::Lost(why) => Stop::Lost(why),
            Fault::Dialog => Stop::Dialog,
            Fault::Slow => Stop::Fail("FAILED: the page does not answer; a script in it may hang".into()),
            Fault::Unguarded => {
                Stop::Fail("FAILED: Chrome did not confirm that no file dialog of Windows can open, so the step sent nothing".into())
            }
            Fault::Closed => Stop::Fail("FAILED: Offhandy's Chrome has ended; start again with --open URL".into()),
            Fault::Parted => Stop::Fail("FAILED: the connection to the user's browser has ended: they have closed it, or switched off remote debugging. Its page is not known any more, so begin again with --open URL after the name of the browser".into()),
        }
    }
}

pub struct Caller<'a> {
    pub pipe: &'a File,
    pub session: String,
    pub chrome: Vec<String>,
    /// They take a picture in the answer. Others get the path of its file.
    pub pictures: bool,
}

impl Caller<'_> {
    /// The process that asks.
    pub fn pid(&self) -> u32 {
        let mut pid = 0;
        unsafe { GetNamedPipeClientProcessId(self.pipe.as_raw_handle(), &mut pid) };
        pid
    }

    /// Where the caller finds a picture: in the answer, or in its file.
    pub fn picture(&self, file: &Path) -> String {
        match self.pictures.then(|| pictures::take(file)).flatten() {
            Some(picture) => {
                say(self.pipe, "picture", &picture);
                "in this answer".into()
            }
            None => file.display().to_string(),
        }
    }
}

pub struct Run<'a> {
    pub engine: &'a Engine,
    pub session: &'a mut Session,
    pub caller: &'a Caller<'a>,
    pub chrome: Option<Arc<Chrome>>,
    /// The browser of the user in which this run works over DevTools.
    pub theirs: Option<&'static Browser>,
    pub more: Vec<String>,
    pub acted: Option<Acted>,
    /// When the last action on the page began.
    pub since: Instant,
    pub old: Old,
    /// The kind of the first control that the step has found.
    used: Option<&'static str>,
    /// All controls that the step has found.
    pub targets: Vec<Used>,
    /// The steps in an app that went through, without anything private.
    pub worked: Vec<String>,
    /// When the step began to work: what it waited before for its control does not make it a slow one.
    pub began: Instant,
    /// The last look for a control.
    pub looked: Instant,
    /// What was on the page when a step found its control. The list that it opens is new then.
    pub seen: Vec<Control>,
    faults: Vec<Noticed>,
    /// The heading in the notes, when it was looked up at the end of the run.
    pub topic: Option<String>,
    /// A page was just opened and nobody has looked at it yet.
    pub opened: bool,
    /// A step has led to another page and nobody has looked at it yet.
    pub turned: bool,
    /// When the last text was typed that a script of the page could hear.
    pub typed: Option<Instant>,
    /// The step has sent something to the page, a click, a key, text or a value, so it must not run a second time.
    pub sent: Cell<bool>,
    pub last_tree: RefCell<Option<Tree>>,
    /// Whether each frame of the page has answered when it was read last.
    pub whole: Cell<bool>,
    /// What stands for an element of a document in the questions to page.js. Another site can have the same numbers of elements, but its
    /// documents have names of their own.
    pub objects: RefCell<HashMap<(Arc<str>, i64), String>>,
    /// No script of the page could hear what was typed last.
    pub unheard: bool,
    /// The run has only looked until now, so nothing that it did can still bring a control.
    pub only_looked: bool,
    /// The run has only looked and filled fields, so nothing that it did can still bring a second control with the same name.
    pub only_filled: bool,
    /// The state of the clipboard before the first action, when a --clipboard after it shows what the actions have copied.
    pub copied: Option<u32>,
    /// Why --every does not look again when this look has failed.
    pub ends: Option<&'static str>,
    /// The number of the steps up to the last one that has clicked or typed. No later look of --every does them again.
    behind: usize,
    /// Tells the page that this run with --every looks at from those of other runs.
    pub watch: Weak<()>,
    /// The root of the page that "page" still means after this run, which has worked in another one.
    pub beside: Option<String>,
    /// The lines of a look of --every, which only the last look says.
    pub lines: Option<Vec<String>>,
    pub visible: bool,
    pub place: Where,
    /// The user has not switched off the live view.
    pub view: bool,
    /// It has a card with the steps.
    pub listed: bool,
    /// Set while the run works in the windows of an app.
    pub app: Option<app::State>,
    /// The app that --start has opened or found. The next looks of --every go on in it and start nothing again.
    pub started: Option<app::State>,
    job: Value,
    step: u64,
}

/// Seconds: a longer wait is not computer use any more, and it would hold up the other runs of the session.
const LONGEST: f64 = 120.0;
/// A step that takes longer goes to the list of faults.
const SLOW: Duration = Duration::from_secs(3);
pub const ACTIONS: [&str; 12] = ["click", "right", "double", "tap", "hover", "drag", "scroll", "set", "type", "enter", "key", "size"];
/// The kinds that are an entry of a list, a menu, a table or a tree.
pub const ENTRIES: [&str; 4] = ["ListItem", "MenuItem", "DataItem", "TreeItem"];
/// They change nothing.
const LOOKS: [&str; 6] = ["list", "read", "look", "save", "wait", "gone"];
/// They go to another page.
pub const LOADS: [&str; 6] = ["open", "new", "back", "forward", "reload", "tab"];
const CHANGED: &str = "this look can have changed something";

/// So long after its last run a job is over, also without --done: the next one can come from another request of the user.
const OVER: Duration = Duration::from_secs(600);

const ASK: &str = "ASK THE USER FIRST: nothing was done yet, because they have not chosen where Offhandy works. Ask them now, once, with your \
     question tool if you have one: \"Where should Offhandy work?\"\n\
     - Auto (Recommended): minimized apps stay minimized, other windows go to the side screen, where you can watch\n\
     - Background: nothing on your screens moves\n\
     - In front: the window comes up where you see it, and your keyboard stays yours\n\
     Save the answer with offhandy config where auto (or background, front), in the tool as \"config\", \"where\", \"auto\". Then run the same \
     steps again. When nobody can answer now, as in a scheduled job or a subagent, do not ask: run them again, and auto counts this time";

/// Whether the user is to choose first. Each conversation hears it once, also when agents with --as work there, and only before a window can move.
fn asks_where(caller: &Caller, job: &Job, session: &Mutex<Session>) -> bool {
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let moves = job.steps.iter().any(|(step, _)| ACTIONS.contains(step) || matches!(*step, "open" | "new" | "start"));
    let off = name::TEST_HOOKS && !caller.chrome.iter().any(|a| a == "--offhandy-asks"); // the tests have no user
    if !moves || off || caller.session.is_empty() || job.place.is_some() || settings::is_chosen("where") {
        return false;
    }
    if session.lock().unwrap_or_else(|e| e.into_inner()).place.is_some() {
        return false;
    }
    let (conversation, mut asked) = (caller.session.split(' ').next().unwrap_or("").to_string(), ASKED.lock().unwrap());
    let new = !asked.contains(&conversation);
    if new {
        asked.push(conversation);
    }
    new
}

fn next(engine: &Engine) -> u64 {
    engine.count.fetch_add(1, Ordering::Relaxed)
}

/// Runs the steps and returns what went wrong.
pub fn work(
    engine: &Engine,
    session: &Arc<Mutex<Session>>,
    caller: &Caller,
    argv: &[String],
    faults: &mut Vec<Noticed>,
) -> Result<(), String> {
    let job = args::parse(argv).map_err(|e| format!("FAILED: {e}. offhandy --help shows the steps"))?;
    let about_faults = match (&job.window, &job.steps[..]) {
        _ if job.done || job.close || job.every.is_some() => None,
        (None, [("faults", _)]) => Some(faults::open(&engine.home)),
        (None, [("fixed", v)]) => Some(faults::fixed(&engine.home, &v[0], &v[1])),
        (None, [("fault", v)]) => {
            let saved = settings::learning().and_then(|()| faults::report_about(&engine.home, &v[0]));
            Some(saved.map_err(|why| format!("FAILED: the fault is not saved: {why}")))
        }
        (_, steps) if steps.iter().any(|(step, _)| matches!(*step, "faults" | "fixed")) => {
            Some(Err("FAILED: --faults and --fixed stand alone".into()))
        }
        _ => None,
    };
    if let Some(answer) = about_faults {
        return answer.map(|text| say(caller.pipe, "out", &text));
    }
    let hidden = caller.chrome.iter().any(|a| a == "--offhandy-hidden"); // only for the tests, as all that begins with --offhandy-
    let test = |name: &str| caller.chrome.iter().find_map(|a| a.strip_prefix(name)?.parse::<u64>().ok());
    *win::TEST_USER.lock().unwrap() = test("--offhandy-front=").map(|window| {
        let typed = test("--offhandy-typed=")
            .and_then(|ms| Instant::now().checked_sub(Duration::from_millis(ms)))
            .or(test("--offhandy-types=").map(|s| Instant::now() + Duration::from_secs(s))); // goes on so long
        (window as isize, test("--offhandy-idle=").unwrap_or(0), test("--offhandy-key=").is_some(), typed)
    });
    win::TEST_FULL.store(test("--offhandy-full=").is_some(), Ordering::SeqCst);
    win::TEST_ONE.store(test("--offhandy-one-screen=").is_some(), Ordering::SeqCst);
    if asks_where(caller, &job, session) {
        return Err(ASK.into());
    }
    let (mut old, mut started, mut copied, watch, mut watching) = (Old::default(), None, None, Arc::new(()), false);
    let mut one = |job: &Job, visible: bool, lines: Option<Vec<String>>| {
        let mut session = session.lock().unwrap_or_else(|e| e.into_inner());
        engine.busy.fetch_add(1, Ordering::SeqCst);
        if session.last_run.is_some_and(|last| last.elapsed() > OVER) {
            session.place = None;
        }
        session.place = job.place.or(session.place);
        let place = session.place.or_else(|| Where::of(&settings::get("where"))).unwrap_or(Where::Auto);
        *split::LAST.lock().unwrap() = place;
        let there = there(engine, &session, caller, job);
        let mut job = job.clone();
        if let Some(browser) = there {
            session.turn_to(browser);
            job.window = Some("page".into()); // from here on all is as in Offhandy's Chrome
        }
        // the next looks have a page for themselves: other runs can have opened theirs since then
        let others = watching.then(|| session.only_watched(&Arc::downgrade(&watch)));
        let mut run = Run {
            engine,
            session: &mut session,
            caller,
            chrome: None,
            theirs: there,
            more: caller.chrome.iter().filter(|a| !a.starts_with("--offhandy-")).cloned().collect(),
            acted: None,
            since: Instant::now(),
            old: std::mem::take(&mut old), // with --every the last action can be one of an earlier look
            used: None,
            targets: Vec::new(),
            worked: Vec::new(),
            began: Instant::now(),
            looked: Instant::now(),
            seen: Vec::new(),
            faults: Vec::new(),
            topic: None,
            opened: false,
            turned: false,
            typed: None,
            sent: Cell::new(false),
            last_tree: RefCell::default(),
            whole: Cell::new(true),
            unheard: false,
            objects: RefCell::default(),
            only_looked: true,
            only_filled: true,
            copied: copied.take(),
            ends: None,
            behind: 0,
            watch: Arc::downgrade(&watch),
            beside: None,
            lines,
            visible: visible && !hidden,
            place,
            view: visible && !hidden && settings::get("view") == "on",
            listed: settings::get("steps") == "on",
            app: None,
            started: started.take(),
            job: format!("run {}", next(engine)).into(),
            step: 0,
        };
        let result = run.run(&job);
        let failed = !matches!(result, Ok(()) | Err(Stop::NotYet(_)));
        // also when it fails before the first step, between two or after the last one, else the live view works on for ever at this window
        if (run.step > 0 || run.job.is_number()) && (failed || result.is_err() && run.lines.is_none()) {
            run.tell_view(json!({"op": "rest", "state": "stopped", "text": ""}));
        }
        let (lines, ends, mut rest) = (run.lines.take(), run.ends.or((failed && run.behind > 0).then_some(CHANGED)), run.rest(&job));
        let beside = run.beside.take();
        (old, started, copied) = (run.old, run.started, run.copied);
        if !job.steps.is_empty() {
            *faults = run.faults; // with --every those of the last look, as its lines
        }
        watching |= session.pages.iter().any(|page| page.watch.by(&Arc::downgrade(&watch)));
        if let Some(at) = beside.and_then(|root| session.pages.iter().position(|page| page.root == root)) {
            let page = session.pages.remove(at);
            session.pages.push(page);
        }
        if let Some((at, others)) = others {
            let own = std::mem::replace(&mut session.pages, others);
            session.pages.splice(at..at, own);
        }
        if let Some(browser) = there {
            session.turn_to(browser);
            rest.window = Some(browser.window.into());
        }
        if result.is_ok() && (job.done || job.close) {
            session.place = None;
        }
        session.last_run = Some(Instant::now());
        app::used(&caller.session);
        engine.busy.fetch_sub(1, Ordering::SeqCst);
        *engine.last_run.lock().unwrap() = Instant::now();
        (result, lines, ends, rest)
    };
    let Some((pause, minutes)) = job.every else {
        let (_run, other) = at_work(&caller.session);
        if other {
            say(caller.pipe, "out", SHARED);
        }
        return one(&job, true, None).0.map_err(|stop| stop.text());
    };

    // --every: the same steps again and again until their --wait sees one of its texts, but those up to a click only once. Between two
    // looks other runs of the session can work. Only the first look is shown to the user.
    let mut look = Job { every: None, done: false, close: false, ..job.clone() };
    let (start, mut looks, mut misses) = (Instant::now(), 0, 0);
    let end = start + Duration::from_secs_f64(60.0 * minutes.min(1e6));
    loop {
        looks += 1;
        let (result, lines, ends, rest) = one(&look, looks == 1, Some(Vec::new()));
        look = rest;
        misses = if matches!(result, Err(Stop::NotYet(_))) { 0 } else { misses + 1 }; // a site can fail once in half an hour
        let stop = result.err().map(|stop| stop.text());
        let begins = |word: &str| stop.as_ref().is_some_and(|text| text.starts_with(word));
        let (stopped, refused) = (begins("STOPPED"), begins("REFUSED")); // the whole window too, before the first step
        let ends = ends.or(refused.then_some(NO_USE));
        let over = Instant::now() + Duration::from_secs_f64(pause.min(1e6)) > end;
        if ends.is_some() || stop.is_none() || stopped || misses > 2 || over {
            for line in lines.unwrap_or_default() {
                say(caller.pipe, "out", &line);
            }
            if stop.is_none() && (job.done || job.close) {
                one(&Job { steps: Vec::new(), every: job.every, done: job.done, close: job.close, ..look }, false, None)
                    .0
                    .map_err(|stop| stop.text())?;
            }
            let minutes = start.elapsed().as_secs() / 60;
            return match stop {
                Some(text) => {
                    let why = ends.map(|why| format!("; --every ends here, because {why}")).unwrap_or_default();
                    Err(format!("{text} (look {looks}, after {minutes} minutes{why})"))
                }
                None => {
                    let waits = job.steps.iter().any(|(step, _)| matches!(*step, "wait" | "gone"));
                    let why = "note: --every looks again only until its --wait sees a text. There is no --wait here, so it ends at";
                    say(caller.pipe, "out", &format!("{} look {looks}", if waits { "seen at" } else { why }));
                    Ok(())
                }
            };
        }
        let again = Instant::now() + Duration::from_secs_f64(pause.min(1e6));
        while Instant::now() < again && win::connected(caller.pipe) {
            sleep(Duration::from_millis(250));
        }
        if !win::connected(caller.pipe) {
            return Err(GONE.into());
        }
    }
}

/// The browser of the user in which this job works over DevTools: where its page is open, and for --open where remote debugging is on.
fn there(engine: &Engine, session: &Session, caller: &Caller, job: &Job) -> Option<&'static Browser> {
    let chosen = in_chosen(session, &caller.session, job);
    let browser = browsers::browser(chosen.as_ref().unwrap_or(job).window.as_deref()?)?;
    match job.steps.first() {
        Some(("sign-in", _)) => None,
        Some(("open" | "new", _)) => {
            (engine.chrome_of(Some(browser)).is_some() || door(browser, &caller.chrome).is_some()).then_some(browser)
        }
        _ => (session.has_in(browser) && engine.chrome_of(Some(browser)).is_some()).then_some(browser),
    }
}

/// The job by the setting `browser`: without a WINDOW --open works in that browser of the user, and "page" is then the window there. A
/// session that has a page in Offhandy's own window goes on in that one, and "page" with an address always means that one.
fn in_chosen(session: &Session, name: &str, job: &Job) -> Option<Job> {
    let opens = job.steps.first().is_some_and(|(step, _)| matches!(*step, "open" | "new"));
    let fits = match job.window.as_deref() {
        None => opens && job.steps[0].0 == "open",
        window => !opens && window == Some("page"),
    };
    if !fits || session.pages.iter().any(|page| page.close_at.is_none()) {
        return None;
    }
    let browser = browsers::browser(&settings::get("browser"))?;
    let there = opens || session.has_in(browser) || browsers::window_of(name, browser).is_some();
    there.then(|| Job { window: Some(browser.window.into()), ..job.clone() })
}

pub const GONE: &str = "the caller has gone";
pub const NOTHING_OPEN: &str =
    "note: this session has no page open, so nothing was closed. --close after the name of an app closes its window: offhandy \"Notepad\" --close";
const NO_USE: &str = "the next look would be refused too";
const SHARED: &str =
    "another run of this session is still at work, so this one waits for it. When two agents work at the same time, each one \
     begins its lines with a name of its own, --as NAME, and gets a page of its own";

/// Counts a run as at work for as long as the first value lives, and tells whether another one of its session is. Those with --every do not
/// count: between two looks they leave the session to others.
fn at_work(session: &str) -> (Arc<()>, bool) {
    static RUNS: Mutex<Vec<(String, Weak<()>)>> = Mutex::new(Vec::new());
    let (run, mut runs) = (Arc::new(()), RUNS.lock().unwrap());
    runs.retain(|(_, run)| run.strong_count() > 0);
    let other = runs.iter().any(|(of, _)| of == session);
    runs.push((session.into(), Arc::downgrade(&run)));
    (run, other)
}

/// Sends a text to the caller. When they have gone, `alive` notices it.
pub fn say(mut pipe: &File, kind: &str, text: &str) {
    let _ = pipe.write_all((json!({kind: text}).to_string() + "\n").as_bytes());
}

impl Stop {
    pub fn text(&self) -> String {
        match self {
            Stop::Fail(text) | Stop::NotYet(text) | Stop::Covered(text) => text.clone(),
            Stop::Lost(why) => format!("FAILED: {why}"),
            Stop::Dialog => "FAILED: the page shows a dialog".into(),
        }
    }
}

impl Session {
    fn has_in(&self, browser: &Browser) -> bool {
        self.theirs.get(browser.window).is_some_and(|(pages, _)| !pages.is_empty())
    }
}

impl Run<'_> {
    pub fn say(&mut self, text: &str) {
        match &mut self.lines {
            Some(lines) => lines.push(text.to_string()),
            None => say(self.caller.pipe, "out", text),
        }
    }

    /// Says at once what no later look of --every would say again.
    pub fn tell(&self, text: &str) {
        say(self.caller.pipe, "out", text);
    }

    /// An error in the words of the call. No later look of --every can do better.
    pub fn wrong<T>(&mut self, text: &str) -> Result<T, Stop> {
        self.ends = Some("the next look would fail too");
        fail(text)
    }

    /// What is left for the next look of --every: no click happens twice, so that one goes on behind the last click, in the same page or app.
    fn rest(&self, job: &Job) -> Job {
        let mut rest = self.in_chosen(job).unwrap_or(job.clone()); // without its --open nothing would tell the browser
        if self.page().is_some_and(|page| page.watch.by(&self.watch)) {
            rest.window = Some("page".into()); // its title can be another one now
            rest.steps.iter_mut().filter(|(step, _)| *step == "new").for_each(|(step, _)| *step = "open");
        }
        let start = self.started.is_some() && rest.steps.first().is_some_and(|(step, _)| *step == "start");
        rest.steps.drain(..self.behind.max(start.into()));
        rest
    }

    /// Gives the caller the picture of a --look, and its size: some programs make a picture smaller before their model sees it. Of a run with --every only the last look says something, so there it stays a file.
    pub fn say_picture(&mut self, what: &str, [w, h]: [u32; 2], file: &Path) {
        let place = if self.lines.is_none() { self.caller.picture(file) } else { file.display().to_string() };
        self.say(&format!("picture of the {what}: {place} (--click \"X,Y\" clicks at a place in it; it is {w} x {h})"));
    }

    /// Stops the run when the caller has gone, for example because the user stopped it.
    pub fn alive(&self) -> Result<(), Stop> {
        if win::connected(self.caller.pipe) {
            Ok(())
        } else {
            fail(GONE)
        }
    }

    // ---------------------------------------------------------------- what the user sees

    fn tell_view(&self, mut message: Value) {
        if self.view {
            message["job"] = self.job.clone();
            message["steps"] = self.listed.into();
            let _ = self.engine.view.send(message.to_string() + "\n");
        }
    }

    /// The steps for whoever shows them in the chat, as the plugin does in Claude Code. It asks for them with a file for this session, and takes that
    /// away after the call.
    fn tell_chat(&self, steps: &[(&'static str, Vec<String>)], at: usize, state: &str) {
        let name = self.caller.session.replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
        let file = self.engine.home.join("live").join(name + ".json");
        if !file.is_file() {
            return;
        }
        let line = |(i, (step, values)): (usize, &(&'static str, Vec<String>))| {
            let (verb, about) = self.words(step, values);
            json!({"text": format!("{verb} {about}"), "state": if i < at { "done" } else if i == at { state } else { "waits" }})
        };
        let _ = std::fs::write(file, Value::from_iter(steps.iter().enumerate().map(line)).to_string());
    }

    pub fn show_window(&mut self) {
        if let Some(window) = self.tab().map(|tab| tab.window) {
            self.work_in(window);
        }
    }

    /// From here on the steps belong to this window. Before that they had none: it was not open yet.
    pub fn work_in(&mut self, window: isize) {
        if self.job != window {
            self.tell_view(json!({"op": "move", "to": window}));
            self.job = window.into();
        }
        if !self.session.shown.contains(&window) {
            self.session.shown.push(window);
        }
        self.tell_view(json!({"op": "job", "window": window}));
    }

    /// Shows the control that the step uses. The rectangle is in the page's own pixels.
    pub fn show_rect(&self, rect: [f64; 4]) {
        if !self.view || self.is_behind() {
            return;
        }
        let Some((area, sid)) = self.tab().and_then(|tab| Some((win::page_rect(tab.window)?, &tab.sid))) else { return };
        let width = self.ask_main(sid, "innerWidth").ok().and_then(|w| w.as_f64()).filter(|w| *w > 0.0);
        let scale = width.map_or(1.0, |w| (area.right - area.left) as f64 / w);
        let [l, t, r, b] = rect.map(|v| (v * scale) as i32);
        self.show_place([area.left + l, area.top + t, area.left + r, area.top + b], false);
    }

    /// The same for a place on the screen.
    pub fn show_place(&self, rect: [i32; 4], scrolled: bool) {
        self.tell_view(json!({"op": "rect", "n": self.step, "rect": rect, "scrolled": scrolled}));
    }

    /// The step as the user reads it on the card: the verb, and what it is about.
    fn words(&self, step: &str, values: &[String]) -> (&'static str, String) {
        let mut name = cut(&values[0], 90);
        if let Some((before, _)) = nth(&name) {
            name = before.to_string();
        }
        if let Some(n) = name.strip_prefix('@').and_then(|n| n.parse::<usize>().ok()) {
            let known = self.session.numbers.get(n.wrapping_sub(1)).map(|(_, name)| cut(name, 90));
            name = known.filter(|n| !n.is_empty()).unwrap_or("a control without a name".into());
        }
        let value = || cut(values.last().map_or("", String::as_str), 90);
        let here = if self.app.is_some() { "the window" } else { "the page" };
        match step {
            "open" | "new" | "sign-in" => {
                let (host, path) = host_and_path(&values[0]);
                (if step == "sign-in" { "Sign in at" } else { "Open" }, cut(&format!("{host}{}", if path == "/" { "" } else { &path }), 90))
            }
            "back" => ("Go", "back".into()),
            "forward" => ("Go", "forward".into()),
            "reload" => ("Load", "the page again".into()),
            "tab" => ("Go to the tab", name),
            "wait" | "gone" => {
                let texts: Vec<_> = values[0].split('|').map(str::trim).filter(|t| !t.is_empty() && !t.starts_with('!')).collect();
                (
                    if step == "wait" { "Wait for" } else { "Wait for the end of" },
                    if texts.is_empty() { here.into() } else { cut(&texts.join(" or "), 90) },
                )
            }
            "start" => ("Start", name),
            "front" => ("Bring to the front", here.into()),
            "close" => ("Close", "the window".into()),
            "read" => ("Read", format!("the text of {here}")),
            "look" => ("Look at", here.into()),
            "list" => match values.iter().filter(|v| !v.is_empty()).map(|v| cut(v, 90)).collect::<Vec<_>>() {
                texts if texts.is_empty() => ("Read", here.into()),
                texts => ("Look for", texts.join(", ")),
            },
            "click" | "tap" => ("Click", name),
            "right" => ("Right-click", name),
            "double" => ("Double-click", name),
            "hover" => ("Rest on", name),
            "drag" => ("Drag", format!("{name} \u{2192} {}", value())),
            "scroll" => ("Scroll", if values.len() > 1 { format!("{name} \u{2192} {}", value()) } else { name }),
            "save" => ("Save", "the page as a file".into()),
            "key" => ("Press", format!("{} in {name}", value())),
            "size" => ("Set", format!("the window \u{2192} {name}")),
            "note" | "fault" => ("Save", format!("a {step}")),
            "clipboard" if values[0].is_empty() => ("Read", "the clipboard".into()),
            "clipboard" => ("Put", "a text into the clipboard".into()), // it can be private
            "set" => ("Set", format!("{name} \u{2192} {}", value())),
            _ => ("Type in", format!("{name} \u{2192} {}", value())),
        }
    }

    // ---------------------------------------------------------------- notes

    fn ask_top(&self, code: &str) -> String {
        let answer = self.sid().and_then(|sid| self.ask_main(&sid, code)).unwrap_or_default();
        answer.as_str().unwrap_or("").to_string()
    }

    /// The heading in the notes: the site of the page, or the app.
    pub fn site(&mut self) -> String {
        if let Some(topic) = self.app(|app| app.topic()) {
            return topic;
        }
        let url = Some(self.ask_top("location.href")).filter(|url| url.starts_with("http")).unwrap_or_default();
        Some(host_and_path(&url).0).filter(|host| !host.is_empty()).unwrap_or("chrome".into())
    }

    /// Only once in a job: from then on the caller knows them.
    pub fn show_notes(&mut self) {
        let site = self.site();
        self.topic = Some(site.clone());
        if !self.session.noted.insert(site.clone()) {
            return;
        }
        if settings::learning().is_ok() {
            let text = match notes::text(&self.engine.home.join("notes.md"), &site) {
                // in an app Offhandy keeps the steps by itself
                Ok(text) if text.is_empty() && self.app(|app| app.is_app()) != Some(true) => format!(
                    "no notes about {site} yet: when the job is done, save the shortest steps that worked with --note \"JOB: STEPS\""
                ),
                text => text.unwrap_or_else(|why| format!("note: no notes now: {why}")),
            };
            if !text.is_empty() {
                self.tell(&text);
            }
            let places = remembered::names(&remembered::file(&self.engine.home), &site);
            if !places.is_empty() {
                self.tell(&format!("remembered places in {site}, for --click, --double and --right: {}", places.join(", ")));
            }
        }
    }

    fn keep(&self, step: &str, topic: &str, text: &str) -> Result<String, String> {
        let home = &self.engine.home;
        let kept = settings::learning().and_then(|()| match step {
            "note" => {
                let name = text.trim().strip_suffix(':').filter(|name| remembered::forget(&remembered::file(home), topic, name));
                let saved = notes::save(&home.join("notes.md"), topic, text)?;
                Ok(name.map_or(String::new(), |name| format!("place in {topic} deleted: {name}; ")) + &saved)
            }
            _ => faults::report(home, topic, text),
        });
        kept.map_err(|why| format!("the {step} is not saved: {why}"))
    }

    /// --note and --fault. The job goes on without them.
    pub fn save(&mut self, step: &str, topic: &str, text: &str) -> Result<(), Stop> {
        let text = self.keep(step, topic, text).unwrap_or_else(|why| format!("note: {why}"));
        self.say(&text);
        Ok(())
    }

    // ---------------------------------------------------------------- the list of faults

    /// The step uses a control of this kind, or the entry of a menu with this path. The name does not go into the list of faults: it is a text of
    /// the page.
    pub fn uses(&mut self, kind: &'static str, name: &str) {
        self.targets.push((kind, name.into()));
        if self.used.is_none() {
            (self.used, self.began) = (Some(kind), self.looked);
        }
    }

    /// Notes a step that failed or was slow, without anything that was typed or that the page shows.
    fn notice(&mut self, step: &str, values: &[String], stop: Option<&Stop>) {
        let value = values.get(1).map_or("", String::as_str);
        let what = self.used.map_or(format!("--{step}"), |kind| format!("--{step} {kind}"));
        let took = self.began.elapsed();
        let (kind, what, figures) = match stop {
            _ if step == "fault" => return,
            Some(Stop::NotYet(_) | Stop::Dialog) => return,
            Some(Stop::Lost(_)) if self.sent.get() => ("fault", format!("{what}: the control was gone after it"), String::new()),
            Some(Stop::Lost(_)) => ("fault", format!("{what}: the page has replaced it"), String::new()),
            Some(Stop::Fail(text) | Stop::Covered(text)) => match faults::kind_of(text) {
                Some(why) => ("fault", format!("{what}: {why}"), String::new()),
                None => return,
            },
            // with --every and in a step that opens or waits, waiting is the job
            None if took < SLOW + Duration::from_millis(value.chars().count() as u64)
                || self.lines.is_some()
                || LOADS.contains(&step)
                || matches!(step, "wait" | "gone" | "start" | "front" | "close" | "note") =>
            {
                return
            }
            None => {
                let per = |count: usize, what: &str| format!(", {count} {what}, {} ms each", took.as_millis() / count.max(1) as u128);
                let typed = matches!(step, "set" | "type" | "enter")
                    && self.used.is_none_or(|kind| matches!(kind, "Edit" | "ComboBox" | "Document" | "Spinner"));
                let more = if typed {
                    per(value.chars().count(), "letters")
                } else if step == "key" {
                    per(value.split_whitespace().count(), "keys")
                } else {
                    String::new()
                };
                ("slow", what, format!("{:.1} s{more}", took.as_secs_f64()))
            }
        };
        let topic = if matches!(step, "open" | "new") { host_and_path(&values[0]).0 } else { String::new() };
        self.faults.push(Noticed { kind, topic, what, figures });
    }

    /// Gives what was noticed its app or site.
    pub fn name_faults(&mut self) {
        if self.faults.iter().any(|fault| fault.topic.is_empty()) {
            let topic = self.topic.take().unwrap_or_else(|| self.site());
            self.faults.iter_mut().filter(|fault| fault.topic.is_empty()).for_each(|fault| fault.topic = topic.clone());
        }
    }

    // ---------------------------------------------------------------- the run

    /// See the function with this name. A run over DevTools has been sent there already.
    fn in_chosen(&self, job: &Job) -> Option<Job> {
        in_chosen(self.session, &self.caller.session, job).filter(|_| self.theirs.is_none())
    }

    fn run(&mut self, job: &Job) -> Result<(), Stop> {
        self.alive()?; // the caller can have gone while this run waited for another one of the session
        let chosen = self.in_chosen(job);
        let job = chosen.as_ref().unwrap_or(job);
        self.tell_news();
        let app = |window: &String| *window != "page" && browsers::browser(window).is_none();
        // In an app --close is the last step. For a page and for a window in the user's browser the end of the job closes it.
        let closes = job.close
            && (job.window.as_ref().is_some_and(app)
                || self.started.is_some()
                || job.steps.first().is_some_and(|(step, _)| *step == "start"));
        if (job.done || job.close) && job.steps.is_empty() && !closes {
            self.end_job(job, job.close);
            return Ok(());
        }
        let list = [("list", vec![String::new()])];
        let steps = if job.steps.is_empty() { &list[..] } else { &job.steps[..] };
        let last = closes.then_some(("close", vec![String::new()]));
        let in_app: Vec<_> = job.steps.iter().cloned().chain(last).collect();
        let in_app = if in_app.is_empty() { steps } else { &in_app[..] };
        if steps.iter().any(|(step, v)| matches!(*step, "wait" | "gone") && v.len() > 1 && v[1].parse::<f64>().is_ok_and(|s| s > LONGEST)) {
            return self.wrong(&format!(
                "FAILED: nothing was done, because a --wait of more than {LONGEST} s holds the page and the user's screen for nothing. For something \
                 that takes minutes, open the page with the answer, with a short --wait at the end, and add --every SECONDS MINUTES: \
                 page --open URL --wait \"Completed|!failed\" 10 --every 120 40. A click in it happens once, and then it only waits there. An upload runs in the page itself, and --open would break it off: \
                 page --wait \"Uploaded|!failed\" 10 --every 30 60"
            ));
        }
        if let [("sign-in", url), rest @ ..] = steps {
            if !rest.is_empty() {
                return self.wrong("FAILED: --sign-in stands alone: the other steps can only run when the user has signed in");
            }
            return self.sign_in(&url[0]);
        }
        if steps.iter().skip(usize::from(job.window.is_none())).any(|(step, _)| *step == "start") {
            return self.wrong("FAILED: --start stands first and without a WINDOW before it, so nothing was done");
        }
        let app = match steps {
            [("start", name), ..] => Some(name[0].clone()),
            _ => self.started.as_ref().map(|app| app.window.clone()),
        };
        if let Some(app) = app {
            return self.run_app(job, in_app, &app).unwrap_or_else(|| fail(format!("FAILED: nothing here is called {}", quote(&app, 90))));
        }
        let (opening, only_notes) = (matches!(steps[0].0, "open" | "new"), steps.iter().all(|(step, _)| matches!(*step, "note" | "fault")));
        let site = |name: &str| name.contains('.') && !name.contains([' ', '\\']) && !name.to_lowercase().ends_with(".exe");
        if job.window.as_deref().and_then(browsers::browser).is_some()
            || !steps.iter().any(|(step, _)| matches!(*step, "open" | "new" | "sign-in"))
        {
            match job.window.as_deref() {
                None if !(job.done || job.close) && steps.iter().all(|(step, words)| *step == "list" && words.iter().all(String::is_empty)) => {
                    self.list_windows();
                    return Ok(());
                }
                None if steps.iter().all(|(step, _)| *step == "clipboard") => {
                    self.topic = Some("clipboard".into());
                    let result = self.steps(job, steps, false);
                    self.name_faults();
                    if result.is_ok() && (job.done || job.close) {
                        self.end_job(job, job.close);
                    }
                    return result;
                }
                None if only_notes => return self.wrong("FAILED: a note needs the site or the app before it, such as \"example.com\" or \"Notepad\", so nothing was saved"),
                None => return self.wrong("FAILED: these steps need a WINDOW before them, \"page\" or the name of an app, so nothing was done; offhandy alone lists the open windows"),
                Some(window) if window != "page" && !(only_notes && site(window)) => {
                    if let Some(result) = self.run_app(job, in_app, window) {
                        return result;
                    }
                }
                _ => {}
            }
        }
        let window = job.window.as_deref().unwrap_or("page");
        if only_notes && site(window) {
            for (step, v) in steps {
                let text = self.keep(step, &window.to_lowercase(), &v[0]).or_else(|why| fail(format!("FAILED: {why}")))?;
                self.say(&text);
            }
            if job.done || job.close {
                self.end_job(job, job.close);
            }
            return Ok(());
        }
        self.chrome = self.engine.chrome_of(self.theirs);
        let looked = !closes && steps.iter().all(|(step, _)| LOOKS.contains(step));
        // Part of a title is not enough for a step that changes something: it can be the name of an app that has closed.
        let known = window == "page" || self.chrome.is_some() && self.choose_page(window, opening || looked);
        if opening && !known {
            return self.wrong(&format!(
                "FAILED: no page of this session is called {}, so nothing was opened. For Offhandy's own window begin with page --open, for the user's own browser with edge --open or chrome --open",
                quote(window, 90)
            ));
        }
        if let Some(chrome) = self.chrome.clone() {
            if !known && self.page().is_some() {
                let program = self.told_in_file(window);
                return fail(format!(
                    "FAILED: no open window matches {}, so nothing was done. The page of this session is called {}, and \"page\" always means it.{program} Steps in an app need a run of their own, without --open",
                    quote(window, 90),
                    quote(&self.ask_top("document.title"), 200)
                ));
            }
            if let Some(page) = self.session.pages.last_mut() {
                // another address after --done: nothing in it is needed any more. A run that goes on there can still wait for the OK of the user
                page.used &= page.close_at.is_none() || !opening;
                page.go_on(&chrome);
            }
            if self.engine.see_user() {
                // the window they are in can be one that a page here has opened
                self.session.pages.iter_mut().for_each(|page| page.close_at = None);
            }
            self.session.close_pages(&chrome, false);
        } else {
            self.session.pages.clear();
        }
        if (job.done || job.close) && job.steps.is_empty() {
            self.end_job(job, job.close); // WINDOW is the title of a page of this session
            return Ok(());
        }
        if self.page().is_some() {
            self.follow_tabs()?; // a page can open one after the run has ended
            if let Some(why) = self.canceled() {
                self.tell(&format!("note: after the last run {why}"));
            }
        }
        // a later look of --every goes on in its own page and leaves this to the next run
        let watched = self.page().is_some_and(|page| page.watch.by(&self.watch));
        if !watched && std::mem::take(&mut self.session.moved) && self.page().is_some() && window == "page" && steps[0].0 != "new" {
            let now = quote(&self.ask_top("document.title"), 200);
            let text = format!("the window of the last run has closed, and \"{}\" means {now} now", self.called());
            if !looked {
                return self.wrong(&format!("FAILED: {text}, so nothing was done"));
            }
            self.tell(&format!("note: {text}"));
        }
        if !opening {
            if self.page().is_none() {
                return fail(format!("FAILED: this session has no open page; start with {}--open URL", self.prefix()));
            }
            self.show_window();
            if steps.iter().any(|(step, _)| ACTIONS.contains(step) || LOADS[2..].contains(step))
                && self.page().is_some_and(|page| page.watch.by_other(&self.watch))
            {
                self.say("note: a run with --every looks at this page again and again, and what these steps change can end it; --new URL gets a window of its own");
            }
        }
        let first = self.ask_top("document.title");
        let result = self.steps(job, steps, opening);
        if let Some(page) = self.session.pages.last_mut().filter(|_| self.lines.is_some()) {
            page.watch.add(&self.watch);
        }
        let learned = steps.iter().any(|(step, _)| *step == "note");
        self.tell_outside();
        self.tell_downloads(result.is_ok() && (job.done || job.close), result.is_ok() && job.close);
        if self.page().is_some() {
            if !learned && (result.is_err() || opening || looked) {
                self.show_notes();
            }
            if let Some(browser) = self.theirs {
                let secret = || self.tree().is_ok_and(|mut all| self.describe(&mut all).is_ok() && all.iter().any(|c| c.secret));
                if browsers::is_sign_in(&self.ask_top("location.href")) || secret() {
                    self.say(&browsers::wants_sign_in(browser));
                }
            }
            let title = self.ask_top("document.title");
            if !title.is_empty() && title != first {
                self.say(&format!("note: this window is now called {}", quote(&title, 200)));
            }
        }
        self.name_faults();
        if result.is_ok() && (job.done || job.close) {
            self.end_job(job, job.close);
        }
        result
    }

    /// The end of a run in an app. When --close was for its window, the page of the session stays open: only --done says that the job is over.
    /// `topic`: the heading of the app.
    pub fn end_in_app(&mut self, job: &Job, closed: bool, topic: Option<String>) {
        if closed && !job.done {
            let work = topic.and_then(|topic| self.session.work.remove_entry(&topic));
            worked::store(&self.engine.home, work.into_iter().collect());
            app::put_back(Some(&self.caller.session), Duration::ZERO);
        } else {
            self.end_job(job, job.close && !closed);
        }
    }

    /// Only the end of a run with --every comes here with `every`. That one ends what it has looked at, not the other work of the session.
    /// `now`: the pages close at once.
    fn end_job(&mut self, job: &Job, now: bool) {
        let own = job.every.is_some();
        let of_app = job.window.as_deref().is_some_and(|window| window != "page" && browsers::browser(window).is_none());
        let had_page = self.session.all_pages().next().is_some();
        self.session.noted.clear();
        self.session.moved = false;
        for window in std::mem::take(&mut self.session.shown) {
            self.job = window.into();
            self.tell_view(json!({"op": "rest", "state": "done"}));
        }
        self.finish(now, own);
        if own {
            self.session.work.retain(|_, work| !work.every);
        } else {
            worked::store(&self.engine.home, std::mem::take(&mut self.session.work));
        }
        let (session, watch) = (&self.caller.session, &self.watch);
        if !own || job.window.is_none() || of_app {
            app::put_back(Some(session), Duration::ZERO);
        }
        let at = Instant::now() + if now { Duration::ZERO } else { time("CLOSE_AFTER", CLOSE_AFTER) };
        let ended = browsers::finish(|of, by, _| of == session && by.ends_with(watch, own), at);
        if !own && (self.session.all_pages().any(|page| page.watch.by_other(watch)) || browsers::looked_at(session, None, watch)) {
            self.say("note: a run with --every still looks at a window of this session, so that one stays open");
        }
        if now && !own && !of_app && job.steps.is_empty() && !had_page && ended.is_empty() {
            self.say(NOTHING_OPEN);
        }
        if now {
            browsers::close_finished();
            for (called, why) in ended.into_iter().filter_map(|(called, window)| Some((called, browsers::still_open(window)?))) {
                self.say(&format!("note: the window of this job in the user's {called} {why}"));
            }
        }
        self.tell_news();
    }

    /// Which page of this session WINDOW names, the last used one first. `part`: a part of its title is enough.
    pub fn page_called(&self, window: &str, part: bool) -> Option<usize> {
        let name = norm(window.trim_end_matches(" - Google Chrome"));
        let title = |page: &Page| self.ask_main(&self.tab_of(page)?.sid, "document.title").ok();
        let fits = |title: &str| title == name || part && title.contains(&name);
        let named = |page: &Page| title(page).as_ref().and_then(Value::as_str).is_some_and(|title| fits(&norm(title)));
        self.session.pages.iter().rposition(named)
    }

    /// The session can have more than one page. The one that WINDOW names becomes the one in use.
    fn choose_page(&mut self, window: &str, part: bool) -> bool {
        let Some(i) = self.page_called(window, part) else { return false };
        let page = self.session.pages.remove(i);
        self.session.pages.push(page);
        true
    }

    pub fn steps(&mut self, job: &Job, steps: &[(&'static str, Vec<String>)], opening: bool) -> Result<(), Stop> {
        let action = |step: &str| ACTIONS.contains(&step);
        let (start, _on_time) = (Instant::now(), win::OnTime::new());
        // --size says itself what is new
        let tells = !opening && steps.last().is_some_and(|(step, _)| action(step) && *step != "size");
        // an app is read before the first step, because that closes a menu which a step has opened
        let mut before = if tells && self.app.is_some() && !self.has_dialog() { self.lines_now() } else { None };
        // nobody can read a page while it shows a dialog, so before an answer to one this is done a step earlier
        let answers =
            |(step, v): &(&str, Vec<String>)| *step == "click" && matches!(&*norm(&v[0]), "ok" | "cancel" | "leave" | "reload" | "stay");
        let last_ones = steps.len() - usize::from(steps.len() > 1 && steps.last().is_some_and(answers));
        let (mut done, mut at, mut last) = (0, 0, None::<(String, Instant)>);
        let mut held = None; // the clipboard before the last action
        while at < steps.len() {
            let step = steps[at].0;
            let mut values = steps[at].1.clone();
            at += 1;
            while step == "list" && steps.get(at).is_some_and(|(next, _)| *next == "list") {
                values.push(steps[at].1[0].clone());
                at += 1;
            }
            self.alive()?;
            if tells && at >= last_ones && self.app.is_none() && !self.has_dialog() && self.settle_early().is_ok() {
                before = self.lines_now(); // what the steps before it have changed is not new any more
            }
            done += 1;
            self.step = next(self.engine);
            let (verb, about) = self.words(step, &values);
            let kind = match step {
                "right" | "double" | "tap" | "hover" | "drag" => "click",
                "set" | "enter" => "type",
                "list" | "read" | "clipboard" | "scroll" | "save" => "look",
                "gone" => "wait",
                "start" | "front" => "open",
                step if LOADS.contains(&step) => "open",
                step => step,
            };
            self.tell_view(json!({"op": "step", "n": self.step, "kind": kind, "verb": verb, "text": about}));
            self.tell_chat(steps, at - 1, "runs");
            let began = Instant::now();
            (self.began, self.used) = (began, None);
            self.targets.clear();
            if action(step) {
                let then_read = steps[at..].iter().any(|(step, _)| *step == "clipboard");
                self.copied = self.copied.or_else(|| then_read.then(clipboard::state));
                self.old = Old::of(&steps[at..]);
                if let Some(held) = &held {
                    self.tell_replaced(held); // the page has copied after the check behind the step before
                }
                held = Some(clipboard::Before::now());
            } else if LOADS.contains(&step) {
                self.old = Old::default();
            }
            self.sent.set(false);
            if let Some(page) = self.session.pages.last_mut().filter(|_| self.app.is_none() && action(step) && step != "hover") {
                page.used |= self.lines.is_none() || !opening;
                if let Some(chrome) = &self.chrome {
                    chrome.visits.lock().unwrap().remove(&page.root); // the job has gone on here after the visit of the user
                }
            }
            let mut result = self.one(step, &values, steps, at == steps.len());
            if matches!(result, Err(Stop::Lost(_)))
                && matches!(step, "set" | "type" | "read" | "look")
                && !self.sent.get()
                && self.app.is_none()
            {
                sleep(Duration::from_millis(150)); // the page has replaced the control, and these can run twice
                result = self.one(step, &values, steps, at == steps.len());
            }
            if let Some(why) = self.canceled() {
                result = fail(format!("FAILED: {why}"));
            }
            self.notice(step, &values, result.as_ref().err());
            held = held.filter(|held| !self.tell_replaced(held));
            if let Err(stop) = result {
                let stop = match stop {
                    Stop::Dialog => {
                        Stop::Fail(self.dialog_text().map_or("FAILED: the page showed a dialog".into(), |text| format!("FAILED: {text}")))
                    }
                    Stop::Lost(why) => {
                        let (was, look) = if self.sent.get() { (" was sent, but then", "; look before you repeat it") } else { ("", "") };
                        let values: Vec<_> = values.iter().map(|value| quote(value, 60)).collect();
                        Stop::Fail(format!("FAILED: --{step} {}{was}: {why}{look}", values.join(" ")))
                    }
                    stop => stop,
                };
                let later = matches!(stop, Stop::NotYet(_)) && self.lines.is_some();
                if later {
                    self.tell_view(json!({"op": "end", "n": self.step, "ok": true}));
                    self.tell_view(json!({"op": "rest", "state": "later", "text": "Looks again later"}));
                    return Err(stop);
                }
                let said = stop.text();
                self.ends = self.ends.or(match &*said {
                    text if text.starts_with("STOPPED") => None,
                    text if text.starts_with("REFUSED") => Some(NO_USE),
                    _ if self.has_dialog() => Some("the page waits for an answer"),
                    _ if self.sent.get() => Some(CHANGED),
                    _ => None,
                });
                let quiet = last.as_ref().filter(|(_, since)| self.last_change().is_some_and(|t| t < *since)).map(|(step, _)| step.clone());
                if let Some(step) = quiet {
                    self.say(&format!("note: nothing on the page has changed since the step before, {step}"));
                }
                let text = said.lines().next().unwrap_or("").split_once(": ").map_or("", |(_, why)| why);
                let why = if text.starts_with("no usable control") {
                    "not found"
                } else if matches!(stop, Stop::NotYet(_)) {
                    "not seen"
                } else {
                    text
                };
                self.tell_view(json!({"op": "end", "n": self.step, "ok": false, "verb": verb, "text": format!("{about}: {why}")}));
                self.tell_chat(steps, at - 1, "failed");
                return Err(stop);
            }
            self.tell_view(json!({"op": "end", "n": self.step, "ok": true}));
            last = action(step).then(|| (format!("--{step} {}", quote(&values[0], 60)), began));
            let repeats = matches!(step, "back" | "forward" | "front") || step == "clipboard" && !values[0].is_empty();
            if action(step) && step != "hover" || repeats {
                self.behind = at;
                for line in self.lines.iter_mut().flat_map(|lines| lines.drain(..)) {
                    say(self.caller.pipe, "out", &line); // no later look says it
                }
            }
            self.only_looked &= LOOKS.contains(&step);
            self.only_filled &= LOOKS.contains(&step) || matches!(step, "set" | "type");
            self.tell_dialog();
        }
        self.tell_chat(steps, at, "done");
        match before {
            Some(before) => self.tell_changes(before)?,
            None => {
                self.quiet()?;
                self.tell_dialog(); // the answer to the last step can come a moment later
            }
        }
        if let Some(held) = &held {
            self.tell_replaced(held); // an app copies a moment after the click
        }
        if let Some(why) = self.canceled() {
            return fail(format!("FAILED: {why}"));
        }
        self.say(&format!("{done} step{} in {:.1} s", if done > 1 { "s" } else { "" }, start.elapsed().as_secs_f64()));
        self.tell_view(json!({"op": "rest", "state": if job.done || job.close { "done" } else { "idle" }}));
        Ok(())
    }

    fn one(&mut self, step: &str, v: &[String], all: &[(&'static str, Vec<String>)], last: bool) -> Result<(), Stop> {
        let limit = if all.iter().all(|(step, _)| *step == "list") { 1.0 } else { 3.0 };
        if step == "clipboard" {
            self.quiet()?;
            return self.clipboard(&v[0]);
        }
        if !matches!(step, "note" | "fault") {
            if let Some(result) = self.app(|app| app.step(step, v, limit)) {
                return result;
            }
            if self.theirs.is_none() {
                watch::steps();
            }
        }
        match step {
            "open" => self.open_page(&v[0], false, last),
            "new" => self.open_page(&v[0], true, last),
            "click" | "tap" => self.click(&v[0]), // on a page --tap is the same as --click
            "right" => self.right(&v[0]),
            "double" => self.double(&v[0]),
            "hover" => self.hover(&v[0]),
            "drag" => self.drag(&v[0], &v[1]),
            "scroll" => self.scroll(v),
            "set" => self.set_value(&v[0], &v[1], true),
            "type" => self.type_step(&v[0], &v[1]),
            "enter" => {
                self.set_value(&v[0], &v[1], false)?; // a drop-down list shows the entry only after the key
                self.press(&v[0], "enter", true)
            }
            "key" => self.press(&v[0], &v[1], false),
            "size" => self.size(&v[0]),
            "front" => match self.tab().map(|tab| tab.window) {
                Some(window) => self.front(window),
                None => fail("FAILED: the window has closed"),
            },
            "back" | "forward" | "reload" => self.go(step),
            "tab" => self.go_to_tab(&v[0]),
            "wait" | "gone" => self.wait_text(&v[0], v.get(1).and_then(|s| s.parse().ok()).unwrap_or(60.0), step == "gone"),
            "list" => self.list(v, limit),
            "read" => self.read(&v[0]),
            "look" => self.look(),
            "save" => self.save_page(&v[0]),
            "note" | "fault" => {
                let site = self.site();
                self.save(step, &site, &v[0])
            }
            _ => fail(format!("FAILED: --{step} stands alone")),
        }
    }

    /// Tells that the page wanted to start another program. page.js has stopped it.
    fn tell_outside(&mut self) {
        let (Ok(chrome), Ok(sid)) = (self.chrome(), self.sid()) else { return };
        let mut state = chrome.state();
        let ids: Vec<String> = state.family(&sid).into_iter().map(|(id, _)| id.to_string()).collect();
        let all: Vec<String> = ids.iter().filter_map(|id| state.links.get_mut(id)?.outside.take()).collect();
        drop(state);
        for address in all {
            self.tell(&format!(
                "note: the page wanted to open another program of the user, and that was stopped. The address is {}",
                quote(&address, 300)
            ));
        }
    }

    /// What became of the downloads of closed pages. It is said only once, so also a look of --every that is not the last one says it at once.
    fn tell_news(&mut self) {
        for line in std::mem::take(&mut self.session.news) {
            self.tell(&line);
        }
    }

    /// Names the files that the page has downloaded. A small one can still be on its way. `closes`: a page without a download that runs closes
    /// now, and the news tell what became of another one.
    fn tell_downloads(&mut self, last: bool, closes: bool) {
        let (Some(chrome), Some(root)) = (self.chrome.clone(), self.page().map(|page| page.root.clone())) else { return };
        chrome.until(2.0, |s| !s.downloads.values().any(|d| d.root == root && d.is_short()));
        let complete = chrome.state().downloaded(&root);
        for line in complete {
            self.tell(&line);
        }
        let left = |runs: bool| {
            let state = chrome.state();
            let names = state.downloads.values().filter(|d| d.root == root && d.runs() == runs).map(|d| quote(&d.name, 90));
            names.collect::<Vec<_>>().join(", ")
        };
        let (left, dead) = (left(true), left(false));
        if !dead.is_empty() && !closes {
            self.say(&format!("note: nothing has come of {dead} for a minute, so it may never be complete"));
        }
        if !left.is_empty() {
            let stays =
                if last { format!("the page stays open for it, {} minutes at most, and ", LASTS.as_secs() / 60) } else { String::new() };
            self.say(&format!("note: still downloads {left}; {stays}a later run says when it is complete"));
        }
    }

    pub fn lines_now(&mut self) -> Option<Vec<(String, usize)>> {
        self.app(|app| app.news()).unwrap_or_else(|| self.shown().ok().map(|every| lines_of(&every, &every, 120)))
    }

    /// Tells when the last action has replaced what the user had copied: nothing else would say it to them.
    fn tell_replaced(&self, held: &clipboard::Before) -> bool {
        let of_run = |pid| match &self.app {
            Some(app) => app.pids.contains(&pid),
            None => self.chrome.as_ref().is_some_and(|chrome| chrome.pid == pid),
        };
        let replaced = held.is_replaced(of_run);
        if replaced {
            self.tell("note: these steps have replaced what the user had copied: tell them");
        }
        replaced
    }

    fn quiet(&mut self) -> Result<bool, Stop> {
        self.app(|app| app.settle()).unwrap_or_else(|| self.settle())
    }

    pub fn last_change(&mut self) -> Option<Instant> {
        if let Some(changed) = self.app(|app| app.last_change()) {
            return changed;
        }
        let sid = self.sid().ok()?;
        self.chrome.as_ref()?.state().last_change(&sid)
    }

    /// What the last action changed on the page, so that the caller needs no second look.
    fn tell_changes(&mut self, before: Vec<(String, usize)>) -> Result<(), Stop> {
        let (mut start, mut after) = (Instant::now(), None);
        let changed = if self.app.is_some() { self.quiet()? } else { self.settle_early()? };
        for look in 0..2 {
            if self.app.is_none() && (std::mem::take(&mut self.turned) || self.began_since(start)) {
                (self.opened, start) = (true, Instant::now()); // on a busy PC the next page comes only while this reads
                self.first_look(3.0)?;
            } else if look > 0 {
                break;
            }
            self.tell_dialog();
            if self.has_dialog() {
                return Ok(());
            }
            after = self.lines_now();
        }
        let Some(after) = after else { return Ok(()) };
        let before: HashMap<String, usize> = before.into_iter().collect();
        let new: Vec<String> =
            after.into_iter().filter(|(line, n)| before.get(line).is_none_or(|old| n > old)).map(|(line, _)| format!("+ {line}")).collect();
        if !new.is_empty() {
            let more = if new.len() > 25 { format!("\n+ ... {} more", new.len() - 25) } else { String::new() };
            self.say(&format!("new on the page:\n{}{more}", new[..new.len().min(25)].join("\n")));
        } else if !changed {
            self.say("note: nothing on the page changed after this step");
        }
        Ok(())
    }

    // ---------------------------------------------------------------- numbers

    pub fn number_of(&mut self, key: (Arc<str>, i64), name: &str) -> usize {
        let numbers = &mut self.session.numbers;
        let at = numbers.iter().position(|(known, _)| *known == key).unwrap_or_else(|| {
            numbers.push((key, String::new()));
            numbers.len() - 1
        });
        numbers[at].1 = name.to_string(); // a click can change it
        at + 1
    }
}
