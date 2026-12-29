//! What the user has while Offhandy holds the mouse and the keyboard: a frame around every screen that shows it, and hooks that see their
//! first touch of the mouse, the keyboard or the screen. It ends the hold at once.

use super::input::{self, MARK};
use super::screen::{self, Rect};
use crate::engine::{watch, win};
use crate::name;
use crate::start::wide;
use std::fs::File;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::sync_channel;
use std::sync::{Condvar, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::{mem, ptr};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The window for the letters that are on their way, 0 when there are none, or LOST.
static LETTERS: AtomicIsize = AtomicIsize::new(0);
/// Another window was in front, so the hook has kept a letter from it, and keeps the ones after that too.
const LOST: isize = -1;

/// How the user has taken the PC back. It stays until a call has told Claude.
static TAKEN: Mutex<Option<&str>> = Mutex::new(None);
static TOUCH: Condvar = Condvar::new();
/// The pipe to the program that has asked for the steps.
static CALLER: Mutex<Option<File>> = Mutex::new(None);

/// The error when nobody waits for the steps any more, for example because the user has stopped Claude.
pub const GONE: &str = "STOPPED: the caller has gone";

/// From now on the steps are for the program at the other end of this pipe, or for none.
pub fn serve(caller: Option<&File>) {
    *CALLER.lock().unwrap() = caller.and_then(|pipe| pipe.try_clone().ok());
}

/// The pixels that the mouse has to move within half a second: a bumped table is no wish.
const MOVES: u32 = 4;

/// Waits, but not a moment longer than the user leaves the PC alone, and only while somebody waits for the steps.
pub fn pause(time: Duration) -> Result<(), String> {
    let (taken, _) = TOUCH.wait_timeout_while(TAKEN.lock().unwrap(), time, |taken| taken.is_none()).unwrap();
    match *taken {
        Some(how) => {
            Err(format!("STOPPED: {how}, so they have the PC again, and nothing more was sent. Do not go on by yourself: ask them first"))
        }
        None if CALLER.lock().unwrap().as_ref().is_some_and(|pipe| !win::connected(pipe)) => Err(GONE.into()),
        None => Ok(()),
    }
}

/// Whether the user has taken the PC back since the last time that this was asked.
pub fn taken() -> bool {
    TAKEN.lock().unwrap().take().is_some()
}

fn take(how: &'static str) {
    TAKEN.lock().unwrap().get_or_insert(how);
    TOUCH.notify_all();
    input::theirs();
    watch::HANDS.store(false, SeqCst); // from now on every window that takes their front gives it back
    unsafe { PostQuitMessage(0) }; // the frame goes now, whatever the run does
}

/// From now on letters get only to this window, while it is in front. 0 ends that.
pub fn letters_for(front: isize) {
    LETTERS.store(front, SeqCst);
}

/// Whether the hook has kept the last letter from another window.
pub fn kept() -> bool {
    LETTERS.load(SeqCst) == LOST
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    // SAFETY: Windows passes this structure to every hook of this kind.
    let key = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
    let pressed = code == HC_ACTION as i32 && matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    if pressed && key.dwExtraInfo == MARK {
        let front = LETTERS.load(SeqCst);
        // not win::front(), which can wait: Windows takes away a hook that is slow, and then the user could not stop this any more
        if front != 0 && front != unsafe { GetForegroundWindow() } as isize {
            LETTERS.store(LOST, SeqCst);
            return 1;
        }
    }
    // Keys of another program count too: a screen keyboard and a remote desktop send such keys for the user.
    if pressed && key.dwExtraInfo != MARK {
        if key.vkCode == VK_ESCAPE as u32 {
            take("the user pressed Esc");
            return 1; // it was meant for Offhandy, not for the window in front
        }
        take("the user pressed a key");
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, message, data) }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    static MOVED: Mutex<(u32, u32)> = Mutex::new((0, 0)); // the time of the last move and the pixels since the last rest
                                                          // SAFETY: as above.
    let mouse = unsafe { &*(data as *const MSLLHOOKSTRUCT) };
    if code == HC_ACTION as i32 && mouse.dwExtraInfo != MARK {
        if message as u32 != WM_MOUSEMOVE {
            take("the user pressed a mouse button");
        } else {
            // also from another program, as when the user is there by remote control
            let (at, mut moved) = (screen::cursor(), MOVED.lock().unwrap());
            if mouse.time.wrapping_sub(moved.0) > 500 {
                moved.1 = 0;
            }
            *moved = (mouse.time, moved.1 + at[0].abs_diff(mouse.pt.x) + at[1].abs_diff(mouse.pt.y));
            if moved.1 >= MOVES {
                moved.1 = 0;
                take("the user moved the mouse");
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, message, data) }
}

/// The frame and the hooks, until this is dropped or the user touches the PC.
pub struct Guard {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Guard {
    pub fn start() -> Result<Guard, String> {
        let (ready, answer) = sync_channel(1);
        // a thread of its own: Windows calls the hooks in the message loop of the thread that has set them
        let thread = thread::spawn(move || unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL); // Windows leaves out a hook that answers late
            let frame = frame();
            let module = GetModuleHandleW(ptr::null());
            let hooks =
                [SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0), SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0)];
            // a finger or a pen gets to no hook when the program under it handles them itself, as every browser does
            let touch = [0x04, 0x02].map(|usage| RAWINPUTDEVICE {
                usUsagePage: 0x0d,
                usUsage: usage,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: frame.first().copied().unwrap_or_default(),
            });
            let touch = RegisterRawInputDevices(touch.as_ptr(), 2, mem::size_of::<RAWINPUTDEVICE>() as u32) != 0;
            let mut message = mem::zeroed();
            PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE); // from now on the thread can get the message that ends it
            let _ = ready.send((GetCurrentThreadId(), touch && hooks.iter().all(|hook| !hook.is_null())));
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                if message.message == WM_INPUT {
                    take("the user touched the screen");
                }
                DispatchMessageW(&message);
            }
            hooks.into_iter().for_each(|hook| _ = UnhookWindowsHookEx(hook));
            frame.into_iter().for_each(|window| _ = DestroyWindow(window));
        });
        let (id, hooked) = answer.recv_timeout(Duration::from_secs(5)).unwrap_or((0, false));
        let guard = Guard { id, thread: Some(thread) };
        // without the hooks nobody could stop it
        if hooked {
            watch::HANDS.store(true, SeqCst);
            Ok(guard)
        } else {
            Err("Windows does not let Offhandy watch for the touch of the user, so it does nothing".into())
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        watch::HANDS.store(false, SeqCst);
        let Some(thread) = self.thread.take().filter(|_| self.id != 0) else { return };
        unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) }; // as long as `thread` is there, no other one gets its number
        let _ = thread.join();
    }
}

/// Thin strips along the edges of every screen, in ink with an edge of cream, so that they are clear on every picture. Clicks go through them,
/// and pictures of the screen do not have them.
fn frame() -> Vec<HWND> {
    // blue, green, red
    let colors = [("", 0xD5EDF2, 7), ("Ink", 0x201C1E, 4)]
        .map(|(end, color, size)| (wide(format!("{}Hands{end}", name::WINDOWS).as_ref()), color, size));
    let strips = |[left, top, right, bottom]: Rect, wide: i32| {
        [
            [left, top, right, top + wide],
            [left, bottom - wide, right, bottom],
            [left, top, left + wide, bottom],
            [right - wide, top, right, bottom],
        ]
    };
    unsafe {
        static CLASS: Once = Once::new();
        CLASS.call_once(|| {
            for (class, color, _) in &colors {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    lpszClassName: class.as_ptr(),
                    hbrBackground: CreateSolidBrush(*color),
                    ..mem::zeroed()
                });
            }
        });
        let screens = screen::all();
        let all = colors.iter().flat_map(|(class, _, size)| {
            screens.iter().flat_map(move |screen| strips(screen.rect, size * screen.dpi / 96)).map(move |strip| (class, strip))
        });
        all.map(|(class, [left, top, right, bottom])| {
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let (w, h) = (right - left, bottom - top);
            let window = CreateWindowExW(
                style,
                class.as_ptr(),
                ptr::null(),
                WS_POPUP,
                left,
                top,
                w,
                h,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
            SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            window
        })
        .collect()
    }
}
