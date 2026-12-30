//! --look: a picture of the window, also while others cover it.

use super::desk::{answers, exists, is_chrome, is_chromium, minimized, owner, title};
use super::steps::behind;
use super::uia::uia;
use super::{fail, App};
use crate::engine::pictures;
use crate::engine::run::Stop;
use crate::engine::text::quote;
use crate::engine::win::{self, limited};
use crate::hands::apps::has_more_rights;
use std::fmt::Display;
use std::{mem, ptr};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::*;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::PW_RENDERFULLCONTENT;

#[derive(PartialEq)]
struct Place {
    window: isize,
    /// The window on the screen.
    rect: [i32; 4],
    /// The part of the window in the picture: left, top, width, height.
    part: [i32; 4],
    /// The address of its web page, and how far that is scrolled in percent.
    page: Option<(String, [f64; 2])>,
}

pub struct Picture {
    place: Place,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
}

impl Picture {
    fn pixel(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        let inside = x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32;
        let at = (y as usize).wrapping_mul(self.w as usize).wrapping_add(x as usize).wrapping_mul(4);
        inside.then(|| [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]])
    }

    /// Whether a place looks as it does in the other picture: what is right there, as the word on a small button, and most of what is around it.
    /// A text cursor that blinks there is no difference.
    fn same_at(&self, other: &Picture, x: i32, y: i32) -> bool {
        let differs = |(x, y): (i32, i32)| {
            self.pixel(x, y).zip(other.pixel(x, y)).is_some_and(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 32))
        };
        let same = |far: i32, share: usize| {
            let square = || (-far..=far).flat_map(|dy| (-far..=far).map(move |dx| (x + dx, y + dy)));
            square().filter(|place| differs(*place)).count() * share < square().count()
        };
        same(6, 5) && same(20, 4)
    }

    /// The part in which this picture of a window differs from an older one: left, top, right, bottom. A text cursor that blinks is no difference.
    pub fn changes(&self, old: &Picture) -> Option<[i32; 4]> {
        if (self.w, self.h) != (old.w, old.h) {
            return Some([0, 0, self.w as i32, self.h as i32]);
        }
        let differs = |at: &usize| self.pixels[*at..at + 3].iter().zip(&old.pixels[*at..at + 3]).any(|(a, b)| a.abs_diff(*b) > 32);
        let places =
            (0..self.pixels.len()).step_by(4).filter(differs).map(|at| (at as i32 / 4 % self.w as i32, at as i32 / 4 / self.w as i32));
        let part = places.fold(None, |part: Option<[i32; 4]>, (x, y)| {
            let [left, top, right, bottom] = part.unwrap_or([x, y, x, y]);
            Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
        });
        part.filter(|[left, top, right, bottom]| right - left > 3 || bottom - top > 60)
    }

    /// Whether the window has this place on the screen, as when the picture was made.
    pub fn is_at(&self, r: RECT) -> bool {
        self.place.rect == [r.left, r.top, r.right, r.bottom]
    }

    /// Whether a part of the picture is close to a point of the screen.
    pub fn near(&self, [left, top, right, bottom]: [i32; 4], spot: [i32; 2]) -> bool {
        let scale = self.w as f64 / self.place.part[2] as f64;
        let at = |i: usize| ((spot[i] - self.place.rect[i] - self.place.part[i]) as f64 * scale) as i32;
        (left - 40..right + 40).contains(&at(0)) && (top - 40..bottom + 40).contains(&at(1))
    }
}

/// The pixels of a window as Windows draws them now, four bytes each. The window itself draws them, so it can take long. None when nothing drew.
fn pixels(window: isize, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut bits = vec![0u8; w as usize * h as usize * 4];
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..info.bmiHeader
        };
        let screen = GetDC(ptr::null_mut());
        let (dc, bitmap) = (CreateCompatibleDC(screen), CreateCompatibleBitmap(screen, w, h));
        let old = SelectObject(dc, bitmap);
        let drawn = PrintWindow(window as HWND, dc, PW_RENDERFULLCONTENT) != 0;
        SelectObject(dc, old);
        let read = GetDIBits(dc, bitmap, 0, h as u32, bits.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) != 0;
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen);
        (read && (drawn || bits.iter().any(|byte| *byte != 0))).then_some(bits)
    }
}

/// The same pixels as a picture that is so many times as wide and as high.
pub fn enlarged(bits: &[u8], w: i32, h: i32, times: i32) -> windows::core::Result<Vec<u8>> {
    let (large_w, large_h) = ((w * times) as u32, (h * times) as u32);
    let mut pixels = vec![0; large_w as usize * large_h as usize * 4];
    unsafe {
        let imaging: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let whole = imaging.CreateBitmapFromMemory(w as u32, h as u32, &GUID_WICPixelFormat32bppBGR, w as u32 * 4, bits)?;
        let large = imaging.CreateBitmapScaler()?;
        large.Initialize(&whole, large_w, large_h, WICBitmapInterpolationModeCubic)?;
        large.CopyPixels(ptr::null(), large_w * 4, &mut pixels)?;
    }
    Ok(pixels)
}

/// How much smaller the picture of --look is than a window of this size.
pub fn scale(w: i32, h: i32) -> f64 {
    (1400.0 / w.max(h) as f64).min(1.0)
}

/// Of a minimized window Windows draws only its small title bar.
fn in_sight(window: isize) -> Result<(), Stop> {
    if minimized(window) {
        return fail("FAILED: this window is minimized, so there is no picture of it; --list shows its controls, and --size restore brings most windows up behind the others");
    }
    Ok(())
}

impl App<'_, '_> {
    /// The place of a window, and its pixels in full size.
    pub fn whole_picture(&self, window: isize) -> Result<(RECT, Vec<u8>), Stop> {
        let r = win::rect(window);
        let (w, h) = (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
        if !(1..=32767).contains(&w) || !(1..=32767).contains(&h) {
            return fail("FAILED: this window has no size for a picture");
        }
        let bits = if answers(window) { limited(5, move || pixels(window, w, h)) } else { None };
        let Some(bits) = bits else {
            return fail("FAILED: the window does not answer, so there is no picture of it; the program hangs or is busy");
        };
        let Some(bits) = bits else {
            let why = if has_more_rights(window) { ", because its program has more rights than Offhandy" } else { "" };
            return fail(format!("FAILED: Windows makes no picture of this window{why}"));
        };
        Ok((r, bits))
    }

    pub fn picture_of(&self, window: isize) -> Result<Picture, Stop> {
        let (r, bits) = self.whole_picture(window)?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let page = if is_chromium(window) { self.page_of(window)? } else { None };
        let mut part = [0, 0, w, h];
        if is_chrome(window) {
            if let Some(p) = page.as_ref().and_then(|page| page.rect()) {
                let (left, top) = ((p[0] - r.left).clamp(0, w - 1), (p[1] - r.top).clamp(0, h - 1));
                part = [left, top, (p[2] - r.left).min(w) - left, (p[3] - r.top).min(h) - top];
            }
        }
        let page = page.map(|page| -> Result<_, Stop> {
            let scrolled = |axis| page.now::<f64>(axis).map(Option::unwrap_or_default);
            Ok((
                self.text_of(&page)?,
                [scrolled(UIA_ScrollHorizontalScrollPercentPropertyId)?, scrolled(UIA_ScrollVerticalScrollPercentPropertyId)?],
            ))
        });
        let page = page.transpose()?;
        let scale = scale(part[2], part[3]);
        let (small_w, small_h) = (((part[2] as f64 * scale).round() as u32).max(1), ((part[3] as f64 * scale).round() as u32).max(1));
        let mut pixels = vec![0; (small_w * small_h * 4) as usize];
        let mut make = || -> windows::core::Result<()> {
            unsafe {
                let imaging: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let whole = imaging.CreateBitmapFromMemory(w as u32, h as u32, &GUID_WICPixelFormat32bppBGR, w as u32 * 4, &bits)?;
                let (cut, small) = (imaging.CreateBitmapClipper()?, imaging.CreateBitmapScaler()?);
                cut.Initialize(&whole, &WICRect { X: part[0], Y: part[1], Width: part[2], Height: part[3] })?;
                small.Initialize(&cut, small_w, small_h, WICBitmapInterpolationModeFant)?;
                small.CopyPixels(ptr::null(), small_w * 4, &mut pixels)
            }
        };
        make().map_err(|e| Stop::Fail(format!("FAILED: Windows makes no picture of this window: {e}")))?;
        Ok(Picture { place: Place { window, rect: [r.left, r.top, r.right, r.bottom], part, page }, w: small_w, h: small_h, pixels })
    }

    pub fn look(&mut self) -> Result<(), Stop> {
        uia()?; // brings every thread into the apartment that making a picture needs too
        self.settle()?;
        let Some(window) = self.top_window()? else { return fail("FAILED: there is no window to look at") };
        in_sight(window)?;
        let picture = self.picture_of(window)?;
        let unsaved = |e: &dyn Display| Stop::Fail(format!("FAILED: the picture is not saved: {e}"));
        let file = pictures::file("jpg").map_err(|e| unsaved(&e))?;
        let size = [picture.w, picture.h];
        pictures::write(&file, &picture.pixels, size, size).map_err(|e| unsaved(&e))?;
        let every = self.windows()?;
        let what = if is_chrome(window) && picture.place.part[1] > 0 {
            "page".into()
        } else if every.first() != Some(&window) {
            let title = title(window);
            if title.is_empty() {
                "dialog without a title".into()
            } else {
                format!("dialog {}", quote(&title, 90))
            }
        } else {
            "window".into()
        };
        let size = [picture.w, picture.h];
        self.run.session.app.picture = Some(picture);
        self.run.say_picture(&what, size, &file);
        for other in
            every.into_iter().filter(|w| *w != window && owner(*w) == owner(window) && !behind(*w) && !title(*w).is_empty()).take(3)
        {
            let title = quote(&title(other), 90);
            self.run.say(&format!("note: {title} is open too, and not in this picture; {title} as the WINDOW shows it"));
        }
        Ok(())
    }

    /// A place in the last picture as a window and a point of the screen. It must still look as it does in the picture: the
    /// window can have moved, scrolled or changed since.
    pub fn spot_in_picture(&mut self, x: u32, y: u32) -> Result<(isize, [i32; 2]), Stop> {
        let Some(old) = &self.run.session.app.picture else { return fail("FAILED: a place needs a --look first") };
        let window = old.place.window;
        let (w, h) = (old.w, old.h);
        if x >= w || y >= h || !exists(window) || !self.windows()?.contains(&window) {
            return fail("FAILED: that place is not in the picture of the last --look");
        }
        in_sight(window)?;
        let new = self.picture_of(window)?;
        let Some(old) = &self.run.session.app.picture else { return fail("FAILED: a place needs a --look first") };
        if new.place != old.place || !old.same_at(&new, x as i32, y as i32) {
            return fail(format!(
                "FAILED: {} has moved, scrolled or changed at that place since the last --look, so nothing was done; --look again",
                quote(&title(window), 90)
            ));
        }
        let [left, top, w, _] = new.place.part;
        let scale = new.w as f64 / w as f64;
        let on_screen = |start: i32, part: i32, at: u32| start + part + (at as f64 / scale).round() as i32;
        Ok((window, [on_screen(new.place.rect[0], left, x), on_screen(new.place.rect[1], top, y)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white picture with a black part: left, top, right, bottom.
    fn with([left, top, right, bottom]: [i32; 4]) -> Picture {
        let at = |i: i32| (left..right).contains(&(i % 60)) && (top..bottom).contains(&(i / 60));
        let pixels = (0..3600).flat_map(|i| [if at(i) { 0 } else { 255 }; 4]).collect();
        Picture { place: Place { window: 0, rect: [0, 0, 60, 60], part: [0, 0, 60, 60], page: None }, w: 60, h: 60, pixels }
    }

    #[test]
    fn a_place_that_has_changed_is_not_the_same() {
        let empty = with([0; 4]);
        assert!(!empty.same_at(&with([24, 24, 36, 36]), 30, 30), "a small sign at the place");
        assert!(empty.same_at(&with([30, 22, 32, 38]), 30, 30), "a text cursor");
        assert!(empty.same_at(&with([0, 0, 12, 12]), 30, 30), "something small beside it");
        assert!(!empty.same_at(&with([0, 0, 60, 22]), 30, 30), "much around it");
    }
}
