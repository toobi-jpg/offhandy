//! The screens, pictures of them, and which window stands at a place of a picture.

use super::guard;
use crate::engine::app::desk;
use crate::engine::pictures;
use crate::engine::text::quote;
use crate::engine::win;
use crate::start::wide;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{iter, mem, ptr, slice};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Left, top, right, bottom in pixels of the desktop. They are negative left of the main screen and above it.
pub type Rect = [i32; 4];

pub struct Screen {
    pub rect: Rect,
    pub dpi: i32,
}

/// The screens from left to right.
pub fn all() -> Vec<Screen> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, rect: *mut RECT, found: LPARAM) -> i32 {
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: `found` is the vector below, and Windows passes a rectangle for each monitor.
        unsafe {
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            (*(found as *mut Vec<Screen>)).push(Screen { rect: edges(&*rect), dpi: dpi as i32 });
        }
        1
    }
    let mut found: Vec<Screen> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(each), &mut found as *mut _ as LPARAM) };
    found.sort_by_key(|screen| (screen.rect[0], screen.rect[1]));
    found
}

/// The screen on which most of a window is, or the main one.
pub fn of(window: isize) -> Rect {
    let mut info = MONITORINFO { cbSize: mem::size_of::<MONITORINFO>() as u32, ..unsafe { mem::zeroed() } };
    unsafe { GetMonitorInfoW(MonitorFromWindow(window as HWND, MONITOR_DEFAULTTOPRIMARY), &mut info) };
    edges(&info.rcMonitor)
}

fn edges(r: &RECT) -> Rect {
    [r.left, r.top, r.right, r.bottom]
}

fn holds(r: Rect, [x, y]: [i32; 2]) -> bool {
    (r[0]..r[2]).contains(&x) && (r[1]..r[3]).contains(&y)
}

/// The rectangle around all screens.
pub fn desktop() -> Rect {
    let [x, y, w, h] =
        [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|which| unsafe { GetSystemMetrics(which) });
    [x, y, x + w, y + h]
}

pub fn cursor() -> [i32; 2] {
    let mut at = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut at) };
    [at.x, at.y]
}

// ---------------------------------------------------------------- pictures

/// The pixels of a part of the desktop as the user sees them, four bytes each.
pub struct Shot {
    pub part: Rect,
    dc: HDC,
    bitmap: HBITMAP,
    bits: *const u32,
}

// SAFETY: these handles belong to no thread, and only one at a time has the shot.
unsafe impl Send for Shot {}

impl Shot {
    pub fn new(part: Rect) -> Result<Shot, String> {
        let (w, h, mut bits) = (part[2] - part[0], part[3] - part[1], ptr::null_mut());
        unsafe {
            let head = BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..mem::zeroed()
            };
            let screen = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap =
                CreateDIBSection(dc, &BITMAPINFO { bmiHeader: head, ..mem::zeroed() }, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            let shot = Shot { part, dc, bitmap, bits: bits.cast() };
            let old = SelectObject(dc, bitmap);
            let copied = !bits.is_null() && BitBlt(dc, 0, 0, w, h, screen, part[0], part[1], SRCCOPY) != 0;
            GdiFlush();
            SelectObject(dc, old);
            ReleaseDC(ptr::null_mut(), screen);
            if copied {
                Ok(shot)
            } else {
                Err("Windows gives no picture of the screen; the PC may be locked".into())
            }
        }
    }

    fn size(&self) -> [usize; 2] {
        [0, 1].map(|i| (self.part[i + 2] - self.part[i]) as usize)
    }

    fn pixels(&self) -> &[u32] {
        // SAFETY: the bitmap of this size lives as long as the shot, and nothing writes to it after `new`.
        unsafe { slice::from_raw_parts(self.bits, self.size()[0] * self.size()[1]) }
    }

    /// Whether a picture of a part of this one shows the same there. Only a text cursor may blink, and a button may get another shade under the
    /// mouse.
    fn looks_like(&self, part: &Shot) -> bool {
        let (whole, [w, h]) = (self.size()[0], part.size());
        let [left, top] = [0, 1].map(|i| (part.part[i] - self.part[i]) as usize);
        let rows = (0..h).map(|y| (&self.pixels()[(top + y) * whole + left..][..w], &part.pixels()[y * w..][..w]));
        same(rows, w)
    }

    /// The part of the desktop in which two pictures of the same part differ by more than this in one of the colours.
    pub fn difference(&self, other: &Shot, more_than: u8) -> Option<Rect> {
        let w = self.size()[0];
        let rows = self.pixels().chunks_exact(w).zip(other.pixels().chunks_exact(w)).enumerate().filter(|(_, (a, b))| a != b);
        let edges = rows.filter_map(|(y, (a, b))| {
            let differs = |x: &usize| apart(a[*x], b[*x]) > more_than;
            Some([(0..w).find(differs)?, y, (0..w).rfind(differs)? + 1, y + 1].map(|n| n as i32))
        });
        let around = edges.reduce(|a, b| [a[0].min(b[0]), a[1], a[2].max(b[2]), b[3]])?;
        Some([0, 1, 2, 3].map(|i| around[i] + self.part[i % 2]))
    }

    /// Writes it as a JPEG of this size.
    pub fn save(&self, file: &Path, [w, h]: [i32; 2]) -> Result<(), String> {
        let from = self.size().map(|n| n as u32);
        let bytes = unsafe { slice::from_raw_parts(self.bits.cast(), self.pixels().len() * 4) };
        pictures::write(file, bytes, from, [w as u32, h as u32]).map_err(|e| format!("the picture is not saved: {e}"))
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// How far two pixels are from each other in the colour that differs most.
fn apart(a: u32, b: u32) -> u8 {
    a.to_le_bytes().iter().zip(b.to_le_bytes()).take(3).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
}

/// Whether two pictures of this width show the same in these rows, as `Shot::looks_like` means it.
fn same<'a>(rows: impl Iterator<Item = (&'a [u32], &'a [u32])>, w: usize) -> bool {
    let columns: Vec<usize> = rows.flat_map(|(a, b)| (0..w).filter(|x| apart(a[*x], b[*x]) > 32).collect::<Vec<_>>()).collect();
    let wide = columns.iter().max().zip(columns.iter().min()).map_or(0, |(last, first)| last - first);
    columns.len() < 12 || wide * 10 < w
}

/// A picture of this part of the desktop as soon as it shows what an action has done: it has changed and then stood still, or nothing has
/// changed for a moment. `before` is the picture before the action, `letters` stands for one that only changes a field, and `enough` ends it.
pub fn settled(part: Rect, before: Option<&Shot>, letters: bool, enough: &dyn Fn() -> bool) -> Result<Shot, String> {
    // a dialog can come a moment after its button has changed, letters come at once
    let [calm, nothing] = if letters { [50, 100] } else { [200, 300] }.map(Duration::from_millis);
    // a text cursor blinks and a clock goes on, whatever happens, and the last shades of a colour that fades take long and show nothing new
    let moves = |a: &Shot, b: &Shot| a.difference(b, 12).is_some_and(|r| (r[2] - r[0]) * (r[3] - r[1]) > 1000);
    let start = Instant::now();
    // the picture after the last movement, so that many small steps count together, and the newest one
    let (mut rest, mut last) = (Shot::new(part)?, None);
    let mut still = if before.is_some_and(|before| moves(before, &rest)) { calm } else { nothing };
    let (mut moved, mut newest) = (start, start); // when they were taken: on a slow PC it takes long to compare them
    while !enough() && newest - moved < still && start.elapsed() < Duration::from_millis(1500) {
        guard::pause(Duration::from_millis(15))?;
        newest = Instant::now();
        let now = Shot::new(part)?;
        if moves(&rest, &now) {
            (moved, still, rest, last) = (newest, calm, now, None);
        } else {
            last = Some(now);
        }
    }
    Ok(last.unwrap_or(rest))
}

// ---------------------------------------------------------------- places

/// A window that can get a click.
#[derive(Clone, Copy, PartialEq)]
struct Pane {
    window: isize,
    rect: Rect,
}

/// The windows that can get a click, from the front to the back.
fn panes() -> Vec<Pane> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> i32 {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut cloaked = 0u32; // a window that Windows only calls visible, as those of another virtual desktop
                                // SAFETY: `found` is the vector below.
        unsafe {
            const THROUGH: u32 = WS_EX_LAYERED | WS_EX_TRANSPARENT;
            if IsWindowVisible(window) != 0 && IsIconic(window) == 0 && GetWindowLongW(window, GWL_EXSTYLE) as u32 & THROUGH != THROUGH {
                let _ = DwmGetWindowAttribute(windows::Win32::Foundation::HWND(window), DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
                if cloaked == 0 && GetWindowRect(window, &mut r) != 0 {
                    (*(found as *mut Vec<Pane>)).push(Pane { window: window as isize, rect: edges(&r) });
                }
            }
        }
        1
    }
    let mut found: Vec<Pane> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found
}

/// The windows that the user can see, from the front to the back, without tiny ones.
pub fn windows() -> Vec<isize> {
    panes()
        .into_iter()
        .filter(|pane| pane.rect[2] - pane.rect[0] > 50 && pane.rect[3] - pane.rect[1] > 20)
        .map(|pane| pane.window)
        .collect()
}

/// Whether the user sees something of a window on this screen: most of it can stand on the next one, or behind other windows. A strip that is too
/// thin for letters does not count.
pub fn in_sight(window: isize, screen: &Screen) -> bool {
    let mut r = win::rect(window);
    // without the edges that Windows adds for the mouse, which nobody sees
    let _ = unsafe {
        DwmGetWindowAttribute(
            windows::Win32::Foundation::HWND(window as _),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            mem::size_of::<RECT>() as u32,
        )
    };
    points(edges(&r), screen).any(|[x, y]| desk::seen_at(window, x, y))
}

/// Whether small pictures of the windows are on the screen: the Task View, the list of alt+tab, or those of the taskbar.
pub fn shows_all() -> bool {
    const CLASSES: [&str; 3] = ["XamlExplorerHostIslandWindow", "MultitaskingViewFrame", "TaskListThumbnailWnd"];
    // EnumWindows leaves out the Task View
    let next =
        |class: *const u16, last: HWND| Some(unsafe { FindWindowExW(ptr::null_mut(), last, class, ptr::null()) }).filter(|w| !w.is_null());
    CLASSES.iter().any(|class| {
        let class = wide(class.as_ref());
        iter::successors(next(class.as_ptr(), ptr::null_mut()), |last| next(class.as_ptr(), *last))
            .any(|w| unsafe { IsWindowVisible(w) } != 0)
    })
}

/// Points of the part of a window that is on this screen, so near to each other that every line of text has some.
fn points(window: Rect, screen: &Screen) -> impl Iterator<Item = [i32; 2]> {
    let ([a, b], step) = ([window, screen.rect], (8 * screen.dpi / 96).max(1) as usize);
    let (left, top, right, bottom) = (a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3]));
    (top..bottom).step_by(step).flat_map(move |y| (left..right).step_by(step).map(move |x| [x, y]))
}

/// The longest side of a picture. A larger one would only be made smaller before Claude sees it.
const LONGEST: i32 = 1568;

/// How a screen fits into its picture.
#[derive(Clone, Copy)]
pub struct Scale {
    pub screen: Rect,
    pub size: [i32; 2],
}

impl Scale {
    pub fn new(screen: Rect) -> Scale {
        let sides = [screen[2] - screen[0], screen[3] - screen[1]];
        let longest = sides[0].max(sides[1]).max(1);
        let size = if longest > LONGEST { sides.map(|side| ((side * LONGEST + longest / 2) / longest).max(1)) } else { sides };
        Scale { screen, size }
    }

    /// The pixel of the desktop in the middle of a pixel of the picture.
    pub fn on_screen(&self, at: [i32; 2]) -> Result<[i32; 2], String> {
        if !holds([0, 0, self.size[0], self.size[1]], at) {
            return Err(format!("the place {},{} is not in the picture, which is {} x {}", at[0], at[1], self.size[0], self.size[1]));
        }
        Ok([0, 1].map(|i| self.screen[i] + (2 * at[i] + 1) * (self.screen[i + 2] - self.screen[i]) / (2 * self.size[i])))
    }

    /// The pixel of the picture for one of the desktop, unless that is on another screen.
    pub fn in_picture(&self, at: [i32; 2]) -> Option<[i32; 2]> {
        holds(self.screen, at)
            .then(|| [0, 1].map(|i| (2 * (at[i] - self.screen[i]) + 1) * self.size[i] / (2 * (self.screen[i + 2] - self.screen[i]))))
    }
}

/// What Claude has seen last.
pub struct View {
    pub scale: Scale,
    pub shot: Shot,
    panes: Vec<Pane>,
}

impl View {
    pub fn new(shot: Shot) -> View {
        View { scale: Scale::new(shot.part), shot, panes: panes() }
    }

    /// The window that a click there would hit, if all is there as it was in the picture.
    pub fn window_at(&self, at: [i32; 2]) -> Result<isize, String> {
        let hit = window_at(at)?;
        if !same_at(&self.panes, &panes(), hit, at) {
            return Err(format!(
                "there is {} at this place now, not what was there in the last picture, so nothing was sent; --look again",
                called(hit)
            ));
        }
        if !self.looks_same(at)? {
            return Err(format!(
                "{} looks different at this place than in the last picture, so nothing was sent; --look again",
                called(hit)
            ));
        }
        Ok(hit)
    }

    /// Whether the screen around a place looks as it does in the picture. Also where it never stands still, as in a video or a game.
    fn looks_same(&self, [x, y]: [i32; 2]) -> Result<bool, String> {
        // nearer than a hint, which stands below the mouse
        let (all, near) = (self.shot.part, 12 * (self.scale.screen[2] - self.scale.screen[0]) / self.scale.size[0]);
        let part = [(x - near).max(all[0]), (y - near).max(all[1]), (x + near).min(all[2]), (y + near).min(all[3])];
        let (start, mut now) = (Instant::now(), Shot::new(part)?);
        while !self.shot.looks_like(&now) {
            guard::pause(Duration::from_millis(50))?;
            let next = Shot::new(part)?;
            if now.looks_like(&next) {
                return Ok(false);
            }
            if start.elapsed() > Duration::from_secs(1) {
                break;
            }
            now = next;
        }
        Ok(true)
    }
}

/// Whether this window stands at a place as it did before: it has not moved, and what was above it there is still there, so a click passes it
/// now as it did then.
fn same_at(then: &[Pane], now: &[Pane], hit: isize, at: [i32; 2]) -> bool {
    let there = |all: &[Pane]| {
        let mut here = all.iter().copied().filter(|pane| holds(pane.rect, at));
        let above: Vec<Pane> = here.by_ref().take_while(|pane| pane.window != hit).collect();
        let own = all.iter().copied().find(|pane| pane.window == hit);
        (above, own)
    };
    let ((above_then, own_then), (above_now, own_now)) = (there(then), there(now));
    own_then.is_some() && own_then == own_now && above_then.iter().all(|pane| above_now.contains(pane))
}

/// The part of a window that a click there hits now.
pub fn part_at([x, y]: [i32; 2]) -> isize {
    unsafe { WindowFromPoint(POINT { x, y }) as isize }
}

/// The window that a click there hits now.
pub fn window_at(at: [i32; 2]) -> Result<isize, String> {
    let window = desk::root(part_at(at));
    if window == 0 {
        return Err("there is no window at this place".into());
    }
    if unsafe { IsWindowEnabled(window as HWND) } == 0 {
        let dialog = unsafe { GetWindow(window as HWND, GW_ENABLEDPOPUP) } as isize;
        let by = if dialog == 0 || dialog == window { "a dialog".into() } else { called(dialog) };
        return Err(format!("{} takes no clicks as long as {by} is open", called(window)));
    }
    Ok(window)
}

/// A window as the output names it: its title and its program.
pub fn called(window: isize) -> String {
    let (title, program) = (desk::title(window), desk::program(window));
    if title.is_empty() {
        format!("a window of {program}")
    } else {
        format!("{} ({program})", quote(&title, 90))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_go_there_and_back() {
        // the main screen, one left of it, one above it, a tall one, a tiny one
        for screen in [[0, 0, 3840, 2160], [-2560, -300, 0, 1140], [500, -1080, 2420, 0], [3840, 0, 5280, 2560], [0, 0, 800, 600]] {
            let scale = Scale::new(screen);
            assert!(scale.size[0].max(scale.size[1]) <= LONGEST, "{:?}", scale.size);
            for x in 0..scale.size[0] {
                let y = x % scale.size[1];
                let at = scale.on_screen([x, y]).unwrap();
                assert!(holds(screen, at), "{at:?}");
                assert_eq!(scale.in_picture(at), Some([x, y]), "{screen:?} {at:?}");
            }
            for outside in [[-1, 0], [0, -1], [scale.size[0], 0], [0, scale.size[1]]] {
                assert!(scale.on_screen(outside).is_err());
            }
            assert_eq!(scale.in_picture([screen[2], screen[1]]), None);
        }
    }

    #[test]
    fn a_small_screen_keeps_its_size() {
        assert_eq!(Scale::new([-1024, 0, 0, 768]).size, [1024, 768]);
        assert_eq!(Scale::new([0, 0, 3840, 2160]).size, [1568, 882]);
    }

    #[test]
    fn a_window_between_two_screens_is_on_both() {
        let [left, right] = [(-1920, 96), (0, 192)].map(|(x, dpi)| Screen { rect: [x, 0, x + 1920, 1080], dpi });
        let vault = [-700, 100, 40, 500];
        let seen = |screen: &Screen| points(vault, screen).collect::<Vec<_>>();
        assert!(seen(&left).iter().all(|at| holds(left.rect, *at)) && seen(&left).len() == 88 * 50, "{}", seen(&left).len());
        assert_eq!(seen(&right).first(), Some(&[0, 100]));
        assert_eq!(seen(&right).len(), 3 * 25);
        assert!(points([-700, 100, 0, 500], &right).next().is_none());
    }

    #[test]
    fn another_word_is_no_longer_the_same_picture() {
        const W: usize = 30;
        let draw = |dots: &[(usize, usize)], shade: u32| {
            let mut all = vec![0xe1e1e1 + shade; W * W];
            dots.iter().for_each(|(x, y)| all[y * W + x] = 0);
            all
        };
        let same = |a: &[u32], b: &[u32]| same(a.chunks(W).zip(b.chunks(W)), W);
        let word = draw(&[(8, 10), (8, 11), (8, 12), (12, 10), (13, 11), (14, 12)], 0);
        let other: Vec<_> = (0..18).map(|n| (8 + n % 9, 10 + n / 3)).collect();
        assert!(same(&word, &word) && !same(&word, &draw(&other, 0)));
        assert!(same(&draw(&[], 0), &draw(&[], 0x0f1010))); // the shade of a button under the mouse
        let cursor: Vec<_> = (5..25).flat_map(|y| [(15, y), (16, y)]).collect();
        assert!(same(&draw(&[], 0), &draw(&cursor, 0)));
    }

    #[test]
    fn a_window_must_stand_as_in_the_picture() {
        let pane = |window, rect| Pane { window, rect };
        let (app, other, layer) = (pane(1, [0, 0, 100, 100]), pane(2, [50, 0, 150, 100]), pane(3, [0, 0, 200, 200]));
        let at = [60, 10];
        assert!(same_at(&[app, other], &[app, other], 1, at));
        assert!(same_at(&[layer, app], &[layer, app], 1, at)); // clicks go through the layer now and did before
        assert!(same_at(&[app], &[layer, app], 1, at)); // a new one that lets clicks through, as a hint
        assert!(!same_at(&[other, app], &[app, other], 1, at)); // the picture showed the other window there
        assert!(!same_at(&[other, app], &[app], 1, at)); // it has closed
        assert!(!same_at(&[app], &[other, app], 2, at)); // a new window has come over it
        assert!(!same_at(&[app], &[pane(1, [5, 0, 105, 100])], 1, at)); // it has moved
        assert!(same_at(&[other, app], &[app], 1, [10, 10])); // the other window was not at this place
    }
}
