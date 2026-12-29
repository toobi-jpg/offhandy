//! The programs behind the windows: which of them may get input, bringing one to the front, and starting one from the Start menu.

use super::{guard, input, screen};
use crate::engine::app::close::is_named;
use crate::engine::app::{desk, start};
use crate::engine::run::Stop;
use crate::engine::text::{has, norm};
use crate::engine::win;
use crate::name;
use crate::refuse::{self, owned, process};
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};
use std::{mem, ptr};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Security::{TokenIntegrityLevel, TOKEN_QUERY};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS, UOI_NAME,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcessToken};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetLastActivePopup, IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE, SW_SHOWNORMAL,
};

// ---------------------------------------------------------------- who may get input

/// Fails when nothing may be sent to this window. `hosts` are the programs in which Claude runs.
pub fn allowed(window: isize, hosts: &[u32]) -> Result<(), String> {
    if let Some(why) = refuse::window(window, hosts) {
        return Err(why);
    }
    if refuse::shows_notifications(window) {
        return Err(refuse::NOTIFICATION.into());
    }
    if has_more_rights(window) {
        return Err(format!(
            "REFUSED: {} has more rights than Offhandy, so Windows lets no input into it. Ask the user to do it there",
            screen::called(window)
        ));
    }
    Ok(())
}

/// Whether the program of this window has more rights than this one: then Windows lets no input into it.
pub fn has_more_rights(window: isize) -> bool {
    desk::exists(window) && level(win::process_of(window)).is_none_or(|level| Some(level) > self::level(unsafe { GetCurrentProcessId() }))
}

/// The integrity level of a process. None when Windows does not tell it, as for programs with more rights.
fn level(pid: u32) -> Option<u32> {
    let (process, mut token) = (process(pid)?, ptr::null_mut());
    unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) };
    name::sid_of(owned(token)?.as_raw_handle(), TokenIntegrityLevel).ok()?.rsplit('-').next()?.parse().ok()
}

/// Whether the desktop of the user gets the input now, and not a sign-in, lock or permission screen.
pub fn reachable() -> bool {
    let (mut name, mut size) = ([0u16; 32], 0);
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        let told = !desktop.is_null()
            && GetUserObjectInformationW(desktop, UOI_NAME, name.as_mut_ptr().cast(), mem::size_of_val(&name) as u32, &mut size) != 0;
        CloseDesktop(desktop);
        told && String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("default")
    }
}

// ---------------------------------------------------------------- windows

/// Brings a window to the front, or the dialog that it waits for.
pub fn to_front(window: isize) -> Result<(), String> {
    unsafe {
        if IsIconic(window as HWND) != 0 {
            ShowWindowAsync(window as HWND, SW_RESTORE);
        }
        input::nudge()?;
        SetForegroundWindow(GetLastActivePopup(window as HWND));
    }
    let start = Instant::now();
    while desk::owner(win::front()) != desk::owner(window) {
        if start.elapsed() > Duration::from_secs(1) {
            return Err(format!("Windows did not bring {} to the front", screen::called(window)));
        }
        guard::pause(Duration::from_millis(5))?;
    }
    Ok(())
}

/// The time after which a new window that does not fit the started program is named instead of waited over.
const OTHER: Duration = Duration::from_secs(5);

/// The foremost open window that this test of a window and its title takes. One that only the user may use comes last.
fn window_that(fits: &dyn Fn(isize, &str) -> bool, hosts: &[u32]) -> Option<isize> {
    let (seen, mut open) = (screen::windows(), desk::windows(&[]));
    open.retain(|w| {
        (desk::minimized(*w) || seen.contains(w)) && Some(desk::title(*w)).is_some_and(|title| !title.is_empty() && fits(*w, &title))
    });
    open.iter().find(|w| refuse::window(**w, hosts).is_none()).or(open.first()).copied()
}

/// Brings a window to the front that may get input, and returns it.
fn bring(window: isize, hosts: &[u32]) -> Result<isize, String> {
    allowed(window, hosts)?;
    to_front(window)?;
    allowed(win::front(), hosts).map(|()| window) // a dialog of it can have come, and a minimized app of the Store tells less
}

/// The reason without the first word that `run` puts before it.
pub fn why(stop: Stop) -> String {
    stop.text().trim_start_matches("FAILED: ").to_string()
}

/// Brings the program with this name to the front, and starts it when it has no window. Fails also when that is a window for the user only.
/// Returns its window.
pub fn open(name: &str, hosts: &[u32]) -> Result<isize, String> {
    let wanted = norm(name);
    let long = name.chars().count() > 80; // the output shows only the first 90 letters of a title
    let whole = |title: &str| norm(title) == wanted || long && norm(title).starts_with(&wanted);
    if let Some(window) = window_that(&|w, title| whole(title) || norm(&desk::program(w)) == wanted, hosts) {
        return bring(window, hosts);
    }
    let entry = start::entry(name);
    // any page can put the name of an app into its title
    if !entry.as_ref().is_ok_and(|entry| entry.whole) {
        if let Some(window) = window_that(&|_, title| is_named(title, &wanted), hosts) {
            return bring(window, hosts);
        }
    }
    let entry = entry.map_err(|stop| {
        let other = window_that(&|_, title| has(name, title), hosts).map(screen::called);
        let other = other.map(|other| format!("; {other} contains it, for that one give its whole title")).unwrap_or_default();
        format!("no window has this name, and {}{other}", why(stop))
    })?;
    if let Some(why) = refuse::entry(entry.program.as_deref(), &entry.called, &entry.id) {
        return Err(format!("REFUSED: \"{}\" {why}", entry.called));
    }
    if let Some(window) = start::shown(&[]).into_iter().find(|w| entry.owns(*w)) {
        return bring(window, hosts);
    }
    if let Some(why) = start::not_started(&entry) {
        return Err(why);
    }
    let before = screen::windows();
    input::nudge()?; // the new program may take the front only if Offhandy might
    start::open(entry.target.clone(), SW_SHOWNORMAL).map_err(why)?;
    let (called, start) = (&entry.called, Instant::now());
    loop {
        // a program that runs already without a window can show an old one, so it only has to be new on the screen
        let mut new = screen::windows();
        new.retain(|w| !before.contains(w) && !desk::title(*w).is_empty() && desk::owner(*w) == *w);
        let its = |w: &isize| entry.owns(*w) || is_named(&desk::title(*w), &norm(called));
        if let Some(window) = new.iter().copied().find(its).or_else(|| Some(win::front()).filter(|w| !before.contains(w) && its(w))) {
            if desk::owner(win::front()) != window {
                guard::pause(Duration::from_millis(300))?; // most come to the front by themselves
                if !desk::exists(window) {
                    continue; // its first picture, and its real window comes now
                }
                if desk::owner(win::front()) != window {
                    allowed(window, hosts)?; // its entry does not always tell what a program is
                    to_front(window)?;
                }
            }
            return allowed(win::front(), hosts).map(|()| window);
        }
        // Some programs start another one that has the window. But it can also be a chat that has come just now, so Claude has to look first.
        if let Some(other) = new.first().filter(|_| start.elapsed() > OTHER) {
            return Err(format!(
                "\"{called}\" was started, but only {} has come, and nothing tells that it belongs to it. --look, and when it is the right one, --app with its title",
                screen::called(*other)
            ));
        }
        if start.elapsed() > Duration::from_secs(20) {
            return Err(format!("\"{called}\" was started, but no window has come in 20 s"));
        }
        guard::pause(Duration::from_millis(30))?;
    }
}
