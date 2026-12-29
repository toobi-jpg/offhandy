//! Watches the windows of Offhandy's Chrome, also between two runs: a page can open a small window at any moment, and that must
//! not disturb the user. And gives the front back to the user when Chrome or the app of a run takes it, or brings a window there for --front.

use crate::engine::app::browsers;
use crate::engine::app::desk::{answers, class, come_up, exists, is_desktop, minimized, owner, sleeps, user_is_in, AWAY};
use crate::engine::cdp::Chrome;
use crate::engine::win;
use crate::start::wide;
use std::cell::OnceCell;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{mem, ptr, thread};
use windows_sys::Win32::Foundation::{HWND, POINT, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_HEADER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetCursorPos, GetMessageW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW,
    SetForegroundWindow, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, HWND_MESSAGE, MSG, OBJID_WINDOW, PM_REMOVE, QS_ALLINPUT, SC_HOTKEY,
    WINEVENT_OUTOFCONTEXT, WM_INPUT, WM_SYSCOMMAND,
};

thread_local! { // the hooks give their functions no value of their own
    static CHROME: OnceCell<Arc<Chrome>> = const { OnceCell::new() };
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

/// Whether a button of the mouse is down.
pub fn clicks() -> bool {
    let state =
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|button| unsafe { GetAsyncKeyState(button as i32) }).into_iter().fold(0, |a, b| a | b);
    // the lowest bit: one has gone down since somebody last asked. Windows does not tell when, but not after the last input
    if state < 0 || state & 1 != 0 && win::idle() < JUST {
        *CLICKED.lock().unwrap() = Some(Instant::now());
    }
    state < 0
}

/// Whether the hands of the user are at work: they type, or press a button of the mouse. A mouse that only moves does not count.
pub fn hands_work() -> bool {
    clicks() || win::typed(TYPES) || CLICKED.lock().unwrap().is_some_and(|at| at.elapsed() < JUST)
}

/// Before an action: the window that would get the front back. Windows can leave out the event for it. One of the app itself counts only before
/// its `first` action: later it can have taken the front by that.
fn note_front(first: bool) {
    let front = win::front();
    if front != 0 && (ours(front).is_none() || first && user_is_in(front)) {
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

/// Runs until this Chrome ends; then Windows takes the hook away together with the thread.
pub fn watch(chrome: Arc<Chrome>) {
    let (pid, process) = (chrome.pid, chrome.process.as_raw_handle());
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
        let class = wide("STATIC".as_ref());
        let (none, name) = (ptr::null_mut(), ptr::null());
        let window = CreateWindowExW(0, class.as_ptr(), name, 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), none, ptr::null());
        // a copy of what the keyboards send: unlike a hook it cannot hold up a key of the user
        let keyboards = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        RegisterRawInputDevices(&keyboards, 1, mem::size_of::<RAWINPUTDEVICE>() as u32);
        let mut message = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            key(&message);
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
/// Also the window of a job in the user's Chrome, or 0.
fn ours(window: isize) -> Option<(u32, isize)> {
    let (main, desktop) = (owner(window), is_desktop(owner(window)));
    let (chrome, pids) = (CHROME_PID.load(Ordering::SeqCst), [win::process_of(window), win::process_of(main)]);
    if main == 0 {
        return None;
    }
    if chrome != 0 && pids.contains(&chrome) {
        return Some((chrome, 0));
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

/// For --front. From now on this window is the place of the user, so nothing takes the front back from it. Returns whether it has the front.
pub fn bring(window: isize) -> bool {
    let (from, before) = (win::front(), FRONT.swap(window, Ordering::SeqCst));
    TOOK.lock().unwrap().take_if(|(took, _, _)| owner(*took) == owner(window)); // it has not taken it by itself
    if minimized(owner(window)) {
        come_up(owner(window));
    }
    if owner(from) != owner(window) {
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

/// The only place where the engine sets the front: to give it back, or for --front. Windows mostly refuses that to a program without a window, whatever
/// the time since the last input. But the window that has the front may pass it on, and this command of Windows makes it do that. One that is
/// busy for long would do it only later, when the user can have come to it: then it gets the command only when they have touched nothing.
/// An app from the Store has the front a moment before Windows shows it. When the engine takes it away in that moment, the app stays hidden, and
/// when the app passes it on itself, it does not.
fn give_back(from: isize, to: isize) {
    if !sleeps(from) && unsafe { SetForegroundWindow(to as HWND) } != 0 {
        return;
    }
    thread::spawn(move || {
        let start = Instant::now();
        let wanted = || start.elapsed() < Duration::from_secs(2) || took(from);
        while !answers(from) {
            if !wanted() || !exists(from) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if wanted() {
            unsafe { PostMessageW(from as HWND, WM_SYSCOMMAND, SC_HOTKEY as usize, to) };
        }
    });
}

/// Windows keeps a program from taking the front only while the user works, and never from the desktop. So a page or an app that opens a
/// window could take it from a user who watches a film.
unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let window = window as isize;
    let by_user = by_user(window);
    // Windows tells it a moment before it is so, and also of a window that it then keeps from the front
    let end = Instant::now() + Duration::from_millis(50);
    while owner(win::front()) != owner(window) {
        if Instant::now() > end {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let before = FRONT.load(Ordering::SeqCst);
    let app = ours(window);
    let there = match app {
        Some((_, own)) if own != 0 => owner(before) == own,
        _ => ours(before) == app,
    };
    if app.is_none() || there || by_user || HANDS.load(Ordering::SeqCst) {
        FRONT.store(window, Ordering::SeqCst); // the user went there, or was there already: from now on it is their place
        if let Some(took) = TOOK.lock().unwrap().as_mut() {
            took.2 |= window != took.0;
        }
        browsers::visited(window);
    } else {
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
    }
}
