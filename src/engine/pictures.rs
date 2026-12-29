//! The files with the pictures of --look. They show what the user has on the screen, so none of them stays for long.

use super::app::uia::uia;
use crate::name;
use std::collections::hash_map::RandomState;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{io, process, ptr};
use windows::core::{w, Interface, HSTRING, PWSTR};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;

/// The time that Claude has to look at a picture.
const STAY: Duration = Duration::from_secs(300);

fn folder() -> PathBuf {
    name::home().join("pictures")
}

/// A new, empty file for a picture. Its name has the number of this engine and a random one that no other program can guess.
pub fn file(ending: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder())?;
    let file = folder().join(format!("{}-{}-{:016x}.{ending}", name::NAME, process::id(), RandomState::new().hash_one(())));
    File::create_new(&file)?;
    Ok(file)
}

/// Writes these pixels, four bytes each, as a JPEG of another size: for a window of 1660 x 930 a PNG took 20 ms, and this 14.
pub fn write(file: &Path, pixels: &[u8], [w, h]: [u32; 2], size: [u32; 2]) -> windows::core::Result<()> {
    let _ = uia(); // it starts COM for all threads
    unsafe {
        let imaging: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let whole = imaging.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, pixels)?;
        let small = imaging.CreateBitmapScaler()?;
        small.Initialize(&whole, size[0], size[1], WICBitmapInterpolationModeFant)?;
        let (stream, encoder) = (imaging.CreateStream()?, imaging.CreateEncoder(&GUID_ContainerFormatJpeg, ptr::null())?);
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let (frame, options): (IWICBitmapFrameEncode, IPropertyBag2) = frame.zip(options).ok_or(windows::core::Error::empty())?;
        // small coloured letters stay sharp
        for (name, value) in
            [(w!("ImageQuality"), VARIANT::from(0.9f32)), (w!("JpegYCrCbSubsampling"), VARIANT::from(WICJpegYCrCbSubsampling444.0 as u8))]
        {
            options.Write(1, &PROPBAG2 { pstrName: PWSTR(name.as_ptr().cast_mut()), ..Default::default() }, &value)?;
        }
        frame.Initialize(&options)?;
        frame.WriteSource(&small.cast::<IWICBitmapSource>()?, ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

/// Takes a picture out of the folder, for a caller that gets it in the answer: in the form that JSON can hold (base64).
pub fn take(file: &Path) -> Option<String> {
    let data = fs::read(file).ok()?;
    let _ = fs::remove_file(file);
    Some(encode(&data))
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let bits = part.iter().chain(&[0; 2]).take(3).fold(0, |bits, byte| bits << 8 | u32::from(*byte));
        for i in 0..4 {
            out.push(if i > part.len() { '=' } else { LETTERS[(bits >> (18 - 6 * i) & 63) as usize] as char });
        }
    }
    out
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut values = [None; 256];
    LETTERS.iter().zip(0u32..).for_each(|(letter, n)| values[*letter as usize] = Some(n));
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for part in text.trim_end_matches('=').as_bytes().chunks(4) {
        let bits = part.iter().try_fold(0, |bits, b| Some(bits << 6 | values[*b as usize]?))? << (6 * (4 - part.len()));
        out.extend(&bits.to_be_bytes()[1..part.len()]);
    }
    Some(out)
}

/// The engine that made a picture. None for a file of the user: with another OFFHANDY_HOME this can be the folder of their photos.
fn maker(file: &OsStr) -> Option<u32> {
    file.to_str()?.strip_prefix(name::NAME)?.strip_prefix('-')?.split_once('-')?.0.parse().ok()
}

/// Deletes the old pictures, also those of an engine that was killed. When this engine ends, all its own ones go.
pub fn tidy(ends: bool) {
    for file in fs::read_dir(folder()).into_iter().flatten().flatten() {
        let Some(engine) = maker(&file.file_name()) else { continue };
        let old = || file.metadata().and_then(|about| about.modified()).is_ok_and(|made| made.elapsed().is_ok_and(|age| age > STAY));
        if ends && engine == process::id() || old() {
            let _ = fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        let known =
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")];
        for (data, text) in known {
            assert_eq!((encode(data.as_bytes()), decode(text)), (text.into(), Some(data.into())));
        }
        assert_eq!(encode(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(decode("a*b"), None);
    }
}
