//! The windows of the desktop: finding them, and showing one on the side screen while the steps run. Nothing here activates one.

use super::browsers;
use super::start::package_id;
use crate::engine::split::Room;
use crate::engine::watch;
pub use crate::engine::win::process_of as pid_of;
use crate::engine::win::{self, limited, Spot};
use crate::name;
use crate::refuse;
use crate::start::wide;
use std::collections::BTreeMap;
use std::iter::successors;
use std::sync::mpsc::sync_channel;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{mem, ptr};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Whether the program of this window was started in the last 15 seconds, so that it can still load.
pub fn is_new(window: isize) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() + 11_644_473_600); // since 1601
    refuse::started(pid_of(window)).is_none_or(|start| start / 10_000_000 + 15 > now)
}

/// The window of the program itself. Windows draws the frame of a store app in a program of its own, and the app is in it, or beside it while
/// it is minimized.
fn inner(window: isize) -> isize {
    if class(window) != "ApplicationFrameWindow" {
        return window;
    }
    let (class, title) = (wide("Windows.UI.Core.CoreWindow".as_ref()), wide(title(window).as_ref()));
    let mut app = unsafe { FindWindowExW(window as HWND, ptr::null_mut(), class.as_ptr(), ptr::null()) };
    if app.is_null() {
        app = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    }
    if app.is_null() {
        window
    } else {
        app as isize
    }
}

/// The process of the program itself.
pub fn app_pid(window: isize) -> u32 {
    pid_of(inner(window))
}

/// The name of the package that a store app comes in, as "Microsoft.WindowsCalculator": the same in every language. "" for all others.
pub fn package(window: isize) -> String {
    package_id(app_pid(window)).and_then(|id| id.split('_').next().map(str::to_string)).unwrap_or_default()
}

/// Whether Windows hides the window, though it counts as visible.
pub fn cloaked(window: isize) -> bool {
    let mut why = 0u32;
    unsafe { DwmGetWindowAttribute(window as HWND, DWMWA_CLOAKED as u32, (&raw mut why).cast(), 4) };
    why != 0
}

/// Whether Windows keeps the window for later, as that of a store app that sleeps: nobody can see it.
pub fn sleeps(window: isize) -> bool {
    cloaked(window) && matches!(class(window).as_str(), "ApplicationFrameWindow" | "Windows.UI.Core.CoreWindow")
}

/// The name of the program without ".exe".
pub fn program(window: isize) -> String {
    let Some(file) = refuse::file_of(app_pid(window)) else { return "?".into() };
    let is_exe = file.extension().is_some_and(|end| end.eq_ignore_ascii_case("exe"));
    let name = if is_exe { file.file_stem() } else { file.file_name() };
    name.unwrap_or_default().to_string_lossy().into()
}

/// What the file of the program says that it is, its FileDescription and its ProductName, in each language that it has.
pub fn names_in_file(window: isize) -> Vec<String> {
    let Some(file) = refuse::file_of(app_pid(window)).map(|file| wide(file.as_os_str())) else { return Vec::new() };
    let mut info = vec![0u8; unsafe { GetFileVersionInfoSizeW(file.as_ptr(), ptr::null_mut()) } as usize];
    if info.is_empty() || unsafe { GetFileVersionInfoW(file.as_ptr(), 0, info.len() as u32, info.as_mut_ptr().cast()) } == 0 {
        return Vec::new();
    }
    // numbers of two bytes, or the letters of a text
    let values = |of: &str| {
        let (of, mut at, mut count) = (wide(of.as_ref()), ptr::null_mut(), 0);
        let found = unsafe { VerQueryValueW(info.as_ptr().cast(), of.as_ptr(), &mut at, &mut count) } != 0 && !at.is_null();
        if found {
            unsafe { std::slice::from_raw_parts(at.cast::<u16>(), count as usize) }
        } else {
            &[]
        }
    };
    // for these the count is one of bytes
    let languages = values("\\VarFileInfo\\Translation");
    let languages = languages[..languages.len() / 2].as_chunks::<2>().0.iter();
    let names = languages.flat_map(|language| {
        ["FileDescription", "ProductName"].map(|name| {
            let text = values(&format!("\\StringFileInfo\\{:04x}{:04x}\\{name}", language[0], language[1]));
            String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
        })
    });
    // each program of Windows has the name of Windows as its product
    names.filter(|name| !name.contains("Operating System")).collect()
}

pub fn title(window: isize) -> String {
    let mut text = [0u16; 512];
    let n = unsafe { GetWindowTextW(window as HWND, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..n as usize])
}

pub fn class(window: isize) -> String {
    let mut text = [0u16; 256];
    let n = unsafe { GetClassNameW(window as HWND, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..n as usize])
}

/// The class of Windows that a class of the program is made from: "Button" for a "TBitBtn".
pub fn real_class(window: isize) -> String {
    let mut text = [0u16; 256];
    let n = unsafe { RealGetWindowClassW(window as HWND, text.as_mut_ptr(), text.len() as u32) };
    String::from_utf16_lossy(&text[..n as usize])
}

pub fn is_chromium(window: isize) -> bool {
    class(window) == "Chrome_WidgetWin_1"
}

/// The browser itself, which has tabs and bookmarks around its page.
pub fn is_chrome(window: isize) -> bool {
    is_chromium(window) && browsers::BROWSERS.iter().any(|browser| program(window).eq_ignore_ascii_case(browser.program))
}

pub fn root(window: isize) -> isize {
    match unsafe { GetAncestor(window as HWND, GA_ROOT) } {
        root if root.is_null() => window,
        root => root as isize,
    }
}

/// The windows that a dialog or a menu belongs to: the one that has opened it, the one that has opened that, and so on.
pub fn above(window: isize) -> Vec<isize> {
    let up = |window: &isize| Some(unsafe { GetWindow(*window as HWND, GW_OWNER) } as isize).filter(|up| *up != 0);
    successors(up(&root(window)), up).collect()
}

/// The main window that a dialog or a menu belongs to.
pub fn owner(window: isize) -> isize {
    above(window).pop().unwrap_or(root(window))
}

/// The dialog without a title that has the keys of this window. Not every program takes the window behind such a dialog out of use.
pub fn bare_dialog(window: isize) -> Option<isize> {
    let at = queue_of(window).hwndActive as isize;
    Some(at).filter(|at| ![0, window].contains(at) && owner(*at) == owner(window) && title(*at).is_empty() && has_bar(*at))
}

/// Whether the window has a title bar, also an empty one. A menu has none.
pub fn has_bar(window: isize) -> bool {
    let style = unsafe { GetWindowLongW(window as HWND, GWL_STYLE) } as u32;
    style & WS_CAPTION == WS_CAPTION
}

pub fn minimized(window: isize) -> bool {
    unsafe { IsIconic(window as HWND) != 0 }
}

pub fn maximized(window: isize) -> bool {
    unsafe { IsZoomed(window as HWND) != 0 }
}

pub fn exists(window: isize) -> bool {
    unsafe { IsWindow(window as HWND) != 0 }
}

/// The time without a key or the mouse after which the user is away: an app that they left in front works in full then.
pub const AWAY: Duration = Duration::from_secs(120);

/// Whether the user works in the program of this window now: the front window belongs to the same process, or takes its keyboard
/// from the same queue. The focus is one for all windows there, so a step that moves it would take the user's letters.
pub fn user_is_in(window: isize) -> bool {
    works_in(window, if browsers::has_opened(window) { browsers::LOCKED } else { AWAY })
}

/// The same with another time after which they are away.
pub fn works_in(window: isize, away: Duration) -> bool {
    let front = win::front();
    if front == 0 || !exists(window) || win::idle() > away || watch::took(front) {
        return false;
    }
    app_pid(front) == app_pid(window) || queue_of(window).hwndActive as isize == front
}

/// Whether the front window is this one, a dialog of it, or the one that it belongs to.
pub fn shares_front(window: isize) -> bool {
    owner(win::front()) == owner(window)
}

/// Whether no step may act in this window now. Where the user has its own window in front, that is so only while their hands are at work. In
/// another window of its program a step would take the focus from the one in front, so there it is so for as long as they work in that.
pub fn is_busy(window: isize) -> bool {
    if shares_front(window) {
        watch::hands_work() && !watch::took(win::front())
    } else {
        user_is_in(window)
    }
}

/// Which windows have the focus and the mouse in the thread of this one, and whether a menu is open there.
pub fn queue_of(window: isize) -> GUITHREADINFO {
    let empty = GUITHREADINFO { cbSize: mem::size_of::<GUITHREADINFO>() as u32, ..unsafe { mem::zeroed() } };
    let (mut info, thread) = (empty, unsafe { GetWindowThreadProcessId(window as HWND, ptr::null_mut()) });
    // for thread 0, which a closed window has, Windows would answer about the front window
    if thread != 0 && unsafe { GetGUIThreadInfo(thread, &mut info) } != 0 {
        info
    } else {
        empty
    }
}

/// Whether this window, or a dialog of it, is the one in front: then its place belongs to the user, also while they only read.
pub fn in_front(window: isize) -> bool {
    let front = win::front();
    owner(front) == window && !watch::took(front)
}

/// Whether this is the desktop or the taskbar, and not a window of a program.
pub fn is_desktop(window: isize) -> bool {
    window == 0 || ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class(window).as_str())
}

/// Whether no program is in front, only the desktop or the taskbar.
pub fn on_desktop() -> bool {
    is_desktop(win::front())
}

/// The windows from the front to the back, without those of these programs and without what Offhandy itself draws.
pub fn windows(without: &[u32]) -> Vec<isize> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> i32 {
        if IsWindowVisible(window) != 0 {
            let (r, window) = (win::rect(window as isize), window as isize);
            let class = class(window);
            if (minimized(window) || r.right - r.left > 50 && r.bottom - r.top > 20) && !class.starts_with(name::WINDOWS) {
                (*(found as *mut Vec<isize>)).push(window);
            }
        }
        1
    }
    let mut found: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found.retain(|w| !without.contains(&pid_of(*w)));
    found
}

/// Whether this window shows no page now, and cannot come up without the front.
pub fn asleep(window: isize) -> bool {
    minimized(window) && is_chromium(window)
}

/// These windows with their dialogs and menus.
pub fn with_dialogs(main: Vec<isize>, every: &[isize]) -> Vec<isize> {
    let more: Vec<isize> = every.iter().copied().filter(|w| !main.contains(w) && above(*w).iter().any(|up| main.contains(up))).collect();
    [main, more].concat()
}

// ---------------------------------------------------------------- what changed

/// When a window last reported a change of its controls.
static CHANGES: Mutex<BTreeMap<isize, Instant>> = Mutex::new(BTreeMap::new());

pub fn last_change(windows: &[isize]) -> Option<Instant> {
    let changes = CHANGES.lock().unwrap();
    windows.iter().filter_map(|w| changes.get(w).copied()).max()
}

/// Listens to the accessibility events of a program for as long as a run works in it.
pub struct Watch {
    /// Its number, and its handle: for as long as that is open, no other thread on the PC gets the number.
    thread: (u32, JoinHandle<()>),
}

impl Watch {
    /// None when Windows does not let it listen now.
    pub fn new(pid: u32) -> Option<Watch> {
        unsafe extern "system" fn on_change(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
            if !window.is_null() && object != OBJID_CURSOR {
                CHANGES.lock().unwrap().insert(root(window as isize), Instant::now());
            }
        }
        let (ready, number) = sync_channel(0); // so that a thread that starts too late knows that nobody will end it
                                               // a thread of its own: Windows delivers the events to the message loop of the thread that asked for them
        let thread = thread::spawn(move || unsafe {
            let hook = SetWinEventHook(EVENT_OBJECT_CREATE, 0x80FF, ptr::null_mut(), Some(on_change), pid, 0, WINEVENT_OUTOFCONTEXT);
            let mut message = mem::zeroed();
            PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE); // now the thread has a queue for the end
            let wanted = ready.send((GetCurrentThreadId(), !hook.is_null())).is_ok();
            while wanted && !hook.is_null() && GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {}
        });
        let (number, _) = number.recv_timeout(Duration::from_secs(3)).ok().filter(|(_, hears)| *hears)?;
        Some(Watch { thread: (number, thread) })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread.0, WM_QUIT, 0, 0) };
    }
}

// ---------------------------------------------------------------- where the windows stand

const KEEP: SET_WINDOW_POS_FLAGS = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
/// The seconds for moving a window. One that hangs just then would hold up the engine.
const MOVE: u64 = 2;

/// Whether the window works through its messages. One that hangs would hold up the engine.
pub fn answers(window: isize) -> bool {
    let mut answer = 0;
    unsafe { SendMessageTimeoutW(window as HWND, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 2000, &mut answer) != 0 }
}

/// An app that Windows did not let in front has a red button in the taskbar.
pub fn stop_flash(window: isize) {
    let stop =
        FLASHWINFO { cbSize: mem::size_of::<FLASHWINFO>() as u32, hwnd: window as HWND, dwFlags: FLASHW_STOP, uCount: 0, dwTimeout: 0 };
    unsafe { FlashWindowEx(&stop) };
}

pub fn to_back(window: isize) {
    unsafe { SetWindowPos(window as HWND, HWND_BOTTOM, 0, 0, 0, 0, KEEP) };
}

fn put_at(window: isize, r: RECT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe { SetWindowPos(window as HWND, ptr::null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// The screens without their taskbars.
pub fn screens() -> Vec<RECT> {
    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> i32 {
        let mut info = MONITORINFO { cbSize: mem::size_of::<MONITORINFO>() as u32, ..mem::zeroed() };
        GetMonitorInfoW(handle, &mut info);
        (*(found as *mut Vec<RECT>)).push(info.rcWork);
        1
    }
    let mut screens: Vec<RECT> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(each), &mut screens as *mut _ as LPARAM) };
    screens
}

/// How many of 49 points of this window the user sees, and does not see another window there.
pub fn points_in_sight(window: isize) -> usize {
    let r = win::rect(window);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (0..49).filter(|i| seen_at(window, r.left + w * (i % 7 + 1) / 8, r.top + h * (i / 7 + 1) / 8)).count()
}

pub fn seen_at(window: isize, x: i32, y: i32) -> bool {
    root(unsafe { WindowFromPoint(POINT { x, y }) } as isize) == window
}

pub fn topmost(window: isize) -> bool {
    unsafe { GetWindowLongW(window as HWND, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}

/// Above the other windows, without the focus. But one in which the user works stays above it, except for the Claude app: beside that they
/// watch the job.
fn lift(window: isize) {
    let (r, front) = (win::rect(window), win::front());
    let f = win::rect(front);
    let over = f.left < r.right && f.right > r.left && f.top < r.bottom && f.bottom > r.top;
    unsafe {
        if over && !topmost(front) && user_is_in(front) && !program(front).eq_ignore_ascii_case("claude") {
            SetWindowPos(window as HWND, front as HWND, 0, 0, 0, 0, KEEP);
        } else if !topmost(window) {
            SetWindowPos(window as HWND, HWND_TOPMOST, 0, 0, 0, 0, KEEP);
            SetWindowPos(window as HWND, HWND_NOTOPMOST, 0, 0, 0, 0, KEEP);
        }
        for y in [r.top + 1, r.top] {
            // Chrome sees only by a move that its window is not covered any more
            SetWindowPos(window as HWND, ptr::null_mut(), r.left, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// A window with a title bar and a size that can change, and no dialog, overlay or tool window.
fn ordinary(window: isize) -> bool {
    has_bar(window) && can_be_sized(window) && is_main(window)
}

pub fn can_be_sized(window: isize) -> bool {
    unsafe { GetWindowLongW(window as HWND, GWL_STYLE) as u32 & WS_THICKFRAME != 0 }
}

/// No dialog, overlay or tool window.
pub fn is_main(window: isize) -> bool {
    let style = unsafe { GetWindowLongW(window as HWND, GWL_EXSTYLE) } as u32;
    style & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW) == 0 && owner(window) == window
}

/// What the engine has done to a window for a session, until it takes that back.
struct Changed {
    window: isize,
    pid: u32,
    session: String,
    /// Where it was before it went to the side screen. A window that Windows has snapped to an edge has two places.
    was: Option<(WINDOWPLACEMENT, RECT)>,
    /// Where it stands there. Somewhere else it is because the user wants it so.
    place: [i32; 2],
    /// input::activate has told it that it is the active one.
    active: bool,
    /// The last run of the session.
    last: Instant,
    /// The job is done, so all this ends as soon as the window answers.
    over: bool,
}

static CHANGED: Mutex<Vec<Changed>> = Mutex::new(Vec::new());

/// The windows that --size has given a size or a place, with their process and the session, until its job is done.
static SIZED: Mutex<Vec<(isize, u32, String)>> = Mutex::new(Vec::new());

fn corner(window: isize) -> [i32; 2] {
    let r = win::rect(window);
    [r.left, r.top]
}

pub fn placement(window: isize) -> WINDOWPLACEMENT {
    let mut was = WINDOWPLACEMENT { length: mem::size_of::<WINDOWPLACEMENT>() as u32, ..unsafe { mem::zeroed() } };
    unsafe { GetWindowPlacement(window as HWND, &mut was) };
    was
}

/// The entry of a window, which a job uses from now on.
fn entry<'a>(all: &'a mut Vec<Changed>, window: isize, session: &str) -> &'a mut Changed {
    let pid = pid_of(window);
    let at = all.iter().position(|c| c.window == window && c.pid == pid).unwrap_or(all.len());
    if at == all.len() {
        all.push(Changed {
            window,
            pid,
            session: session.into(),
            was: None,
            place: [0; 2],
            active: false,
            last: Instant::now(),
            over: false,
        });
    }
    let entry = &mut all[at];
    (entry.over, entry.session, entry.last) = (false, session.into(), Instant::now());
    entry
}

pub fn activated(window: isize, session: &str) {
    entry(&mut CHANGED.lock().unwrap(), window, session).active = true;
}

/// Puts a window in this place, above the others there.
pub fn stand_at(window: isize, spot: Spot) {
    let normal = RECT { left: spot.x, top: spot.y, right: spot.x + spot.w, bottom: spot.y + spot.h };
    let there = WINDOWPLACEMENT { flags: 0, showCmd: SW_SHOWNOACTIVATE as u32, rcNormalPosition: normal, ..placement(window) };
    limited(MOVE, move || {
        unsafe { SetWindowPlacement(window as HWND, &there) };
        lift(window);
    });
}

/// Whether a job has put this window on the side screen and has not taken it back yet.
pub fn is_shown(window: isize) -> bool {
    CHANGED.lock().unwrap().iter().any(|c| c.window == window && c.pid == pid_of(window) && c.was.is_some())
}

/// Puts the window of a job in the place where the user can watch it. True when it has moved. A minimized one stays so, because the user has
/// put it away, but with `up` it comes up there.
pub fn show(windows: &[isize], up: bool, room: impl Fn(isize) -> Option<Room>, session: &str) -> bool {
    let main: Vec<isize> = windows.iter().copied().filter(|w| ordinary(*w)).collect();
    for window in main.iter().copied() {
        let mut all = CHANGED.lock().unwrap();
        if all.iter().any(|c| c.window == window && c.pid == pid_of(window)) {
            entry(&mut all, window, session); // it stays until this session is done, also when another one has brought it there
        }
        drop(all);
        if is_sized(window, session)
            || user_is_in(window)
            || in_front(window)
            || minimized(window) && !(up && can_come_up(window))
            || !minimized(window) && points_in_sight(window) > 24
            || !answers(window)
        {
            continue;
        }
        let mut all = CHANGED.lock().unwrap();
        if entry(&mut all, window, session).was.is_some() {
            if !minimized(window) {
                // the user can minimize it to get rid of it
                limited(MOVE, move || lift(window));
            }
        } else if main.len() == 1 {
            drop(all); // the windows of the user can take a while
            let Some(room) = room(window) else { return false };
            let mut all = CHANGED.lock().unwrap();
            let shown = entry(&mut all, window, session);
            shown.was.get_or_insert((placement(window), win::rect(window)));
            if minimized(window) {
                make_inactive(window); // one that still believes what input::activate has told it would take the front
            }
            stand_at(window, room.spot);
            shown.place = corner(window);
            return true;
        }
    }
    false
}

/// A run of this session has ended.
pub fn used(session: &str) {
    CHANGED.lock().unwrap().iter_mut().filter(|c| c.session == session).for_each(|c| c.last = Instant::now());
}

/// Ends the job of this session, or of each one that had no run for this time. A window that hangs gets its turn in a later call.
pub fn put_back(session: Option<&str>, quiet: Duration) {
    let mut all = CHANGED.lock().unwrap();
    for c in all.iter_mut().filter(|c| session.map_or(c.last.elapsed() > quiet, |session| c.session == session)) {
        c.over = true;
    }
    let over: Vec<isize> = all.iter().filter(|c| c.over).map(|c| c.window).collect();
    drop(all);
    SIZED.lock().unwrap().retain(|(window, pid, of)| Some(of.as_str()) != session && pid_of(*window) == *pid);
    for window in over {
        let there = answers(window); // it can take 2 s, so not with the lock
        let mut all = CHANGED.lock().unwrap();
        all.retain_mut(|c| c.window != window || !c.over || pid_of(window) == c.pid && !(there && c.end()));
    }
}

impl Changed {
    /// The window goes back to its old place behind the others, and is not the active one any more. One that the user works in, or
    /// has moved or minimized, stays where it is. False when something is left to do.
    fn end(&mut self) -> bool {
        let window = self.window;
        if in_front(window) {
            return true;
        }
        self.go_back();
        if self.active && user_is_in(window) {
            return false; // the message could move the focus of the user in another window of the program
        }
        if self.active {
            make_inactive(window);
        }
        true
    }

    /// From the side screen to the old place, unless the user has moved or minimized it there.
    fn go_back(&mut self) {
        let (window, stands) = (self.window, self.stands());
        if let Some((was, rect)) = self.was.take().filter(|_| !minimized(window) && stands) {
            limited(MOVE, move || {
                to_back(window);
                restore(window, was, rect);
            });
        }
    }

    /// Whether it is where it was put on the side screen, or comes up there from minimized.
    fn stands(&self) -> bool {
        let r = normal_place(self.window);
        // some apps move a little by themselves
        [r.left, r.top].iter().zip(self.place).all(|(now, put)| (now - put).abs() < 50)
    }
}

// ---------------------------------------------------------------- the size that a job has asked for

pub fn is_sized(window: isize, session: &str) -> bool {
    SIZED.lock().unwrap().iter().any(|(sized, pid, of)| *sized == window && *pid == pid_of(window) && of == session)
}

/// Where a window stands when it is neither minimized nor maximized.
pub fn normal_place(window: isize) -> RECT {
    if minimized(window) || maximized(window) {
        on_screen(placement(window).rcNormalPosition)
    } else {
        win::rect(window)
    }
}

/// The place of a WINDOWPLACEMENT in pixels of the screen: Windows counts it from the taskbar when that is at the top or the left.
fn on_screen(r: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: mem::size_of::<MONITORINFO>() as u32, ..unsafe { mem::zeroed() } };
    unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info) };
    let (x, y) = (info.rcWork.left - info.rcMonitor.left, info.rcWork.top - info.rcMonitor.top);
    RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y }
}

/// Where a window will stand for --size, before that gives it another place: one on the side screen goes back first.
pub fn will_stand(window: isize) -> RECT {
    let (all, pid) = (CHANGED.lock().unwrap(), pid_of(window));
    let shown = all.iter().find(|c| c.window == window && c.pid == pid && c.stands());
    match shown.and_then(|c| c.was) {
        Some((was, rect)) if was.showCmd as i32 == SW_SHOWNORMAL => rect,
        Some((was, _)) => on_screen(was.rcNormalPosition),
        None => normal_place(window),
    }
}

/// Before --size: a window on the side screen goes back to its place. With `stays` it does not go there again until the job is done, because it
/// would get another size there.
pub fn before_size(window: isize, session: &str, stays: bool) {
    let pid = pid_of(window);
    if minimized(window) {
        make_inactive(window);
    }
    if let Some(c) = CHANGED.lock().unwrap().iter_mut().find(|c| c.window == window && c.pid == pid) {
        if !minimized(window) {
            c.go_back();
        } else if let Some((was, rect)) = c.was.take().filter(|_| c.stands()) {
            // the user has minimized it there: it stays so, and comes up in its old place
            let flags = if was.showCmd as i32 == SW_SHOWMAXIMIZED { WPF_RESTORETOMAXIMIZED } else { was.flags };
            let there = WINDOWPLACEMENT { flags, showCmd: SW_SHOWMINIMIZED as u32, ..was };
            limited(MOVE, move || restore(window, there, rect));
        }
    }
    note_size(window, session, stays);
}

pub fn note_size(window: isize, session: &str, stays: bool) {
    let mut sized = SIZED.lock().unwrap();
    sized.retain(|(other, ..)| *other != window);
    if stays {
        sized.push((window, pid_of(window), session.into()));
    }
}

/// Changes a window without making it the active one. Larger or somewhere else it would lie over a window of the user, so it goes to the back,
/// unless it is one that always lies above the others.
fn behind(window: isize, work: impl FnOnce() + Send + 'static) {
    let above = topmost(window);
    limited(MOVE, move || {
        work();
        to_back(window);
        if above {
            unsafe { SetWindowPos(window as HWND, HWND_TOPMOST, 0, 0, 0, 0, KEEP) };
        }
    });
}

pub fn maximize(window: isize) {
    let there = WINDOWPLACEMENT { showCmd: SW_SHOWMAXIMIZED as u32, ..placement(window) };
    behind(window, move || restore(window, there, win::rect(window)));
}

pub fn minimize(window: isize) {
    behind(window, move || _ = unsafe { ShowWindow(window as HWND, SW_SHOWMINNOACTIVE) });
}

/// A minimized window comes up as it was before that, also maximized.
pub fn come_up(window: isize) {
    behind(window, move || _ = unsafe { ShowWindow(window as HWND, SW_SHOWNOACTIVATE) });
}

/// Neither minimized nor maximized nor at an edge.
pub fn normal(window: isize) {
    let there = WINDOWPLACEMENT { flags: 0, showCmd: SW_SHOWNOACTIVATE as u32, ..placement(window) };
    behind(window, move || _ = unsafe { SetWindowPlacement(window as HWND, &there) });
}

pub fn put(window: isize, size: Option<[i32; 2]>, at: Option<[i32; 2]>) {
    let ([w, h], [x, y]) = (size.unwrap_or_default(), at.unwrap_or_default());
    let keep = if size.is_none() { SWP_NOSIZE } else { 0 } | if at.is_none() { SWP_NOMOVE } else { 0 };
    behind(window, move || _ = unsafe { SetWindowPos(window as HWND, ptr::null_mut(), x, y, w, h, keep | SWP_NOZORDER | SWP_NOACTIVATE) });
}

/// Changes a window of the user, which stays as far in front as it is. False when it takes too long.
fn in_order(window: isize, work: impl FnOnce() + Send + 'static) -> bool {
    let done = limited(MOVE, move || {
        let above = unsafe { GetWindow(window as HWND, GW_HWNDPREV) };
        work();
        // the first one below those that always lie above the others stays that, and behind one of these it could become one of them
        if !above.is_null() && topmost(above as isize) == topmost(window) {
            unsafe { SetWindowPos(window as HWND, above, 0, 0, 0, 0, KEEP) };
        }
    });
    done.is_some()
}

/// Puts a window of the user in this place, neither minimized nor maximized. The one that they work in goes on being the active one.
pub fn move_to(window: isize, place: RECT) -> bool {
    in_order(window, move || {
        if maximized(window) {
            let there = WINDOWPLACEMENT { flags: 0, showCmd: SW_SHOWNOACTIVATE as u32, rcNormalPosition: place, ..placement(window) };
            unsafe { SetWindowPlacement(window as HWND, &there) };
        }
        put_at(window, place);
    })
}

/// Gives it its old place again, also maximized.
pub fn move_back(window: isize, was: WINDOWPLACEMENT, rect: RECT) -> bool {
    in_order(window, move || give_place(window, was, rect))
}

/// A place from before, without taking the front.
fn restore(window: isize, was: WINDOWPLACEMENT, rect: RECT) {
    give_place(window, was, rect);
    to_back(window);
}

fn give_place(window: isize, mut was: WINDOWPLACEMENT, rect: RECT) {
    let (handle, show) = (window as HWND, was.showCmd as i32);
    unsafe {
        if show == SW_SHOWMAXIMIZED {
            // Windows makes a window active that it maximizes, but not one that is out of use. By way of minimized, a browser and apps from the
            // Store came to the front. The one in front is active already, and out of use it would lose the keyboard of the user.
            let in_use = win::front() != window && EnableWindow(handle, 0) == 0;
            SetWindowPlacement(handle, &was);
            if in_use {
                EnableWindow(handle, 1);
            }
        } else {
            was.showCmd = if show == SW_SHOWMINIMIZED { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE } as u32;
            SetWindowPlacement(handle, &was);
            if show != SW_SHOWMINIMIZED {
                put_at(window, rect);
            }
        }
    }
}

fn make_inactive(window: isize) {
    if win::front() == window {
        return; // it is the active one, whoever has told it so
    }
    for message in [WM_ACTIVATE, WM_NCACTIVATE] {
        unsafe { SendMessageTimeoutW(window as HWND, message, 0, 0, SMTO_ABORTIFHUNG, 500, ptr::null_mut()) };
    }
}

/// Whether --size can bring it up from minimized. A browser, an app made like one and an app from the Store take the front then.
pub fn can_come_up(window: isize) -> bool {
    !is_chromium(window) && class(window) != "ApplicationFrameWindow"
}
