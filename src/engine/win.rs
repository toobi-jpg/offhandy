//! What the engine needs from Windows itself. Nothing here activates a window, sets the front, or sends input.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::iter::successors;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use std::{mem, ptr};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, WAIT_OBJECT_0};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Profile, SHGetKnownFolderPath, SHQueryUserNotificationState, QUNS_BUSY,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    SetWindowPos, GW_OWNER, HWND_BOTTOM, HWND_MESSAGE, MONITORINFOF_PRIMARY, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_SHOWNOACTIVATE,
};

pub const SHOW_NO_ACTIVATE: u16 = SW_SHOWNOACTIVATE as u16;

fn wide(text: &str) -> Vec<u16> {
    crate::start::wide(text.as_ref())
}

/// Where a browser is installed.
pub fn browser_path(program: &str) -> Option<PathBuf> {
    let key = wide(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}.exe"));
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
        let (mut path, mut size) = ([0u16; 1024], 2048);
        let code =
            unsafe { RegGetValueW(root, key.as_ptr(), ptr::null(), RRF_RT_REG_SZ, ptr::null_mut(), path.as_mut_ptr().cast(), &mut size) };
        (code == 0).then(|| String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]).into())
    })
}

/// A number that the administrator or the user has set in this key as a policy.
pub fn policy(key: &str, name: &str) -> Option<u32> {
    let (key, name) = (wide(&format!(r"SOFTWARE\Policies\{key}")), wide(name));
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
        let (mut value, mut size) = (0u32, 4);
        let to = (&mut value as *mut u32).cast();
        let code = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), to, &mut size) };
        (code == 0).then_some(value)
    })
}

/// The folder of the user for downloads, which can be on another drive.
pub fn downloads() -> Option<PathBuf> {
    folder(&FOLDERID_Downloads)
}

/// The folder of the user, whatever the environment says about it.
pub fn profile() -> Option<PathBuf> {
    folder(&FOLDERID_Profile)
}

/// The folder in which the programs of the user keep their files.
pub fn local() -> Option<PathBuf> {
    folder(&FOLDERID_LocalAppData)
}

fn folder(which: &GUID) -> Option<PathBuf> {
    unsafe {
        let mut path = ptr::null_mut();
        if SHGetKnownFolderPath(which, 0, ptr::null_mut(), &mut path) != 0 {
            return None;
        }
        let length = (0..).take_while(|i| *path.add(*i) != 0).count();
        let folder = OsString::from_wide(std::slice::from_raw_parts(path, length));
        CoTaskMemFree(path.cast());
        Some(folder.into())
    }
}

/// The reading and the writing end of a new pipe. No other program gets them by accident.
pub fn pipe() -> io::Result<(File, File)> {
    let (mut read, mut write) = (ptr::null_mut(), ptr::null_mut());
    unsafe {
        if CreatePipe(&mut read, &mut write, ptr::null(), 1 << 20) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((File::from_raw_handle(read), File::from_raw_handle(write)))
    }
}

/// Whether the other end of a pipe is still there.
pub fn connected(pipe: &File) -> bool {
    unsafe { PeekNamedPipe(pipe.as_raw_handle(), ptr::null_mut(), 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) != 0 }
}

pub fn ended(process: &OwnedHandle, milliseconds: u32) -> bool {
    unsafe { WaitForSingleObject(process.as_raw_handle(), milliseconds) == WAIT_OBJECT_0 }
}

/// Does work that waits for the window of another program. When that window hangs, the work stays behind in a thread of its own.
pub fn limited<T: Send + 'static>(seconds: u64, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, answer) = channel();
    thread::Builder::new().spawn(move || _ = done.send(work())).ok()?;
    answer.recv_timeout(Duration::from_secs(seconds)).ok()
}

type TestUser = (isize, u64, bool, Option<Instant>);

/// What the tests say instead of Windows, because an invisible desktop has no front window and no input: the window, the
/// seconds since the last input, whether a program has just pressed a key, and when the user has pressed one.
pub static TEST_USER: Mutex<Option<TestUser>> = Mutex::new(None);

/// The same for a program that fills the whole screen.
pub static TEST_FULL: AtomicBool = AtomicBool::new(false);

/// The window in front. While the front changes there is none for a moment, so it asks again.
pub fn front() -> isize {
    static LAST: AtomicIsize = AtomicIsize::new(0);
    if let Some((window, ..)) = *TEST_USER.lock().unwrap() {
        return window;
    }
    let mut front = unsafe { GetForegroundWindow() } as isize;
    if front == 0 && LAST.load(Ordering::Relaxed) != 0 {
        // not each time where there is none for long, as on a locked PC
        for _ in 0..20 {
            thread::sleep(Duration::from_millis(5));
            front = unsafe { GetForegroundWindow() } as isize;
            if front != 0 {
                break;
            }
        }
    }
    LAST.store(front, Ordering::Relaxed);
    front
}

/// When a program last pressed a key.
pub static PRESSED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether a program has pressed a key in this last time. Windows counts that as input of the user.
pub fn pressed(last: Duration) -> bool {
    TEST_USER.lock().unwrap().is_some_and(|(_, _, key, _)| key) || PRESSED.lock().unwrap().is_some_and(|at| at.elapsed() < last)
}

/// The last input when an app had pressed a key itself to take the front, and when the user had last touched something before that.
static OF_APP: Mutex<Option<(u32, Instant)>> = Mutex::new(None);

/// The last input was no touch of the user: they last touched something at this time.
pub fn not_theirs(touched: Instant) {
    *OF_APP.lock().unwrap() = Some((last_input(), touched));
}

/// The last input when somebody pressed a key: at a keyboard, or a program that writes for the user, as one for dictation.
static TYPED: Mutex<Option<u32>> = Mutex::new(None);

pub fn note_key() {
    *TYPED.lock().unwrap() = Some(last_input());
}

/// Whether the user has pressed a key in this last time.
pub fn typed(last: Duration) -> bool {
    if let Some((.., at)) = *TEST_USER.lock().unwrap() {
        return at.is_some_and(|at| at.elapsed() < last);
    }
    TYPED.lock().unwrap().is_some_and(|tick| since(tick) < last)
}

fn last_input() -> u32 {
    let mut input = LASTINPUTINFO { cbSize: mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut input) };
    input.dwTime
}

/// The time since the user last touched the keyboard or the mouse.
pub fn idle() -> Duration {
    if let Some((_, seconds, ..)) = *TEST_USER.lock().unwrap() {
        return Duration::from_secs(seconds);
    }
    since(last_input())
}

/// The time since this input. When it was the key of an app: since the user last touched something before that.
fn since(input: u32) -> Duration {
    match *OF_APP.lock().unwrap() {
        // the key goes up a little later, and the engine can learn only after it that it was no key of the user
        Some((key, touched)) if (-500..=50).contains(&(input.wrapping_sub(key) as i32)) => touched.elapsed(),
        _ => ago(input),
    }
}

/// The time since this tick of Windows. A program can send input with a time of its own, also one that is still to come: that is now.
pub fn ago(tick: u32) -> Duration {
    let ms = unsafe { GetTickCount() }.wrapping_sub(tick);
    Duration::from_millis(if ms > u32::MAX - 60_000 { 0 } else { ms.into() })
}

/// A place on the screen in pixels, and how many of them a program calls one.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
}

/// A place on the leftmost side screen where the user can watch: 2/3 of its width, and not down to the bottom, so that something
/// of their own windows stays in sight there. None without a side screen, or while an app fills a whole screen, as a game does.
pub fn side_spot() -> Option<Spot> {
    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> i32 {
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(handle, &mut info);
        if info.dwFlags & MONITORINFOF_PRIMARY == 0 {
            let (mut dpi, mut same) = (96, 96);
            GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            (*(found as *mut Vec<(RECT, u32)>)).push((info.rcWork, dpi));
        }
        1
    }
    let mut sides: Vec<(RECT, u32)> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(each), &mut sides as *mut _ as LPARAM) };
    if fills_screen() {
        return None;
    }
    let (r, dpi) = sides.into_iter().min_by_key(|(r, _)| (r.left, r.top))?;
    let (w, h) = ((r.right - r.left) * 2 / 3, (r.bottom - r.top) * 17 / 20);
    Some(Spot { x: r.right - w - 16, y: r.top + 16, w, h, scale: dpi as f64 / 96.0 })
}

/// Whether an app fills a whole screen, as a game or a film does.
pub fn fills_screen() -> bool {
    if TEST_USER.lock().unwrap().is_some() {
        return TEST_FULL.load(Ordering::SeqCst);
    }
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) };
    state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN
}

pub fn rect(window: isize) -> RECT {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(window as HWND, &mut r) };
    r
}

pub fn process_of(window: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window as HWND, &mut pid) };
    pid
}

/// Whether it is a window of this Chrome that the user sees, and no menu or bubble, which belong to another window.
pub fn is_window_of(window: isize, pid: u32) -> bool {
    let (window, mut class) = (window as HWND, [0u16; 32]);
    process_of(window as isize) == pid && unsafe { IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() } && {
        let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) } as usize;
        String::from_utf16_lossy(&class[..n]) == "Chrome_WidgetWin_1"
    }
}

pub fn windows_of(pid: u32) -> Vec<isize> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> i32 {
        let (pid, windows) = &mut *(found as *mut (u32, Vec<isize>));
        if is_window_of(window as isize, *pid) {
            windows.push(window as isize);
        }
        1
    }
    let mut found = (pid, Vec::new());
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found.1
}

/// The window without a picture in which the browser that works with this profile takes orders; its title is the folder. 0 when none does.
pub fn running(profile: &Path) -> isize {
    let (class, name) = (wide("Chrome_MessageWindow"), crate::start::wide(profile.as_os_str()));
    unsafe { FindWindowExW(HWND_MESSAGE, ptr::null_mut(), class.as_ptr(), name.as_ptr()) as isize }
}

/// The parts of the window that show a web page. With some profiles the toolbar of Chrome is one too.
pub fn pages_in(window: isize) -> Vec<isize> {
    let class = wide("Chrome_RenderWidgetHostHWND");
    let next =
        |last: HWND| Some(unsafe { FindWindowExW(window as HWND, last, class.as_ptr(), ptr::null()) }).filter(|page| !page.is_null());
    let every = successors(next(ptr::null_mut()), |last| next(*last));
    every.filter(|page| unsafe { IsWindowVisible(*page) } != 0).map(|page| page as isize).collect()
}

/// The part of the window that shows the web page itself: the largest one.
pub fn page_window(window: isize) -> Option<isize> {
    let size = |page: &isize| {
        let r = rect(*page);
        i64::from(r.right - r.left) * i64::from(r.bottom - r.top)
    };
    pages_in(window).into_iter().max_by_key(size)
}

/// Where the web page stands on the screen.
pub fn page_rect(window: isize) -> Option<RECT> {
    page_window(window).map(rect)
}

/// Puts a window that has just opened in its place: never later, because then the place is the user's choice. Without a width it keeps its size.
pub fn put(window: isize, Spot { x, y, w, h, .. }: Spot) {
    let size = if w == 0 { SWP_NOSIZE } else { 0 };
    unsafe { SetWindowPos(window as HWND, ptr::null_mut(), x, y, w, h, size | SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS) };
}

/// The same for a small window that a page opens: beside the window of the page, in its own size.
pub fn put_beside(window: isize) {
    match side_spot() {
        Some(spot) => put(window, Spot { x: spot.x + 40, y: spot.y + 40, w: 0, ..spot }),
        None => put_behind(window),
    }
}

pub fn put_behind(window: isize) {
    unsafe { SetWindowPos(window as HWND, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS) };
}

/// While it lives, the waits of this program end on time: Windows else rounds them up to 16 ms.
pub struct OnTime;

impl OnTime {
    pub fn new() -> OnTime {
        unsafe { timeBeginPeriod(1) };
        OnTime
    }
}

impl Drop for OnTime {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_of_an_app_is_none_of_the_user() {
        let (now, before) = (unsafe { GetTickCount() }, Instant::now().checked_sub(Duration::from_secs(5)).unwrap());
        *OF_APP.lock().unwrap() = Some((now.wrapping_sub(1000), before));
        for (ms, own) in [(1000, true), (990, true), (1400, true), (900, false), (2000, false)] {
            assert_eq!(since(now.wrapping_sub(ms)) >= Duration::from_secs(5), own, "{ms}");
        }
        *OF_APP.lock().unwrap() = None;
    }

    #[test]
    fn input_of_the_future_is_now() {
        let now = unsafe { GetTickCount() };
        assert_eq!(ago(now.wrapping_add(5000)), Duration::ZERO);
        for ms in [3000, 30 * 24 * 3_600_000] {
            assert!((ms - 100..ms + 60_000).contains(&(ago(now.wrapping_sub(ms)).as_millis() as u32)));
        }
    }
}
