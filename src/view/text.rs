//! Words as masks, by DirectWrite.

use crate::view::art::{round, Mask};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Graphics::DirectWrite::*;

/// One line of text. Every advance is a whole number of pixels.
pub struct Ink {
    pub mask: Mask,
    pub width: f64,
    base: i32,  // the row of the baseline in the mask
    below: i32, // from the middle of the line to its baseline
}

impl Ink {
    /// Where the mask begins when the middle of the line is at this height.
    pub fn top(&self, middle: f64) -> i32 {
        round(middle) + self.below - self.base
    }
}

pub struct Type {
    factory: IDWriteFactory6,
    faces: [IDWriteFontFace5; 2],
    known: RefCell<HashMap<(String, i32, bool), Rc<Ink>>>,
}

fn axis(tag: &[u8; 4], value: f32) -> DWRITE_FONT_AXIS_VALUE {
    DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*tag)), value }
}

/// Opens a font of Windows.
fn face(factory: &IDWriteFactory6, file: &str, axes: &[DWRITE_FONT_AXIS_VALUE]) -> Result<IDWriteFontFace5> {
    let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    unsafe {
        let file = factory.CreateFontFileReference(&HSTRING::from(format!(r"{windows}\Fonts\{file}")), None)?;
        factory.CreateFontFaceReference(&file, 0, DWRITE_FONT_SIMULATIONS_NONE, axes)?.CreateFontFace()
    }
}

impl Type {
    pub fn new() -> Result<Self> {
        let factory: IDWriteFactory6 = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        // Windows 10 has only the old ones.
        let open = |weight, old| {
            face(&factory, "SegUIVar.ttf", &[axis(b"wght", weight), axis(b"opsz", 10.0)]).or_else(|_| face(&factory, old, &[]))
        };
        let faces = [open(400.0, "segoeui.ttf")?, open(600.0, "seguisb.ttf")?];
        Ok(Type { factory, faces, known: RefCell::default() })
    }

    pub fn ink(&self, text: &str, size: i32, bold: bool) -> Rc<Ink> {
        let mut known = self.known.borrow_mut();
        if known.len() > 100 {
            known.clear();
        }
        known.entry((text.to_string(), size, bold)).or_insert_with(|| Rc::new(self.write(text, size, bold))).clone()
    }

    fn write(&self, text: &str, size: i32, bold: bool) -> Ink {
        let face = &self.faces[bold as usize];
        let letters: Vec<u32> = text.chars().map(u32::from).collect();
        let count = letters.len() as u32;
        let (mut glyphs, mut wide, mut metrics) = (vec![0u16; letters.len()], vec![0i32; letters.len()], DWRITE_FONT_METRICS::default());
        unsafe {
            face.GetGlyphIndices(letters.as_ptr(), count, glyphs.as_mut_ptr()).ok();
            face.GetDesignGlyphAdvances(count, glyphs.as_ptr(), wide.as_mut_ptr(), false).ok();
            (**face).cast::<IDWriteFontFace>().unwrap().GetMetrics(&mut metrics);
        }
        let k = size as f64 / metrics.designUnitsPerEm as f64;
        // rounded over 1/64 of a pixel, as FreeType does it: 6.498 gives 7
        let advances: Vec<f32> = wide.iter().map(|&v| ((v as f64 * k * 64.0).round() / 64.0).round() as f32).collect();
        let width = advances.iter().sum::<f32>() as f64;
        let (up, down) = ((metrics.ascent as f64 * k).ceil(), (metrics.descent as f64 * k).ceil());
        let run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(face.cast().ok()),
            fontEmSize: size as f32,
            glyphCount: count,
            glyphIndices: glyphs.as_ptr(),
            glyphAdvances: advances.as_ptr(),
            ..Default::default()
        };
        let mut mask = Mask::new(width as i32 + 1, (up + down) as i32);
        if count > 0 {
            let _ = self.raster(&run, up as f32, &mut mask);
        }
        drop(ManuallyDrop::into_inner(run.fontFace));
        Ink { mask, width, base: up as i32, below: ((up - down) / 2.0).round() as i32 }
    }

    fn raster(&self, run: &DWRITE_GLYPH_RUN, baseline: f32, mask: &mut Mask) -> Result<()> {
        unsafe {
            let analysis = self.factory.CreateGlyphRunAnalysis(
                run,
                None,
                DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                0.0,
                baseline,
            )?;
            let r = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let mut alpha = vec![0u8; ((r.right - r.left) * (r.bottom - r.top)) as usize];
            analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &r, &mut alpha)?;
            for y in r.top.max(0)..r.bottom.min(mask.height) {
                for x in r.left.max(0)..r.right.min(mask.width) {
                    let at = (y - r.top) * (r.right - r.left) + x - r.left;
                    mask.data[(y * mask.width + x) as usize] = alpha[at as usize] as f32 / 255.0;
                }
            }
            Ok(())
        }
    }
}
