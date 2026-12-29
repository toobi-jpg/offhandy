//! A browser neither builds nor draws the page of a window that other windows cover completely. Only while the previews of the taskbar are
//! open does it draw all of them, and it knows these previews by the class of their window and the event for it. So a run that works in a
//! browser sends that event for a window which nobody can see. Nothing moves, nothing comes up, and nothing gets the focus.

use crate::start::wide;
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock};
use std::{mem, ptr, thread};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, EVENT_OBJECT_HIDE, EVENT_OBJECT_SHOW, HWND_MESSAGE,
    OBJID_WINDOW, WNDCLASSW,
};

/// How many runs need it now.
static RUNS: Mutex<usize> = Mutex::new(0);

/// For as long as it lives, browsers draw their covered pages.
pub struct Drawn(());

impl Drawn {
    pub fn new() -> Drawn {
        *RUNS.lock().unwrap() += 1;
        let drawn = Drawn(());
        drawn.again();
        drawn
    }

    /// For a browser that has started since, and because the real previews end it when the user has looked at them.
    pub fn again(&self) {
        tell(EVENT_OBJECT_SHOW);
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        let mut runs = RUNS.lock().unwrap();
        *runs -= 1;
        if *runs == 0 {
            tell(EVENT_OBJECT_HIDE);
        }
    }
}

fn tell(event: u32) {
    static WINDOW: OnceLock<isize> = OnceLock::new();
    let window = *WINDOW.get_or_init(|| {
        let (made, window) = channel();
        // a thread of its own, because a window ends together with its thread
        thread::spawn(move || unsafe {
            let class = wide("TaskListThumbnailWnd".as_ref());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), lpszClassName: class.as_ptr(), ..mem::zeroed() });
            let window =
                CreateWindowExW(0, class.as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null());
            let _ = made.send(window as isize);
            let mut message = mem::zeroed();
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        });
        window.recv().unwrap_or(0)
    });
    unsafe { NotifyWinEvent(event, window as HWND, OBJID_WINDOW, 0) };
}
