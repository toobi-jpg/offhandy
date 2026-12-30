//! --front: the only step that brings a window to the front, because the user has asked to see it. Never into their typing or over a film.

use crate::engine::app::desk::{is_sized, owner, title};
use crate::engine::run::{fail, Run, Stop};
use crate::engine::text::quote;
use crate::engine::{watch, win};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::GetLastActivePopup;

/// The user has touched nothing for this time.
const CALM: Duration = Duration::from_secs(1);
/// How long the step waits for that.
const WAITS: Duration = Duration::from_secs(10);

impl Run<'_> {
    pub fn front(&mut self, window: isize) -> Result<(), Stop> {
        let (name, start) = (quote(&title(window), 200), Instant::now());
        while owner(win::front()) != owner(window) {
            self.alive()?;
            if win::fills_screen() {
                return fail(format!("FAILED: a game, a film or another program fills the whole screen of the user, so {name} stays behind it. Tell them that it is ready"));
            }
            if win::idle() >= CALM && !watch::clicks() {
                break;
            }
            if start.elapsed() > WAITS {
                return fail(format!("FAILED: the user has used the keyboard or the mouse all the time for {} s, so {name} stays behind their windows. Tell them that it is ready, or try again later", WAITS.as_secs()));
            }
            sleep(Duration::from_millis(20));
        }
        // else it would lose the size that the job has given it
        let beside = !is_sized(owner(window), &self.caller.session);
        // a dialog that the window waits for comes with it
        if !watch::bring(unsafe { GetLastActivePopup(window as HWND) } as isize, beside) {
            return fail(format!("FAILED: Windows did not bring {name} to the front. Ask the user to click it in the taskbar"));
        }
        self.say(&format!("{} is in front of the user now", quote(&title(window), 200))); // a page can have got its title meanwhile
        Ok(())
    }
}
