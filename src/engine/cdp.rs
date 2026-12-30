//! The private pipe to Offhandy's own Chrome, or the connection to a browser of the user: calls of the DevTools protocol, and what Chrome
//! reports about its pages.

use crate::engine::app::browsers;
use crate::engine::text::{cut, quote};
use crate::engine::theirs::Guest;
use crate::engine::{socket, watch, win};
use crate::start::start;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::iter::from_fn;
use std::net::{Shutdown, TcpStream};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Threading::TerminateProcess;

/// Why a call has no answer.
pub enum Fault {
    /// Chrome refused it, mostly because the control, the frame or the page is gone.
    Lost(String),
    /// The page shows an alert() or another dialog, and stands still until somebody answers it.
    Dialog,
    Slow,
    /// Nothing was sent, because a file dialog of Windows could open and take the front from the user.
    Unguarded,
    /// Chrome has ended.
    Closed,
    /// The browser of the user has ended, or the connection to it.
    Parted,
}

#[derive(Clone)]
pub struct Frame {
    pub id: String,
    /// Where page.js runs in it.
    pub context: i64,
    /// Another document has another one, also in the same frame.
    pub document: Arc<str>,
    /// Whether the mouse has come to it already.
    pub mouse: bool,
}

/// The session and the context of page.js for a document.
pub type Document = (Arc<str>, i64);

pub struct Dialog {
    pub kind: String,
    pub text: String,
    /// What stands in the field of a prompt().
    pub value: String,
    pub told: bool,
    /// A step has answered it.
    pub answered: bool,
}

pub struct Chooser {
    pub sid: String,
    pub node: Option<i64>,
    pub many: bool,
    pub told: bool,
    pub files: Vec<String>,
}

/// A page, or a frame of another site in it, which Chrome treats like a page.
pub struct Link {
    pub target: String,
    pub parent: Option<String>,
    pub frames: Vec<Frame>,
    pub changed: Instant,
    /// When the text of a field last changed.
    pub typed: Instant,
    /// When a request last began or ended.
    pub traffic: Instant,
    pub loaded: bool,
    /// The requests that can still change the page, and since when they run.
    pub requests: HashMap<String, Instant>,
    /// The request for the next page in this tab.
    pub next_page: Option<String>,
    /// When the page of this tab began. None for the one that was there first.
    pub began: Option<Instant>,
    /// The requests for a page in this tab by their numbers, and whether each one has sent a form.
    pub asked: HashMap<String, bool>,
    /// How often the page has gone to another address without loading another page.
    pub within: usize,
    /// When its answer came, and later when it ended without a page. If a download begins instead, Chrome says so a moment later.
    pub no_page: Option<Instant>,
    pub dialog: Option<Dialog>,
    /// What the page has asked when its browser, one of the user, has answered with Cancel and no step has.
    pub canceled: Option<String>,
    pub chooser: Option<Chooser>,
    pub drag: Option<Value>,
    pub picture: Option<Value>,
    /// The job goes on to another page, so "Leave site?" is answered with leave.
    pub leaving: bool,
    /// The address that --open has asked for, until its page comes.
    pub opens: Option<String>,
    /// The address for another program that page.js has kept the page from.
    pub outside: Option<String>,
    /// The page has drawn something. Only looked at in a browser of the user.
    pub drawn: bool,
    /// How many clicks and keys have come to each document, by its context.
    came: HashMap<i64, usize>,
    /// Whether the last click has come to the control that it was for.
    pub clicked: bool,
    /// The last click, key or text, whose answer nobody needs when another one follows.
    input: Option<u64>,
    /// The calls that keep the file dialogs of Windows away from the page and from its new frames, until Chrome has confirmed
    /// them. See `input`.
    unguarded: [Option<u64>; 2],
}

pub struct Target {
    pub id: String,
    /// The first page in the row of pages that opened each other, also when some of them have closed. "": the user has opened it from the page
    /// of a job in their own browser.
    pub root: String,
}

pub struct Download {
    /// As in `Target`.
    pub root: String,
    pub name: String,
    began: Instant,
    stand: Stand,
}

enum Stand {
    /// The last time that something of it came.
    Comes(Instant),
    /// All of it is there.
    GetsName,
    /// None: a browser of the user has not said where.
    Saved(Option<PathBuf>),
    /// Chrome, the server or the user has ended it.
    Stopped,
}

impl Download {
    /// Whether it still comes in, or only gets its name. One without news for a minute does not count: Chrome can hold it back for good.
    pub fn runs(&self) -> bool {
        match self.stand {
            Stand::Comes(seen) => seen.elapsed() < Duration::from_secs(60),
            Stand::GetsName => true,
            Stand::Saved(_) | Stand::Stopped => false,
        }
    }

    /// Whether it can be complete in a moment.
    pub fn is_short(&self) -> bool {
        match self.stand {
            Stand::Comes(_) => self.began.elapsed() < Duration::from_secs(2),
            Stand::GetsName => true,
            Stand::Saved(_) | Stand::Stopped => false,
        }
    }
}

pub struct State {
    /// The calls that somebody waits for.
    answers: HashMap<u64, Option<Value>>,
    pub targets: Vec<Target>,
    pub links: HashMap<String, Link>,
    pub downloads: HashMap<String, Download>,
    pub closed: bool,
}

/// Where the calls go.
enum To {
    Pipe(File),
    Socket(TcpStream),
}

impl To {
    fn send(&mut self, mut message: Vec<u8>) -> io::Result<()> {
        match self {
            To::Pipe(pipe) => {
                message.push(0);
                pipe.write_all(&message)
            }
            // after a part of a frame the other end would understand nothing more
            To::Socket(socket) => socket.write_all(&message).inspect_err(|_| _ = socket.shutdown(Shutdown::Both)),
        }
    }
}

/// What only Offhandy's own Chrome has.
pub struct Own {
    pub process: OwnedHandle,
    /// Where Chrome saves, and the user's folder for downloads.
    saves: PathBuf,
    folder: PathBuf,
}

/// Nothing ends a browser of the user: there is no handle of its process.
enum Whose {
    Ours(Own),
    Theirs(Guest),
}

pub struct Chrome {
    state: Mutex<State>,
    bell: Condvar,
    to: Mutex<Option<To>>,
    count: AtomicU64,
    /// Its windows, and the page of a session that is known to have a tab in them, by its first tab. See watch.rs. In a browser of the user
    /// only those that a job has opened.
    pub windows: Mutex<Vec<(isize, Option<String>)>>,
    /// When the user last had a page in front, since steps have last clicked or typed there. By its first tab, and not in `Page`: a long run
    /// keeps that one locked.
    pub visits: Mutex<HashMap<String, Instant>>,
    whose: Whose,
    pub pid: u32,
}

const SWITCHES: [&str; 11] = [
    "--remote-debugging-pipe",
    "--no-startup-window",
    "--no-first-run",
    "--no-default-browser-check",
    "--hide-crash-restore-bubble",
    // without it Chrome drops a click before the first picture of a page, and says nothing
    "--allow-pre-commit-input",
    // without these a covered page stands still
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    "--disable-background-timer-throttling",
    // Only one list counts. The names with "ms" are for Edge: its pages without a window make Explorer slower until it crashes, and it signs in
    // to websites as the user of Windows
    "--disable-features=CalculateNativeWinOcclusion,msWindowTabManagerPublic,msImplicitSignin",
    // the PDF viewer then saves a filled form in the way that `input` keeps away, and not with a dialog of its own
    "--enable-features=PdfUseShowSaveFilePicker",
];

impl Chrome {
    /// `own` is where Chrome saves, also the packages that it fetches for itself. `folder` gets the files that a page has asked for.
    pub fn start(browser: &browsers::Own, own: &Path, folder: &Path, more: &[String]) -> Result<Arc<Chrome>, String> {
        let pipes = win::pipe().and_then(|a| Ok((a, win::pipe()?)));
        let ((commands_in, commands), (events, events_out)) = pipes.map_err(|e| format!("Chrome did not start: {e}"))?;
        let handles = [commands_in.as_raw_handle(), events_out.as_raw_handle()];
        let mut args = vec![format!("--remote-debugging-io-pipes={},{}", handles[0] as usize, handles[1] as usize).into()];
        args.extend(SWITCHES.iter().map(OsString::from));
        args.extend(more.iter().map(OsString::from));
        args.push(user_data_dir(&browser.profile)); // the last one counts, so nothing can put another profile in its place
        let (process, pid) = start(&browser.program, &args, None, &handles, Some(win::SHOW_NO_ACTIVATE))
            .map_err(|e| format!("Chrome did not start: {e}"))?;
        drop((commands_in, events_out)); // so that the pipe ends together with Chrome
        let chrome = Chrome::new(To::Pipe(commands), Whose::Ours(Own { process, saves: own.into(), folder: folder.into() }), pid);
        let (reader, watcher) = (chrome.clone(), chrome.clone());
        thread::spawn(move || reader.read(BufReader::with_capacity(1 << 20, events).split(0).map_while(Result::ok)));
        thread::spawn(move || watch::watch(watcher));
        // Else Chrome could ask in a dialog of Windows where to save a file, or write over one with the same name.
        let downloads = json!({"behavior": "allowAndName", "downloadPath": own, "eventsEnabled": true});
        for (method, params) in [("Target.setDiscoverTargets", json!({"discover": true})), ("Browser.setDownloadBehavior", downloads)] {
            if chrome.call("", method, params, 15.0).is_err() {
                if let Some(own) = chrome.own() {
                    unsafe { TerminateProcess(own.process.as_raw_handle(), 1) };
                    // else it would keep the profile, and no other one could start
                }
                return Err("Chrome did not start".into());
            }
        }
        Ok(chrome)
    }

    /// Goes on with an open connection to a browser of the user. Nothing in their settings changes.
    pub fn of_user(socket: TcpStream, pid: u32) -> Result<Arc<Chrome>, String> {
        let events = socket.try_clone().map_err(|e| e.to_string())?;
        let chrome = Chrome::new(To::Socket(socket), Whose::Theirs(Guest::new(pid)), pid);
        let reader = chrome.clone();
        thread::spawn(move || {
            let mut events = BufReader::with_capacity(1 << 20, events);
            reader.read(from_fn(|| socket::message(&mut events, |frame| reader.give(frame))));
            watch::leaves(&reader);
        });
        // Their files go on to where they want them, and Chrome tells of those of a job. A company can forbid that.
        let _ = chrome.call("", "Browser.setDownloadBehavior", json!({"behavior": "default", "eventsEnabled": true}), 15.0);
        if chrome.call("", "Target.setDiscoverTargets", json!({"discover": true}), 15.0).is_err() {
            chrome.detach();
            return Err("it does not answer".into());
        }
        Ok(chrome)
    }

    fn new(to: To, whose: Whose, pid: u32) -> Arc<Chrome> {
        let state = State { answers: HashMap::new(), targets: Vec::new(), links: HashMap::new(), downloads: HashMap::new(), closed: false };
        Arc::new(Chrome {
            state: Mutex::new(state),
            bell: Condvar::new(),
            to: Mutex::new(Some(to)),
            count: AtomicU64::new(1),
            windows: Mutex::default(),
            visits: Mutex::default(),
            whose,
            pid,
        })
    }

    /// None for a browser of the user.
    pub fn own(&self) -> Option<&Own> {
        match &self.whose {
            Whose::Ours(own) => Some(own),
            Whose::Theirs(_) => None,
        }
    }

    /// None for Offhandy's own Chrome.
    pub fn guest(&self) -> Option<&Guest> {
        match &self.whose {
            Whose::Ours(_) => None,
            Whose::Theirs(guest) => Some(guest),
        }
    }

    pub fn is_theirs(&self) -> bool {
        self.guest().is_some()
    }

    fn closed(&self) -> Fault {
        if self.is_theirs() {
            Fault::Parted
        } else {
            Fault::Closed
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Waits until Chrome reports something or the time is over.
    pub fn wait<'a>(&self, state: MutexGuard<'a, State>, end: Instant) -> MutexGuard<'a, State> {
        self.bell.wait_timeout(state, end.saturating_duration_since(Instant::now())).unwrap().0
    }

    /// Waits until the test is true, or the time is over.
    pub fn until(&self, seconds: f64, mut test: impl FnMut(&mut State) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        let mut state = self.state();
        while !test(&mut state) {
            if Instant::now() >= end || state.closed {
                return false;
            }
            state = self.wait(state, end);
        }
        true
    }

    fn write(&self, id: u64, sid: &str, method: &str, params: Value) {
        let mut message = json!({"id": id, "method": method, "params": params});
        if !sid.is_empty() {
            message["sessionId"] = sid.into();
        }
        let message = message.to_string().into_bytes();
        self.give(if self.is_theirs() { socket::frame(socket::TEXT, &message) } else { message });
    }

    fn give(&self, message: Vec<u8>) {
        if let Some(to) = self.to.lock().unwrap().as_mut() {
            let _ = to.send(message); // when Chrome has ended, the reader notices it
        }
    }

    /// A command whose answer nobody needs.
    pub fn post(&self, sid: &str, method: &str, params: Value) -> u64 {
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        self.write(id, sid, method, params);
        id
    }

    pub fn send(&self, sid: &str, method: &str, params: Value) -> u64 {
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        self.state().answers.insert(id, None);
        self.write(id, sid, method, params);
        id
    }

    /// The only way to send a click, a key or text. A click can open a file dialog of Windows, which takes the front from the
    /// user, so it goes out only when Chrome has confirmed for the page and all its frames that it reports the dialog instead.
    pub fn input(&self, sid: &str, method: &str, params: Value) -> Result<u64, Fault> {
        let end = Instant::now() + Duration::from_secs(5);
        let root = self.state().root_of(sid).map(str::to_string);
        self.acts(&root.unwrap_or_default());
        let mut state = self.state();
        loop {
            let family = state.family(sid);
            if state.closed {
                return Err(self.closed());
            }
            if family.is_empty() {
                return Err(Fault::Lost("the page has closed".into()));
            }
            if family.iter().all(|(_, link)| link.unguarded == [None; 2]) {
                break;
            }
            if family.iter().any(|(_, link)| link.dialog.is_some()) {
                return Err(Fault::Dialog);
            }
            if Instant::now() >= end {
                return Err(Fault::Unguarded);
            }
            state = self.wait(state, end);
        }
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        if let Some(before) = state.links.get_mut(sid).and_then(|link| link.input.replace(id)) {
            state.answers.remove(&before);
        }
        state.answers.insert(id, None);
        self.write(id, sid, method, params); // still with the lock, so that no new frame comes in between
        Ok(id)
    }

    pub fn answer(&self, sid: &str, id: u64, end: Instant) -> Result<Value, Fault> {
        let mut state = self.state();
        let fault = loop {
            if let Some(Some(_)) = state.answers.get(&id) {
                let answer = state.answers.remove(&id).flatten().unwrap_or_default();
                if let Some(error) = answer.get("error") {
                    return Err(Fault::Lost(cut(error["message"].as_str().unwrap_or("an error"), 200)));
                }
                if let Some(error) = answer["result"].get("exceptionDetails") {
                    return Err(Fault::Lost(cut(error["exception"]["description"].as_str().unwrap_or("an error in the page"), 200)));
                }
                return Ok(taken(answer, "/result"));
            }
            if state.closed {
                break self.closed();
            }
            if !sid.is_empty() {
                let Some(link) = state.links.get(sid) else { break Fault::Lost("the page has closed".into()) };
                let page = state.links.get(state.top(sid)).unwrap_or(link);
                if page.dialog.is_some() || link.dialog.is_some() {
                    break Fault::Dialog;
                }
            }
            if Instant::now() >= end {
                break Fault::Slow;
            }
            state = self.wait(state, end);
        };
        state.answers.remove(&id);
        Err(fault)
    }

    pub fn call(&self, sid: &str, method: &str, params: Value, seconds: f64) -> Result<Value, Fault> {
        let id = self.send(sid, method, params);
        self.answer(sid, id, Instant::now() + Duration::from_secs_f64(seconds))
    }

    /// Stops the downloads of a page that closes: else Chrome asks the user about them. Returns their names.
    pub fn stop_downloads(&self, root: &str) -> Vec<String> {
        let running: Vec<_> = self.state().downloads.extract_if(|_, d| d.root == root && matches!(d.stand, Stand::Comes(_))).collect();
        for (guid, _) in &running {
            let _ = self.call("", "Browser.cancelDownload", json!({"guid": guid}), 3.0);
        }
        running.into_iter().map(|(_, d)| d.name).collect()
    }

    /// Ends Offhandy's own Chrome and waits for that, because the next Chrome needs the same profile.
    pub fn close(&self) {
        let Some(own) = self.own() else { return };
        self.post("", "Browser.close", json!({}));
        if !win::ended(&own.process, 5000) {
            self.to.lock().unwrap().take(); // without its pipe Chrome ends too
            win::ended(&own.process, 5000);
        }
    }

    /// Ends the connection to a browser of the user, and nothing else there.
    pub fn detach(&self) {
        if let Some(To::Socket(socket)) = self.to.lock().unwrap().as_ref() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn read(self: &Arc<Self>, messages: impl Iterator<Item = Vec<u8>>) {
        messages.filter_map(|message| parse(&message)).for_each(|message| self.receive(message));
        let mut state = self.state();
        state.closed = true;
        state.targets.clear();
        state.links.clear();
        drop(state);
        self.bell.notify_all();
    }

    fn receive(self: &Arc<Self>, mut message: Value) {
        let mut state = self.state();
        if let Some(id) = message["id"].as_u64() {
            let sid = message["sessionId"].as_str().unwrap_or("");
            let mut link = state.links.get_mut(sid);
            // On a busy PC a new page can crash before it has taken what it needs. Chrome refuses all of that when the next address wakes the page.
            if let Some(link) =
                link.as_deref_mut().filter(|link| link.unguarded[0] == Some(id) && message["error"]["message"] == "Target crashed")
            {
                self.prepare(link, sid);
            }
            let calls = link.filter(|_| message["result"].is_object()).map(|link| &mut link.unguarded);
            for call in calls.into_iter().flatten().filter(|call| **call == Some(id)) {
                *call = None;
            }
            // The answer to Target.createTarget. In a browser of the user nothing else tells which page is one of a job.
            if let Some(id) = message["result"]["targetId"].as_str().filter(|id| state.targets.iter().all(|t| t.id != *id)) {
                state.targets.push(Target { id: id.into(), root: id.into() });
            }
            if let Some(place) = state.answers.get_mut(&id) {
                *place = Some(message);
            } else if let Some(window) = message["result"]["targetId"].as_str() {
                self.post("", "Target.closeTarget", json!({"targetId": window}));
                // it came after its run had given up, so nobody closes it
            }
        } else {
            let (method, sid) = (message["method"].take(), message["sessionId"].take());
            let params = Some(message["params"].take()).filter(Value::is_object).unwrap_or_default();
            self.event(&mut state, method.as_str().unwrap_or(""), sid.as_str().unwrap_or(""), params);
        }
        drop(state);
        self.bell.notify_all();
    }

    fn event(self: &Arc<Self>, state: &mut State, method: &str, sid: &str, mut p: Value) {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let now = Instant::now();
        match method {
            "Target.targetCreated" | "Target.targetInfoChanged" if p["targetInfo"]["type"] == "page" => {
                let (info, theirs) = (&p["targetInfo"], self.is_theirs());
                let Some(new) = state.admit(info, !theirs).filter(|new| theirs && !new.root.is_empty()) else { return };
                if self.is_of_user(&new.root) {
                    new.root.clear();
                } else {
                    self.place(&new.id, info["openerId"].as_str().unwrap_or(""));
                }
            }
            "Target.targetDestroyed" => state.targets.retain(|t| p["targetId"] != t.id.as_str()),
            // The page tells it first, and it knows each of its frames: one that it has just made for the file has no script yet. The browser
            // tells it also for a page that is not attached.
            "Page.downloadWillBegin" | "Browser.downloadWillBegin" => {
                let frame = text(&p["frameId"]);
                let of = |id: &str, link: &Link| id == sid || link.target == frame || link.frames.iter().any(|f| f.id == frame);
                let link = state.links.iter().find(|(id, link)| of(id, link));
                let page = link.map_or(&frame, |(sid, link)| state.links.get(state.top(sid)).map_or(&link.target, |top| &top.target));
                let root = state.targets.iter().find(|t| t.id == *page).map(|t| t.root.clone()).unwrap_or_default();
                if self.is_theirs() && root.is_empty() {
                    return; // a download of the user
                }
                let download = Download { root, name: text(&p["suggestedFilename"]), began: now, stand: Stand::Comes(now) };
                state.downloads.entry(text(&p["guid"])).or_insert(download);
                if let Some(link) = state.links.get_mut(sid) {
                    (link.next_page, link.no_page, link.opens) = (None, None, None);
                }
            }
            "Browser.downloadProgress" if p["state"] == "completed" => {
                let guid = text(&p["guid"]);
                if let Some(download) = state.downloads.get_mut(&guid) {
                    if self.is_theirs() {
                        download.stand = Stand::Saved(p["filePath"].as_str().map(PathBuf::from));
                        return;
                    }
                    download.stand = Stand::GetsName;
                    let (chrome, name) = (self.clone(), download.name.clone());
                    // Nobody waits for this: to a folder on another drive it can take a while.
                    thread::spawn(move || {
                        let file = chrome.own().map(|own| give_name(&own.saves, &own.folder, &guid, &name));
                        if let Some(download) = chrome.state().downloads.get_mut(&guid) {
                            download.stand = Stand::Saved(file);
                        }
                        chrome.bell.notify_all();
                    });
                }
            }
            "Browser.downloadProgress" => {
                if let Some(download) = state.downloads.get_mut(&text(&p["guid"])) {
                    download.stand = if p["state"] == "canceled" { Stand::Stopped } else { Stand::Comes(now) };
                }
            }
            "Target.attachedToTarget" => {
                let child = text(&p["sessionId"]);
                if !sid.is_empty() && p["targetInfo"]["type"] != "iframe" {
                    // a worker of the page has nothing for the steps, but it stands still until somebody lets it go on
                    self.post(&child, "Runtime.runIfWaitingForDebugger", json!({}));
                    self.post(sid, "Target.detachFromTarget", json!({"sessionId": child}));
                    return;
                }
                let mut link = Link {
                    target: text(&p["targetInfo"]["targetId"]),
                    parent: (!sid.is_empty()).then(|| sid.to_string()),
                    frames: Vec::new(),
                    changed: now,
                    typed: now,
                    traffic: now,
                    loaded: false,
                    requests: HashMap::new(),
                    next_page: None,
                    began: None,
                    asked: HashMap::new(),
                    within: 0,
                    no_page: None,
                    dialog: None,
                    canceled: None,
                    chooser: None,
                    drag: None,
                    picture: None,
                    leaving: false,
                    opens: None,
                    outside: None,
                    drawn: false,
                    came: HashMap::new(),
                    clicked: false,
                    input: None,
                    unguarded: [None; 2],
                };
                self.prepare(&mut link, &child);
                state.links.insert(child, link);
            }
            "Target.detachedFromTarget" => {
                let gone = text(&p["sessionId"]);
                state.links.retain(|id, link| *id != gone && link.parent.as_ref() != Some(&gone));
            }
            _ => {
                let Some(link) = state.links.get_mut(sid) else { return };
                match method {
                    "Page.navigatedWithinDocument" => {
                        link.changed = now;
                        if p["frameId"] == link.target.as_str() {
                            link.within += 1;
                            if link.opens.as_deref() == p["url"].as_str() {
                                link.opens = None; // and not when the old page changes its address while it goes
                            }
                        }
                    }
                    "Runtime.bindingCalled" if p["name"] == "offhandyCame" => {
                        let context = p["executionContextId"].as_i64().unwrap_or(0);
                        match link.frames.iter_mut().find(|f| f.context == context) {
                            Some(frame) if p["payload"] == "mouse" => frame.mouse = true,
                            _ if p["payload"] == "click" => link.clicked = true,
                            _ if p["payload"] == "typed" => link.typed = now,
                            _ => *link.came.entry(context).or_default() += 1,
                        }
                    }
                    "Runtime.bindingCalled" => {
                        link.changed = now;
                        link.outside = Some(text(&p["payload"])).filter(|address| !address.is_empty()).or(link.outside.take());
                    }
                    "Runtime.executionContextCreated" if p["context"]["name"] == WORLD => {
                        let (id, context) = (text(&p["context"]["auxData"]["frameId"]), &p["context"]);
                        link.frames.retain(|f| f.id != id);
                        link.frames.push(Frame {
                            id,
                            context: context["id"].as_i64().unwrap_or(0),
                            document: text(&context["uniqueId"]).into(),
                            mouse: false,
                        });
                        link.changed = now;
                    }
                    "Runtime.executionContextDestroyed" => link.frames.retain(|f| p["executionContextId"] != f.context),
                    "Runtime.executionContextsCleared" => link.frames.clear(),
                    "Page.frameNavigated" if p["frame"]["parentId"].is_null() => {
                        (link.next_page, link.loaded, link.changed, link.began) = (None, false, now, Some(now));
                        (link.dialog, link.chooser, link.leaving, link.no_page, link.opens) = (None, None, false, None, None);
                        link.requests.clear();
                        link.drawn = false;
                        self.guard(link, sid);
                    }
                    // On a busy PC the process of a new page can crash before the page is there, and then the tab stays empty.
                    "Inspector.targetCrashed" => {
                        link.frames.clear();
                        if let Some(url) = link.opens.take() {
                            self.post(sid, "Page.navigate", json!({"url": url}));
                        }
                    }
                    "Page.loadEventFired" => (link.loaded, link.changed) = (true, now),
                    "Page.javascriptDialogOpening" => {
                        if link.leaving && p["type"] == "beforeunload" {
                            self.post(sid, "Page.handleJavaScriptDialog", json!({"accept": true}));
                            return;
                        }
                        link.dialog = Some(Dialog {
                            kind: text(&p["type"]),
                            text: text(&p["message"]),
                            value: text(&p["defaultPrompt"]),
                            told: false,
                            answered: false,
                        });
                    }
                    "Page.javascriptDialogClosed" => {
                        link.changed = now;
                        let asks = |d: &Dialog| !d.answered && matches!(&*d.kind, "confirm" | "prompt");
                        if let Some(dialog) = link.dialog.take().filter(|d| self.is_theirs() && p["result"] != true && asks(d)) {
                            link.canceled = Some(dialog.text);
                        }
                    }
                    "Page.fileChooserOpened" => {
                        let chooser = Chooser {
                            sid: sid.to_string(),
                            node: p["backendNodeId"].as_i64(),
                            many: p["mode"] == "selectMultiple",
                            told: false,
                            files: Vec::new(),
                        };
                        link.changed = now;
                        let top = state.top(sid).to_string();
                        if let Some(page) = state.links.get_mut(&top) {
                            page.chooser = Some(chooser);
                        }
                    }
                    "Input.dragIntercepted" => link.drag = Some(p["data"].take()),
                    "Page.screencastFrame" => link.picture = Some(p),
                    "Network.requestWillBeSent" => {
                        link.traffic = now;
                        if p["type"] == "Document" && link.parent.is_none() && p["frameId"] == link.target.as_str() {
                            let id = text(&p["requestId"]);
                            link.asked.insert(id.clone(), p["request"]["method"] == "POST"); // after a redirect it is another one with the same number
                            (link.next_page, link.no_page) = (Some(id), None);
                        } else if matches!(p["type"].as_str(), Some("XHR" | "Fetch" | "Script")) {
                            link.requests.insert(text(&p["requestId"]), now);
                        }
                    }
                    "Network.responseReceived" if link.next_page.as_deref() == p["requestId"].as_str() => {
                        let empty = matches!(p["response"]["status"].as_u64(), Some(204 | 205)); // then the page stays, and no file comes
                        link.no_page = (!empty).then_some(now);
                    }
                    "Network.loadingFinished" | "Network.loadingFailed" => {
                        let id = text(&p["requestId"]);
                        link.traffic = now;
                        link.requests.remove(&id);
                        if link.next_page.as_ref() == Some(&id) {
                            (link.next_page, link.no_page) = (None, link.no_page.map(|_| now));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Chrome reports file dialogs from now on and shows none. It is never switched off again.
    fn guard(&self, link: &mut Link, sid: &str) {
        link.unguarded[0] = Some(self.post(sid, "Page.setInterceptFileChooserDialog", json!({"enabled": true})));
    }

    /// What every page and every frame of another site needs before the first step.
    fn prepare(&self, link: &mut Link, sid: &str) {
        self.post(sid, "Page.enable", json!({})); // the guard works only after it
        self.guard(link, sid);
        // there before the listeners of the page, see `leaves`
        let first = if self.is_theirs() { "offhandy.leaves(false);" } else { "" };
        let script = [include_str!("page.js"), first].concat();
        for (method, params) in [
            ("Runtime.enable", json!({})),
            ("DOM.enable", json!({})),
            ("Network.enable", json!({"maxTotalBufferSize": 0, "maxResourceBufferSize": 0})),
            ("Runtime.addBinding", json!({"name": "offhandyChanged", "executionContextName": WORLD})),
            ("Runtime.addBinding", json!({"name": "offhandyCame", "executionContextName": WORLD})),
            ("Page.addScriptToEvaluateOnNewDocument", json!({"source": script, "worldName": WORLD, "runImmediately": true})),
            ("Emulation.setFocusEmulationEnabled", json!({"enabled": true})),
        ] {
            self.post(sid, method, params);
        }
        // A new frame waits until it has all this. Chrome names the frames that are there already before it answers. A worker waits too, and with a
        // filter that leaves it out nobody would hear of it. A service worker belongs to no page: let go like the others, it would never start.
        let filter =
            json!([{"type": "page", "exclude": true}, {"type": "tab", "exclude": true}, {"type": "service_worker", "exclude": true}, {}]);
        let frames = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true, "filter": filter});
        link.unguarded[1] = Some(self.post(sid, "Target.setAutoAttach", frames));
        self.post(sid, "Runtime.runIfWaitingForDebugger", json!({}));
    }
}

impl State {
    /// Notes a page that is new, and returns it. `all`: also one that no known page has opened. In a browser of the user that one is not for us,
    /// so nothing of it is kept.
    fn admit(&mut self, info: &Value, all: bool) -> Option<&mut Target> {
        let (id, opener) = (info["targetId"].as_str().unwrap_or(""), info["openerId"].as_str());
        if self.targets.iter().any(|t| t.id == id) {
            return None;
        }
        let root = self.targets.iter().find(|t| opener == Some(&t.id)).map(|t| t.root.clone());
        let root = root.or(all.then(|| opener.unwrap_or(id).to_string()))?;
        self.targets.push(Target { id: id.into(), root });
        self.targets.last_mut()
    }

    pub fn answered(&self, id: u64) -> bool {
        self.answers.get(&id).is_some_and(Option::is_some)
    }

    /// How many clicks and keys have come to these documents. None: one of their pages has closed.
    pub fn came(&self, to: &[Document]) -> Option<usize> {
        to.iter().map(|(sid, context)| Some(self.links.get(&**sid)?.came.get(context).copied().unwrap_or(0))).sum()
    }

    /// Whether a file still comes in, for this page or for any.
    pub fn downloading(&self, root: Option<&str>) -> bool {
        self.downloads.values().any(|d| root.is_none_or(|root| d.root == root) && d.runs())
    }

    /// Whether a complete file of this page only waits for its name: that can take a while when it goes to another drive.
    pub fn gets_name(&self, root: &str) -> bool {
        self.downloads.values().any(|d| d.root == root && matches!(d.stand, Stand::GetsName))
    }

    /// Names the files of this page that are complete, or never will be, each one only once.
    pub fn downloaded(&mut self, root: &str) -> Vec<String> {
        let ended = self.downloads.extract_if(|_, d| d.root == root && matches!(d.stand, Stand::Saved(_) | Stand::Stopped));
        let line = |(_, d): (String, Download)| match d.stand {
            Stand::Saved(Some(file)) => format!("downloaded: \"{}\"", file.display()),
            Stand::Saved(None) => {
                format!(
                    "downloaded: {}. The user's browser has saved it where it saves all files, and does not say where",
                    quote(&d.name, 90)
                )
            }
            _ => format!("note: the download of {} was stopped and is not saved", quote(&d.name, 90)),
        };
        ended.map(line).collect()
    }

    /// The pages that began with this one.
    pub fn of(&self, root: &str) -> Vec<String> {
        self.targets.iter().filter(|t| t.root == root).map(|t| t.id.clone()).collect()
    }

    /// The session of the page around a frame of another site, or of the page itself.
    pub fn top<'a>(&'a self, mut sid: &'a str) -> &'a str {
        while let Some(parent) = self.links.get(sid).and_then(|link| link.parent.as_deref()) {
            sid = parent;
        }
        sid
    }

    /// The first tab of the page with this session: see `Target`.
    pub fn root_of(&self, sid: &str) -> Option<&str> {
        let page = &self.links.get(self.top(sid))?.target;
        self.targets.iter().find(|t| t.id == *page).map(|t| t.root.as_str())
    }

    /// The page with this session and the frames of other sites in it, the page first.
    pub fn family<'a>(&'a self, sid: &'a str) -> Vec<(&'a str, &'a Link)> {
        let mut out: Vec<(&str, &Link)> = self.links.get_key_value(sid).map(|(id, link)| (id.as_str(), link)).into_iter().collect();
        let (mut at, mut seen) = (0, HashSet::from([sid]));
        while at < out.len() {
            for (id, link) in &self.links {
                if link.parent.as_deref() == Some(out[at].0) && seen.insert(id) {
                    out.push((id, link));
                }
            }
            at += 1;
        }
        out
    }
}

/// The name of the JavaScript world of page.js.
const WORLD: &str = "offhandy";

pub fn user_data_dir(profile: &Path) -> OsString {
    let mut arg = OsString::from("--user-data-dir=");
    arg.push(profile);
    arg
}

/// Chrome saves a download under its number. This moves it to the user's folder under its name, and never over a file that is there
/// already. When it cannot go there, it gets its name in Offhandy's own folder.
fn give_name(own: &Path, folder: &Path, guid: &str, name: &str) -> PathBuf {
    let (stem, end) = safe_name(name);
    let saved = own.join(guid);
    'folders: for folder in [folder, own] {
        let mut file = folder.join(format!("{stem}{end}"));
        for n in 1.. {
            // An empty file takes the name first. So the rename replaces only that one, also when another file comes in the same moment.
            match File::create_new(&file) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => file = folder.join(format!("{stem} ({n}){end}")),
                Err(_) => continue 'folders,
                Ok(_) => break,
            }
        }
        if fs::rename(&saved, &file).is_ok() || fs::copy(&saved, &file).is_ok() {
            let _ = fs::remove_file(&saved); // still there after a copy to another drive
            return file;
        }
        let _ = fs::remove_file(&file);
    }
    saved
}

/// The name that a page has chosen for a file, and its ending, which decides what Windows does with the file. The ending
/// stays as it is: a name that is too long loses letters before it. Signs that Windows drops or reads in its own way become a "_", also at
/// the end and when nobody sees them: else "a.exe." could turn into a program.
fn safe_name(name: &str) -> (String, String) {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut name: String = name
        .chars()
        .map(|c| if c != ' ' && cut(c.encode_utf8(&mut [0; 4]), 1).is_empty() || r#"<>:"|?*"#.contains(c) { '_' } else { c })
        .collect();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    let first = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered =
        first.strip_prefix("COM").or(first.strip_prefix("LPT")).is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric));
    if name.is_empty() {
        name = "download".into();
    } else if numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&&*first) {
        name.insert(0, '_'); // for Windows these are devices, with any ending
    }
    let at = name.rfind('.').filter(|at| *at > 0 && name.len() - at <= 20).unwrap_or(name.len());
    let end = name.split_off(at);
    let long = name.chars().count() > 150 - end.len();
    (if long { name.replace('.', "_").chars().take(150 - end.len()).collect() } else { name }, end)
}

/// Deletes what is left where Chrome saves: parts of files, and the packages that it has fetched for itself. Only names that Chrome gives
/// there, so a file that has its own name stays.
pub fn clear(own: &Path) {
    for file in fs::read_dir(own).into_iter().flatten().flatten() {
        if file.file_name().to_str().is_some_and(is_guid) {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn is_guid(name: &str) -> bool {
    let name = name.strip_suffix(".crdownload").unwrap_or(name); // not complete yet
    name.len() == 36 && name.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// A part of an answer, or null when the answer has another form: an index into it would end the engine then.
pub fn taken(mut answer: Value, place: &str) -> Value {
    answer.pointer_mut(place).map(Value::take).unwrap_or_default()
}

/// Pages can hold half of an emoji, which is no valid JSON for serde: it becomes a sign for an unknown letter.
fn parse(bytes: &[u8]) -> Option<Value> {
    let message = serde_json::from_slice(bytes).ok().or_else(|| {
        let mut bytes = bytes.to_vec();
        let half = |b: &[u8], first: [u8; 4]| {
            b.len() >= 6 && b[..2] == *b"\\u" && b[2].eq_ignore_ascii_case(&b'd') && first.contains(&b[3].to_ascii_lowercase())
        };
        let mut at = 0;
        while at < bytes.len() {
            let here = &bytes[at..];
            if half(here, *b"89ab") && half(&here[6..], *b"cdef") {
                at += 12;
            } else if half(here, *b"89ab") || half(here, *b"cdef") {
                bytes[at..at + 6].copy_from_slice(b"\\ufffd");
                at += 6;
            } else {
                at += if here[0] == b'\\' { 2 } else { 1 };
            }
        }
        serde_json::from_slice(&bytes).ok()
    });
    message.filter(Value::is_object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};
    use std::{env, process};

    #[test]
    fn the_ending_of_a_download_stays() {
        let named = |name: &str| {
            let (stem, end) = safe_name(name);
            stem + &end
        };
        let long = "r".repeat(146);
        for (name, safe) in [
            ("report.txt", "report.txt"),
            ("archive.tar.gz", "archive.tar.gz"),
            ("..\\..\\up/file.pdf", "file.pdf"),
            ("a.exe.", "a.exe_"),
            ("a.exe ", "a.exe_"),
            ("a.e\u{200b}xe", "a.e_xe"),
            ("a.txt:b.exe", "a.txt_b.exe"),
            ("con.txt", "_con.txt"),
            ("Nul", "_Nul"),
            ("COM1.a.txt", "_COM1.a.txt"),
            ("common.txt", "common.txt"),
            ("comp.xlsx", "comp.xlsx"),
            ("", "download"),
            (".profile", ".profile"),
        ] {
            assert_eq!(named(name), safe);
        }
        assert_eq!(named(&format!("{long}.exe.txt")), format!("{long}.txt"));
        assert_eq!(named(&format!("{long}.exe{}", "x".repeat(60))), format!("{long}_exe"));
    }

    #[test]
    fn a_page_waits_for_the_name_of_its_download() {
        let before = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds)).unwrap();
        for (stand, runs, gets_name) in [
            (Stand::Comes(before(5)), true, false),
            (Stand::Comes(before(61)), false, false),
            (Stand::GetsName, true, true),
            (Stand::Saved(None), false, false),
            (Stand::Stopped, false, false),
        ] {
            let download = Download { root: "A".into(), name: "a.txt".into(), began: before(61), stand };
            let downloads = HashMap::from([("1".to_string(), download)]);
            let state = State { answers: HashMap::new(), targets: Vec::new(), links: HashMap::new(), downloads, closed: false };
            assert_eq!((state.downloading(Some("A")), state.downloading(Some("B")), state.gets_name("A")), (runs, false, gets_name));
        }
    }

    #[test]
    fn the_pages_of_the_user_are_not_noted() {
        let page = |id: &str, opener: Option<&str>| json!({"targetId": id, "openerId": opener, "title": "private"});
        let of_job = || Target { id: "job".into(), root: "job".into() };
        let mut state =
            State { answers: HashMap::new(), targets: vec![of_job()], links: HashMap::new(), downloads: HashMap::new(), closed: false };
        assert!(state.admit(&page("mail", None), false).is_none() && state.admit(&page("link", Some("mail")), false).is_none());
        assert!(state.admit(&page("job", None), false).is_none(), "it is known already");
        for (id, opener) in [("small", "job"), ("next", "small")] {
            assert_eq!(state.admit(&page(id, Some(opener)), false).unwrap().root, "job");
        }
        // the user has opened one from the page of the job, and then another one from that
        state.admit(&page("tab", Some("job")), false).unwrap().root.clear();
        assert_eq!(state.admit(&page("tab 2", Some("tab")), false).unwrap().root, "");
        assert_eq!(state.of("job"), ["job", "small", "next"]);
        // in Offhandy's own Chrome all count
        assert_eq!(state.admit(&page("mail", None), true).unwrap().root, "mail");
        assert_eq!(state.admit(&page("late", Some("gone")), true).unwrap().root, "gone");
    }

    #[test]
    fn a_question_that_the_browser_has_canceled_is_kept() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let socket = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let chrome = Chrome::new(To::Socket(socket), Whose::Theirs(Guest::new(0)), 0);
        let tell = |sid: &str, method: &str, params: Value| chrome.receive(json!({"method": method, "sessionId": sid, "params": params}));
        tell("", "Target.attachedToTarget", json!({"sessionId": "s", "targetInfo": {"targetId": "job", "type": "page"}}));
        for (kind, answered, result, kept) in [
            ("confirm", false, false, true),
            ("prompt", false, false, true),
            ("confirm", true, false, false),
            ("confirm", false, true, false),
            ("alert", false, false, false),
        ] {
            tell("s", "Page.javascriptDialogOpening", json!({"type": kind, "message": "Sure?"}));
            chrome.state().links.get_mut("s").unwrap().dialog.as_mut().unwrap().answered = answered;
            tell("s", "Page.javascriptDialogClosed", json!({"result": result}));
            let mut state = chrome.state();
            let link = state.links.get_mut("s").unwrap();
            assert!(link.dialog.is_none() && link.canceled.take().is_some() == kept, "{kind} {answered} {result}");
        }
    }

    #[test]
    fn downloads_with_one_name_never_replace_each_other() {
        let folder = env::temp_dir().join(format!("offhandy-downloads-{}", process::id()));
        let own = folder.join("own");
        fs::create_dir_all(&own).unwrap();
        fs::write(folder.join("report.txt"), "of the user").unwrap();
        for round in 0..50 {
            let both = ["a", "b"].map(|guid| {
                fs::write(own.join(guid), format!("{guid}{round}")).unwrap();
                let (own, folder) = (own.clone(), folder.clone());
                thread::spawn(move || give_name(&own, &folder, guid, "report.txt"))
            });
            let [a, b] = both.map(|one| fs::read_to_string(one.join().unwrap()).unwrap());
            assert_eq!((a, b), (format!("a{round}"), format!("b{round}")));
        }
        assert_eq!(fs::read_to_string(folder.join("report.txt")).unwrap(), "of the user");
        assert_eq!((fs::read_dir(&folder).unwrap().count(), fs::read_dir(&own).unwrap().count()), (102, 0));

        // When the user's folder is not there, the file keeps its name in the own one, and only the names of Chrome go from there.
        let guid = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
        fs::write(own.join(guid), "c").unwrap();
        assert_eq!(give_name(&own, &folder.join("gone"), guid, "report.txt"), own.join("report.txt"));
        for name in [guid.to_string(), format!("{guid}.crdownload"), format!("{guid}.pdf")] {
            fs::write(own.join(name), "d").unwrap();
        }
        clear(&own);
        let mut left: Vec<_> = fs::read_dir(&own).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, [format!("{guid}.pdf"), "report.txt".into()]);
        fs::remove_dir_all(folder).unwrap();
    }
}
