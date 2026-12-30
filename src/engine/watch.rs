//! Watches the windows of Offhandy's Chrome, also between two runs: a page can open a small window at any moment, and that must
//! not disturb the user. And gives the front back to the user when Chrome or the app of a run takes it, or brings a window there for --front.

use crate::engine::app::browsers;
use crate::engine::app::desk::{answers, class, come_up, exists, is_desktop, minimized, owner, seen_at, sleeps, user_is_in, AWAY};
use crate::engine::cdp::Chrome;
use crate::engine::{split, win};
use crate::start::wide;
use std::cell::{OnceCell, RefCell};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{mem, ptr, thread};
use windows_sys::Win32::Foundation::{HWND, POINT, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RWIN};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_HEADER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetCursorPos, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, SetForegroundWindow,
    EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, HWND_MESSAGE, MSG, OBJID_WINDOW, PM_REMOVE, QS_ALLINPUT, SC_HOTKEY,
    WINEVENT_OUTOFCONTEXT, WM_INPUT, WM_SYSCOMMAND,
};

thread_local! { // the hooks give their functions no value of their own
    static CHROME: OnceCell<Arc<Chrome>> = const { OnceCell::new() };
    /// The windows for which `look_again` looks, since when, and whether each is the place of the user when it comes.
    static LOOKS: RefCell<Vec<(isize, Instant, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The window that has the front, or had it when Chrome or an app of a run took it.
static FRONT: AtomicIsize = AtomicIsize::new(0);

/// While `hands` has the PC, it brings windows to the front itself, also with keys.
pub static HANDS: AtomicBool = AtomicBool::new(false);

/// The process of Offhandy's Chrome, or 0.
pub static CHROME_PID: AtomicU32 = AtomicU32::new(0);

/// An app in which a step does something.
struct App {
    /// The main window.
    window: isize,
    pid: u32,
    /// When the first of its actions that follow each other began. None while a window of a job opens: each new one can be that.
    began: Option<Instant>,
    /// When the user last touched the PC before the newest of them, or came back after it.
    touched: Instant,
    /// Where the mouse was then.
    mouse: [i32; 2],
    /// The user or a program has pressed a key since the newest of them began.
    pressed: bool,
    /// How many of its actions run now: the call of one can go on while the next steps work.
    acts: usize,
    /// Until when the app may not take the front; None while an action runs.
    until: Option<Instant>,
    /// It is a window of a job in the user's own browser. The windows that were there before the action are not a part of it.
    browser: Option<Vec<isize>>,
}

static APPS: Mutex<Vec<App>> = Mutex::new(Vec::new());

/// The time after an action in which a window that takes the front comes from that action.
const AFTER: Duration = Duration::from_secs(3);
/// The time after an input in which each window that comes to the front comes from that input.
const JUST: Duration = Duration::from_millis(500);
/// The time after a key in which the user still types.
const TYPES: Duration = Duration::from_secs(3);
/// The time that a window may need which the user opens in Offhandy's Chrome.
const OPENS: Duration = Duration::from_secs(10);

/// When the first of the steps in Offhandy's Chrome that follow each other began, and the newest one.
static STEPS: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

/// Before a step in Offhandy's Chrome.
pub fn steps() {
    let (mut steps, now) = (STEPS.lock().unwrap(), Instant::now());
    *steps = Some((steps.filter(|(_, last)| last.elapsed() < AFTER).map_or(now, |(began, _)| began), now));
}

/// Before a step beside the user, in their own browser: there the window in front can be another one of the same program.
pub fn steps_beside() {
    note_front(false);
    switches();
}

/// Whether an action runs in this window now.
pub fn is_in_use(window: isize) -> bool {
    APPS.lock().unwrap().iter().any(|app| app.window == window && app.acts > 0)
}

/// Lasts for as long as an action in an app.
pub struct Acts(isize);

pub fn acts(window: isize) -> Acts {
    let browser = browsers::has_opened(window);
    add(owner(window), browser, Some(Instant::now()))
}

/// While a window of a job opens in the user's Chrome.
pub fn opens(chrome: isize) -> Acts {
    add(chrome, true, None)
}

fn add(window: isize, browser: bool, began: Option<Instant>) -> Acts {
    let pid = win::process_of(window);
    let browser = browser.then(|| win::windows_of(pid));
    let mut apps = APPS.lock().unwrap();
    apps.retain(|app| app.until.is_none_or(|until| Instant::now() < until));
    let known = apps.iter().find(|app| app.window == window).map(|app| (app.began, app.acts));
    let (first, (began, acts)) = (known.is_none(), known.unwrap_or((began, 0)));
    apps.retain(|app| app.window != window);
    let touched = Instant::now().checked_sub(win::idle()).unwrap_or_else(Instant::now);
    apps.push(App { window, pid, began, touched, mouse: mouse(), pressed: false, acts: acts + 1, until: None, browser });
    drop(apps);
    note_front(first);
    Acts(window)
}

fn mouse() -> [i32; 2] {
    let mut at = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut at) };
    [at.x, at.y]
}

/// When a button of the mouse was last down.
static CLICKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether one of these is down, and when one last was.
fn is_down(buttons: [u16; 3], last: &Mutex<Option<Instant>>) -> bool {
    let state = buttons.map(|button| unsafe { GetAsyncKeyState(button as i32) }).into_iter().fold(0, |a, b| a | b);
    // the lowest bit: one has gone down since somebody last asked. Windows does not tell when, but not after the last input
    if state < 0 || state & 1 != 0 && win::idle() < JUST {
        *last.lock().unwrap() = Some(Instant::now());
    }
    state < 0
}

fn is_just(last: &Mutex<Option<Instant>>) -> bool {
    last.lock().unwrap().is_some_and(|at| at.elapsed() < JUST)
}

/// Whether a button of the mouse is down.
pub fn clicks() -> bool {
    is_down([VK_LBUTTON, VK_RBUTTON, VK_MBUTTON], &CLICKED)
}

/// Whether the user can be on the way to another window with the keyboard, as with Alt+Tab or the Windows key and a number.
fn switches() -> bool {
    static SWITCHED: Mutex<Option<Instant>> = Mutex::new(None);
    is_down([VK_MENU, VK_LWIN, VK_RWIN], &SWITCHED) || is_just(&SWITCHED)
}

/// Whether the hands of the user are at work: they type, or press a button of the mouse. A mouse that only moves does not count.
pub fn hands_work() -> bool {
    clicks() || win::typed(TYPES) || is_just(&CLICKED)
}

/// Before an action: the window that would get the front back. Windows can leave out the event for it. One of the app itself counts only before
/// its `first` action: later it can have taken the front by that. One that has just come in a browser of the user can be of a page of a job.
fn note_front(first: bool) {
    let front = win::front();
    let is_new = || guest_with(front).is_some_and(|guest| guest.is_new(front));
    if front != 0 && !is_new() && (ours(front).is_none() || first && user_is_in(front)) {
        FRONT.store(front, Ordering::SeqCst);
    }
}

impl Drop for Acts {
    fn drop(&mut self) {
        for app in APPS.lock().unwrap().iter_mut().filter(|app| app.window == self.0) {
            app.acts -= 1;
            if app.acts == 0 {
                app.until = Some(Instant::now() + AFTER);
            }
        }
    }
}

/// The window of a job that has taken the front by itself, when, and whether another one has had it since then. Windows lets each new one take it
/// from the desktop.
static TOOK: Mutex<Option<(isize, Instant, bool)>> = Mutex::new(None);

/// This window has the front, or had it a moment ago. 0: none has it, as while it changes.
fn lost_to(window: isize) {
    if let Some(took) = TOOK.lock().unwrap().as_mut() {
        took.2 |= ![0, took.0].contains(&window);
    }
}

/// Whether this window has just taken the front and still has it, so that nothing is new.
fn is_known(window: isize) -> bool {
    TOOK.lock().unwrap().is_some_and(|(took, at, back)| took == window && !back && at.elapsed() < AFTER)
}

/// Whether this window has the front only because it took it: the user has touched nothing since then.
pub fn took(front: isize) -> bool {
    // the time of an input is known to 16 ms only, and a key that the program pressed for it goes up a little later
    TOOK.lock().unwrap().is_some_and(|(window, at, _)| window == front && win::idle() + Duration::from_millis(50) > at.elapsed())
}

/// Whether this window has just taken the front and is passing it on. It loses its focus with that, so a key would get lost until then.
pub fn passes_on(window: isize) -> bool {
    let (front, place) = (win::front(), FRONT.load(Ordering::SeqCst));
    match TOOK.lock().unwrap().filter(|(took, _, _)| owner(*took) == owner(window)) {
        Some((_, at, false)) => at.elapsed() < Duration::from_millis(300) && (front == 0 || owner(front) == owner(window)),
        _ => owner(front) == owner(window) && owner(place) != owner(window), // Windows tells of the front a moment later
    }
}

type Owns = Box<dyn Fn(isize) -> bool + Send>;

/// The apps that a step has just started: what tells their windows, which were not there yet, and until when they may not take the front.
static STARTS: Mutex<Vec<(Owns, Instant)>> = Mutex::new(Vec::new());

pub fn starts(owns: impl Fn(isize) -> bool + Send + 'static, lasts: Duration) {
    let mut starts = STARTS.lock().unwrap();
    starts.retain(|(_, until)| Instant::now() < *until);
    starts.push((Box::new(owns), Instant::now() + lasts));
    drop(starts);
    note_front(false);
}

/// The browsers of the user in which jobs work over DevTools. Only the windows of these jobs matter here.
static GUESTS: Mutex<Vec<Arc<Chrome>>> = Mutex::new(Vec::new());

pub fn joins(chrome: &Arc<Chrome>) {
    GUESTS.lock().unwrap().push(chrome.clone());
    if chrome.state().closed {
        leaves(chrome); // it has ended in this moment
    }
}

pub fn leaves(chrome: &Arc<Chrome>) {
    GUESTS.lock().unwrap().retain(|guest| !Arc::ptr_eq(guest, chrome));
}

fn guest_with(window: isize) -> Option<Arc<Chrome>> {
    let pid = win::process_of(owner(window));
    GUESTS.lock().unwrap().iter().find(|guest| guest.pid == pid).cloned()
}

/// Whether a job has opened this window, in Offhandy's Chrome or in a browser of the user.
pub fn is_of_job(window: isize) -> bool {
    win::process_of(window) == CHROME_PID.load(Ordering::SeqCst)
        || browsers::has_opened(window)
        || guest_with(window).is_some_and(|guest| guest.has(window))
}

/// Whether the user has gone from this window of their browser to one of a job there. That they touch something tells nothing here: they can type in
/// the first one, and Windows lets a page of the program in front open its window in front. So it has to be a click that was not in the first
/// one, or a key that goes to another window.
fn went(guest: &Chrome, window: isize, before: isize) -> bool {
    let (Some(about), [x, y]) = (guest.guest(), mouse()) else { return true };
    if !about.is_at_work() {
        return true;
    }
    let clicked = clicks() || is_just(&CLICKED);
    !about.is_newest(owner(window)) && (clicked && !seen_at(owner(before), x, y) || switches())
}

/// Runs until Offhandy's Chrome ends; then Windows takes the hook away together with the thread.
pub fn watch(chrome: Arc<Chrome>) {
    let Some(process) = chrome.own().map(|own| own.process.as_raw_handle()) else { return };
    let pid = chrome.pid;
    CHROME.with(|slot| _ = slot.set(chrome));
    CHROME_PID.store(pid, Ordering::SeqCst);
    unsafe {
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, ptr::null_mut(), Some(shown), pid, 0, WINEVENT_OUTOFCONTEXT);
        while MsgWaitForMultipleObjects(1, &process, 0, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1 {
            let mut message = mem::zeroed();
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }
    // The next Chrome can be there already.
    let _ = CHROME_PID.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// Watches the front of all programs for as long as the engine runs, to know whose turn it was.
pub fn guard() {
    unsafe {
        FRONT.store(win::front(), Ordering::SeqCst);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, ptr::null_mut(), Some(front), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetWinEventHook(EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED, ptr::null_mut(), Some(woke), 0, 0, WINEVENT_OUTOFCONTEXT);
        let class = wide("STATIC".as_ref());
        let (none, name) = (ptr::null_mut(), ptr::null());
        let window = CreateWindowExW(0, class.as_ptr(), name, 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), none, ptr::null());
        // a copy of what the keyboards send: unlike a hook it cannot hold up a key of the user
        let keyboards = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        RegisterRawInputDevices(&keyboards, 1, mem::size_of::<RAWINPUTDEVICE>() as u32);
        let mut message = mem::zeroed();
        loop {
            let wait = if LOOKS.with_borrow(Vec::is_empty) { INFINITE } else { 20 };
            MsgWaitForMultipleObjects(0, ptr::null(), 0, wait, QS_ALLINPUT);
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                key(&message);
            }
            look_again();
        }
    }
}

/// Notes when a program has pressed a key: it comes from no device. Some do that to be allowed to take the front, as File Explorer. Which key it
/// is does not matter, so it is not read.
unsafe fn key(message: &MSG) {
    if message.message == WM_INPUT {
        let (mut head, size): (RAWINPUTHEADER, _) = (mem::zeroed(), mem::size_of::<RAWINPUTHEADER>() as u32);
        let told = GetRawInputData(message.lParam as HRAWINPUT, RID_HEADER, (&raw mut head).cast(), &mut { size }, size);
        if told == size && head.hDevice.is_null() {
            *win::PRESSED.lock().unwrap() = Some(Instant::now());
            of_app();
        } else if told == size {
            // the user is back
            APPS.lock().unwrap().iter_mut().for_each(|app| (app.pressed, app.touched) = (true, Instant::now()));
        }
        win::note_key();
        DispatchMessageW(message); // Windows wants that for this message
    }
}

/// The user is back when the mouse has moved since an action, also at a remote control.
fn note_back(apps: &mut [App]) {
    let (at, clicks) = (mouse(), clicks());
    apps.iter_mut().filter(|app| clicks || app.mouse != at).for_each(|app| app.touched = Instant::now());
}

/// Nobody was at the PC when an action began, and now a program has pressed a key: the app did it. When it has the front already, no window comes
/// there, and its key would count as the user who works in it. Only the first key after an action, and not when the user is back.
fn of_app() {
    let mut apps = APPS.lock().unwrap();
    note_back(&mut apps);
    let its = |app: &&mut App| app.until.is_none_or(|until| Instant::now() < until);
    let Some(app) = apps.iter_mut().filter(its).max_by_key(|app| app.touched) else { return };
    if !mem::replace(&mut app.pressed, true) && app.touched.elapsed() > AWAY && !HANDS.load(Ordering::SeqCst) {
        win::not_theirs(app.touched);
    }
}

/// Whether the user has done something that can bring this window to the front.
unsafe fn by_user(window: isize) -> bool {
    let mut message = mem::zeroed();
    while PeekMessageW(&mut message, ptr::null_mut(), WM_INPUT, WM_INPUT, PM_REMOVE) != 0 {
        key(&message); // Windows can tell of the front before it tells of the key
    }
    [JUST, may_need(window)].into_iter().any(|last| win::idle() < last && (clicks() || !win::pressed(last)))
}

/// How long another window of an app may need for what the user did, as a link in a mail or a document: since the first of the actions there.
/// While the user works, Windows lets no program bring it to the front by itself, but from the desktop it lets each one.
/// A page can open a window long after the steps, so in Offhandy's Chrome the time has a limit.
fn may_need(window: isize) -> Duration {
    if is_desktop(FRONT.load(Ordering::SeqCst)) {
        return Duration::ZERO;
    }
    let main = owner(window);
    if win::process_of(main) == CHROME_PID.load(Ordering::SeqCst) {
        return STEPS.lock().unwrap().map_or(OPENS, |(began, _)| began.elapsed().min(OPENS));
    }
    let apps = APPS.lock().unwrap();
    let its = apps.iter().filter(|app| app.pid == win::process_of(main));
    its.map(|app| app.began.filter(|_| main != app.window).map_or(Duration::ZERO, |began| began.elapsed())).min().unwrap_or_default()
}

/// The process of Offhandy's Chrome, or of the app that a step uses, starts, or has just used, when the window belongs to it. A
/// dialog can have a process of its own, and one process has the frames of all Store apps, so there only the window itself counts. The
/// desktop is no window of File Explorer, though it has the same process.
/// Also the window of a job in the user's Chrome, or 0: also for one that is driven over DevTools.
fn ours(window: isize) -> Option<(u32, isize)> {
    let (main, desktop) = (owner(window), is_desktop(owner(window)));
    let (chrome, pids) = (CHROME_PID.load(Ordering::SeqCst), [win::process_of(window), win::process_of(main)]);
    if main == 0 {
        return None;
    }
    if chrome != 0 && pids.contains(&chrome) {
        return Some((chrome, 0));
    }
    if let Some(guest) = guest_with(main).filter(|guest| guest.has(main)) {
        return Some((guest.pid, 0));
    }
    let its = |app: &&App| {
        app.until.is_none_or(|until| Instant::now() < until)
            && (main == app.window
                || !desktop
                    && pids.contains(&app.pid)
                    && class(app.window) != "ApplicationFrameWindow"
                    && app.browser.as_ref().is_none_or(|before| !before.contains(&main)))
    };
    let known = APPS
        .lock()
        .unwrap()
        .iter()
        .filter(its)
        .max_by_key(|app| main == app.window)
        .map(|app| (app.pid, if app.browser.is_some() { app.window } else { 0 }));
    let starts = || !desktop && STARTS.lock().unwrap().iter().any(|(owns, until)| Instant::now() < *until && owns(main));
    known.or_else(|| starts().then(|| (win::process_of(main), 0)))
}

/// A new window gets its place at once. One of `new_page` gets its exact place there, before or after this.
unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    let window = window as isize;
    CHROME.with(|chrome| {
        let Some(chrome) = chrome.get().filter(|chrome| object == OBJID_WINDOW && win::is_window_of(window, chrome.pid)) else { return };
        let mut windows = chrome.windows.lock().unwrap();
        if !windows.iter().any(|(known, _)| *known == window) {
            windows.push((window, None));
            win::put_beside(window);
        }
    });
}

/// For --front. From now on this window is the place of the user, so nothing takes the front back from it. `beside`: it may get another place, so
/// that it does not cover the window that the user has in front. Returns whether it has the front.
pub fn bring(window: isize, beside: bool) -> bool {
    let (from, before, start) = (win::front(), FRONT.swap(window, Ordering::SeqCst), Instant::now());
    TOOK.lock().unwrap().take_if(|(took, _, _)| owner(*took) == owner(window)); // it has not taken it by itself
    if beside {
        split::for_front(owner(window), owner(from));
    }
    if minimized(owner(window)) {
        come_up(owner(window));
    }
    // to make room can take a while, and the user can have begun to type
    if owner(from) != owner(window) && !win::typed(start.elapsed()) {
        give_back(from, window);
    }
    let end = Instant::now() + Duration::from_secs(2);
    while owner(win::front()) != owner(window) {
        if Instant::now() > end {
            let _ = FRONT.compare_exchange(window, before, Ordering::SeqCst, Ordering::SeqCst);
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// So long an app can stay hidden before it has to pass the front on. On a busy PC Settings needed up to 36 ms, and the content of Calculator came
/// after 349 ms at the earliest.
const HIDDEN: Duration = Duration::from_millis(150);

/// The only place where the engine sets the front: to give it back, or for --front. Windows mostly refuses that to a program without a window, whatever
/// the time since the last input. But the window that has the front may pass it on, and this command of Windows makes it do that. One that is
/// busy for long would do it only later, when the user can have come to it: then it gets the command only when they have touched nothing.
/// An app from the Store has the front before Windows shows it. Settings shows 15 ms later, and when it loses the front before that, it stays hidden
/// and hangs. Calculator shows 0.4 s later, and can pass the front on only until its content comes into the frame. So the front goes back as soon
/// as the window shows, or after `HIDDEN`.
fn give_back(from: isize, to: isize) {
    if !sleeps(from) && unsafe { SetForegroundWindow(to as HWND) } != 0 {
        return;
    }
    thread::spawn(move || {
        let start = Instant::now();
        let wanted = || start.elapsed() < Duration::from_secs(2) || took(from);
        let hidden = || sleeps(from) && start.elapsed() < HIDDEN;
        while hidden() || !answers(from) {
            if !wanted() || !exists(from) {
                return;
            }
            thread::sleep(Duration::from_millis(if hidden() { 2 } else { 100 }));
        }
        // the user can have gone to a third window meanwhile
        if wanted() && [0, owner(from)].contains(&owner(win::front())) {
            unsafe { PostMessageW(from as HWND, WM_SYSCOMMAND, SC_HOTKEY as usize, to) };
        }
    });
}

/// Windows keeps a program from taking the front only while the user works, and never from the desktop. So a page or an app that opens a
/// window could take it from a user who watches a film.
unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let window = window as isize;
    let (by_user, before) = (by_user(window), FRONT.load(Ordering::SeqCst)); // before the wait: a step can note another one meanwhile
    if let Some(guest) = guest_with(window) {
        guest.meet(window);
    }
    // Windows tells it a moment before it is so, and also of a window that it then keeps from the front
    let end = Instant::now() + Duration::from_millis(50);
    while owner(win::front()) != owner(window) {
        if Instant::now() > end {
            if owner(window) == owner(FRONT.load(Ordering::SeqCst)) {
                lost_to(window); // the user can have had the front back, and lost it again already
            }
            look_on(window, by_user || ours(window).is_none()); // on a busy PC it can still come
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    if comes(window, by_user, before) {
        look_on(window, false);
    }
}

/// This window has come to the front, and `before` was the place of the user. Returns whether it has taken it from them.
fn comes(window: isize, by_user: bool, before: isize) -> bool {
    let app = ours(window);
    let guest = guest_with(window).filter(|guest| guest.has(window));
    let beside = guest.as_ref().filter(|guest| guest.pid == win::process_of(owner(before)));
    let by_user = beside.map_or(by_user, |guest| went(guest, window, before));
    let there = match app {
        Some((_, own)) if own != 0 => owner(before) == own,
        _ => ours(before) == app,
    };
    if app.is_none() || there || by_user || HANDS.load(Ordering::SeqCst) {
        FRONT.store(window, Ordering::SeqCst); // the user went there, or was there already: from now on it is their place
        lost_to(window);
        browsers::visited(window);
        return false;
    }
    *TOOK.lock().unwrap() = Some((window, Instant::now(), false));
    let pid = win::process_of(owner(window));
    let mut apps = APPS.lock().unwrap();
    note_back(&mut apps); // they can have come after the key
    let touched = apps.iter().filter(|app| app.pid == pid).map(|app| app.touched).max();
    drop(apps);
    if let Some(touched) = touched.filter(|_| win::pressed(JUST)) {
        win::not_theirs(touched); // else the app would count as one in which the user works
    }
    if exists(before) && !minimized(before) {
        give_back(window, before);
    }
    if guest.is_some() && split::spot(*split::LAST.lock().unwrap()).is_none() {
        win::put_behind(window);
    }
    true
}

fn look_on(window: isize, theirs: bool) {
    LOOKS.with_borrow_mut(|looks| {
        looks.retain(|(its, ..)| *its != window);
        looks.push((window, Instant::now(), theirs));
    });
}

/// Windows does not tell all: a file dialog takes the front a second time some 50 ms after it has lost it, and on a busy PC a window can come long
/// after the event for it. So for a while after such an event this looks itself for the window. For one that would go back only until the user
/// touches something: from then on it can be theirs.
fn look_again() {
    if LOOKS.with_borrow(Vec::is_empty) {
        return;
    }
    let window = win::front(); // before it asks for the last touch: that can be the click which has brought the window there
    lost_to(window);
    let theirs = LOOKS.with_borrow_mut(|looks| {
        let untouched = |since: &Instant| win::idle() + Duration::from_millis(50) > since.elapsed();
        looks.retain(|(_, since, theirs)| since.elapsed() < AFTER && (*theirs || untouched(since)));
        looks.iter().find(|(its, ..)| *its == window).map(|(.., theirs)| *theirs)
    });
    if theirs.is_some_and(|theirs| !is_known(window) && !comes(window, theirs, FRONT.load(Ordering::SeqCst))) {
        // it is the place of the user now
        LOOKS.with_borrow_mut(|looks| looks.retain(|(its, ..)| *its != window));
    }
}

/// Windows does not tell that an app from the Store which it has kept for later takes the front, only that it shows the window of it now.
unsafe extern "system" fn woke(hook: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, thread: u32, time: u32) {
    if object == OBJID_WINDOW && window as isize == win::front() && !is_known(window as isize) {
        front(hook, event, window, object, child, thread, time);
    }
}
