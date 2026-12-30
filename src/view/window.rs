//! The layered windows of the live view, and what it asks Windows about other windows and monitors.

use crate::engine::app::desk::{class, owner};
use crate::name;
use crate::view::art::{round, Image};
use std::{ffi::c_void, mem::size_of, ptr, sync::LazyLock};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, SelectObject,
    AC_SRC_ALPHA, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The layers from the lowest to the highest.
pub const LAYERS: [PCWSTR; 9] = [
    w!("OffhandyView_Top"),
    w!("OffhandyView_Bottom"),
    w!("OffhandyView_Left"),
    w!("OffhandyView_Right"),
    w!("OffhandyView_Box"),
    w!("OffhandyView_Ripple"),
    w!("OffhandyView_Card"),
    w!("OffhandyView_Hand"),
    w!("OffhandyView_Cursor"),
];
pub const BOX: usize = 4;
pub const RIPPLE: usize = 5;
pub const CARD: usize = 6;
pub const HAND: usize = 7;
pub const CURSOR: usize = 8;

const ORDER_ONLY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOSIZE.0 | SWP_NOMOVE.0 | SWP_NOACTIVATE.0);

static CAPTURE: LazyLock<bool> = LazyLock::new(|| name::test_var("VIEW_CAPTURE").is_some_and(|v| v == "1"));
static SCALE: LazyLock<Option<f64>> = LazyLock::new(|| name::test_var("VIEW_SCALE")?.to_str()?.parse().ok());

unsafe extern "system" fn on_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

pub fn register() {
    for name in LAYERS {
        unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: name, ..Default::default() }) };
    }
}

/// One layered window with its bitmap.
pub struct Layer {
    pub hwnd: HWND,
    pub shown: bool,
    pub size: (i32, i32),
    dc: HDC,
    first: HGDIOBJ, // the bitmap that the DC came with
    bitmap: HBITMAP,
    bits: *mut c_void,
    at: (i32, i32),
    alpha: u8,
}

impl Layer {
    pub fn new(name: PCWSTR) -> Self {
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        unsafe {
            let hwnd = CreateWindowExW(style, name, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap_or_default();
            if !*CAPTURE {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).ok();
            }
            Layer {
                hwnd,
                shown: false,
                size: (0, 0),
                dc: CreateCompatibleDC(None),
                first: HGDIOBJ::default(),
                bitmap: HBITMAP::default(),
                bits: ptr::null_mut(),
                at: (0, 0),
                alpha: 0,
            }
        }
    }

    pub fn draw(&mut self, image: &Image, at: (i32, i32), alpha: u8) {
        if (image.width, image.height) != self.size {
            self.free();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: image.width,
                    biHeight: -image.height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                let Ok(bitmap) = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut self.bits, None, 0) else { return };
                self.first = SelectObject(self.dc, bitmap.into());
                self.bitmap = bitmap;
            }
            self.size = (image.width, image.height);
        }
        unsafe { ptr::copy_nonoverlapping(image.data.as_ptr(), self.bits.cast(), image.data.len()) };
        self.update(at, alpha);
    }

    fn update(&mut self, at: (i32, i32), alpha: u8) {
        (self.at, self.alpha) = (at, alpha);
        let (at, size) = (POINT { x: at.0, y: at.1 }, SIZE { cx: self.size.0, cy: self.size.1 });
        let blend = BLENDFUNCTION { SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .ok();
        }
    }

    pub fn place(&mut self, at: (i32, i32), alpha: u8) {
        if alpha != self.alpha {
            self.update(at, alpha);
        } else if at != self.at {
            self.at = at;
            unsafe { SetWindowPos(self.hwnd, None, at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) }.ok();
        }
    }

    pub fn show(&mut self) {
        if !self.shown {
            self.shown = true;
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNA) };
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    fn free(&mut self) {
        if !self.bitmap.is_invalid() {
            unsafe {
                SelectObject(self.dc, self.first);
                let _ = DeleteObject(self.bitmap.into());
            }
            (self.bitmap, self.size) = (HBITMAP::default(), (0, 0));
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.free();
        unsafe {
            let _ = DeleteDC(self.dc);
            DestroyWindow(self.hwnd).ok();
        }
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Default, Debug)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

impl From<[i32; 4]> for Rect {
    fn from([left, top, right, bottom]: [i32; 4]) -> Self {
        Rect { left, top, right, bottom }
    }
}

impl Rect {
    pub fn moved(self, x: i32, y: i32) -> Self {
        Rect { left: self.left + x, top: self.top + y, right: self.right + x, bottom: self.bottom + y }
    }

    pub fn middle(self) -> (f64, f64) {
        ((self.left as f64 + self.right as f64) / 2.0, (self.top as f64 + self.bottom as f64) / 2.0)
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub struct Monitor {
    pub whole: Rect,
    pub work: Rect,
    pub scale: f64,
}

fn monitor_of(handle: HMONITOR) -> Monitor {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 0);
    unsafe {
        let _ = GetMonitorInfoW(handle, &mut info);
        GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).ok();
    }
    Monitor { whole: info.rcMonitor.into(), work: info.rcWork.into(), scale: SCALE.unwrap_or(dpi as f64 / 96.0) }
}

pub fn leftmost() -> Monitor {
    unsafe extern "system" fn each(handle: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        (*(found.0 as *mut Vec<Monitor>)).push(monitor_of(handle));
        true.into()
    }
    let mut found: Vec<Monitor> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize)) };
    found.into_iter().min_by(|a, b| a.partial_cmp(b).unwrap()).unwrap_or(Monitor {
        whole: [0, 0, 1920, 1080].into(),
        work: [0, 0, 1920, 1040].into(),
        scale: 1.0,
    })
}

/// The visible frame of a window and its monitor, unless the window is closed, minimized, cloaked or on no monitor.
pub fn find(hwnd: HWND) -> Option<(Rect, Monitor)> {
    let (mut frame, mut cloaked) = (RECT::default(), 0u32);
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size_of::<RECT>() as u32).ok()?;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).ok();
        let monitor = MonitorFromRect(&frame, MONITOR_DEFAULTTONULL);
        (cloaked == 0 && !monitor.is_invalid()).then(|| (frame.into(), monitor_of(monitor)))
    }
}

/// The main window of a menu or a dialog, when there is something of it to see. Some programs have an empty one.
pub fn main(hwnd: HWND) -> HWND {
    let main = HWND(owner(hwnd.0 as isize) as _);
    let seen = find(main).is_some_and(|(frame, _)| frame.right - frame.left > 2 && frame.bottom - frame.top > 2);
    if seen {
        main
    } else {
        hwnd
    }
}

/// Whether the user sees the title bar of this window, where the card goes.
pub fn title_in_sight(hwnd: HWND, frame: Rect, s: f64) -> bool {
    let (y, right) = (frame.top + round(15.0 * s), frame.right - round(150.0 * s));
    let seen = [10.0, 90.0, 170.0, 250.0, 330.0].iter().filter(|&x| {
        let point = POINT { x: (right - round(x * s)).max(frame.left + 1), y };
        owner(unsafe { WindowFromPoint(point) }.0 as isize) == hwnd.0 as isize
    });
    seen.count() >= 3
}

/// Whether the window in front fills this whole monitor, as a game or a film does.
pub fn filled(monitor: Rect) -> bool {
    let mut r = RECT::default();
    let front = unsafe { GetForegroundWindow() };
    unsafe { GetWindowRect(front, &mut r) }.is_ok()
        && Rect::from(r) == monitor
        && !matches!(class(front.0 as isize).as_str(), "Progman" | "WorkerW")
}

pub fn handle(window: i64) -> HWND {
    HWND(window as *mut c_void)
}

fn next(hwnd: HWND, way: GET_WINDOW_CMD) -> HWND {
    unsafe { GetWindow(hwnd, way) }.unwrap_or_default()
}

pub fn is_topmost(hwnd: HWND) -> bool {
    (unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) }) as u32 & WS_EX_TOPMOST.0 != 0
}

pub fn put_behind(hwnd: HWND, above: HWND) {
    unsafe { SetWindowPos(hwnd, Some(above), 0, 0, 0, 0, ORDER_ONLY) }.ok();
}

/// Keeps the layers directly above the window and its dialogs, in their order, and under all other windows.
pub fn stack(window: HWND, mine: &[HWND]) {
    let (mut base, mut look) = (window, next(window, GW_HWNDPREV));
    for _ in 0..60 {
        if look.is_invalid() {
            break;
        }
        let visible = unsafe { IsWindowVisible(look) }.as_bool();
        if visible && !class(look.0 as isize).starts_with("OffhandyView_") && owner(look.0 as isize) == window.0 as isize {
            base = look;
        }
        look = next(look, GW_HWNDPREV);
    }
    let mut look = base;
    let right = mine.iter().all(|&hwnd| {
        look = next(look, GW_HWNDPREV);
        look == hwnd
    });
    if right {
        return;
    }
    let mut above = next(base, GW_HWNDPREV);
    while mine.contains(&above) {
        above = next(above, GW_HWNDPREV);
    }
    if is_topmost(base) {
        above = HWND_TOPMOST;
    }
    for &hwnd in mine {
        if above.is_invalid() {
            // a program in the background gets to the top only so
            put_behind(hwnd, HWND_TOPMOST);
            put_behind(hwnd, HWND_NOTOPMOST);
        } else {
            put_behind(hwnd, above);
        }
    }
}
