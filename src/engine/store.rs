//! The small text files in the home folder: notes, faults and settings. One program at a time changes such a file, and replaces it as a whole.
//! What is damaged in it is put aside and never stops a job.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// How long a job waits for a file that another program holds.
pub const PATIENCE: Duration = Duration::from_secs(2);
/// Bytes: a longer file is a damaged one.
const LARGEST: u64 = 4 << 20;

pub fn today() -> String {
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

/// Where the lines after a heading begin and end.
pub fn part(lines: &[String], heading: &str) -> Option<(usize, usize)> {
    let from = lines.iter().position(|line| line.trim() == heading)? + 1;
    Some((from, lines[from..].iter().position(|line| line.starts_with("## ")).map_or(lines.len(), |n| from + n)))
}

/// Puts a line at the end of a part. All other lines stay as they are, also those that a person has written.
pub fn append(lines: &mut Vec<String>, heading: &str, line: String) {
    let Some((from, to)) = part(lines, heading) else { return };
    let at = (from..to).rev().find(|i| !lines[*i].trim().is_empty()).map_or(from, |i| i + 1);
    lines.insert(at, line);
    if at == from {
        lines.insert(at, String::new());
    }
}

/// Does it again for as long as another program has the file open.
fn patient<T>(end: Instant, work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    loop {
        match work() {
            Err(e)
                if [ERROR_SHARING_VIOLATION, ERROR_ACCESS_DENIED].contains(&(e.raw_os_error().unwrap_or(0) as u32))
                    && Instant::now() < end =>
            {
                sleep(Duration::from_millis(20))
            }
            result => return result,
        }
    }
}

/// Holds a file for one program on all PCs. The lock is another file, which is open without sharing: Windows itself ends it together
/// with its program. Where somebody has put a link in its place, it opens the link and not the file behind it.
pub fn hold(file: &Path, end: Instant) -> io::Result<File> {
    let mut how = OpenOptions::new();
    how.write(true).create(true).truncate(false).share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    patient(end, || how.open(file.with_extension("lock")))
}

/// A new file that takes the place of another one when it is complete. What is there already is of a killed engine, or a link that leads
/// somewhere else.
fn new_copy(file: &Path) -> io::Result<File> {
    let _ = fs::remove_file(file);
    File::create_new(file)
}

/// What can be read of a file, and whether that is all of it. A power cut can leave zeros in it.
fn load(file: &Path) -> io::Result<(String, bool)> {
    let mut bytes = Vec::new();
    File::open(file)?.take(LARGEST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST {
        return Ok((String::new(), false));
    }
    let text = String::from_utf8_lossy(&bytes).replace('\0', "");
    let whole = text.as_bytes() == bytes;
    Ok((text.trim_start_matches('\u{feff}').into(), whole))
}

/// The text of a file, empty when there is none.
pub fn read(file: &Path) -> io::Result<String> {
    match patient(Instant::now() + Duration::from_millis(200), || load(file)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        text => text.map(|(text, _)| text),
    }
}

/// What the next answer says about damaged files.
static NEWS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn news() -> Vec<String> {
    std::mem::take(&mut NEWS.lock().unwrap())
}

/// Keeps a copy of a damaged file, before a good one takes its place.
pub fn put_aside(file: &Path) -> Result<(), String> {
    let aside = file.with_extension(format!("damaged.{}", file.extension().unwrap_or("txt".as_ref()).display()));
    let _ = fs::remove_file(&aside); // it can be a link
    fs::copy(file, &aside).map_err(|e| format!("{} is damaged, and there is no copy of it: {e}", file.display()))?;
    let text = format!("note: {} was damaged. It goes on with what could be read; the old file is {}", file.display(), aside.display());
    let mut news = NEWS.lock().unwrap();
    if !news.contains(&text) {
        news.push(text);
    }
    Ok(())
}

/// Reads a file, changes its lines and replaces it, while it holds it. `new`: what stands in one that is not there or empty. `edit` returns
/// what the caller wants to know.
pub fn change<T>(file: &Path, new: &str, end: Instant, edit: impl FnOnce(&mut Vec<String>) -> Result<T, String>) -> Result<T, String> {
    let wrong = |e: io::Error| format!("{}: {e}", file.display());
    let _lock = hold(file, end).map_err(wrong)?;
    if fs::metadata(file).is_ok_and(|about| about.permissions().readonly()) {
        return Err(format!("{} is read-only", file.display()));
    }
    let (mut old, there, whole) = match patient(end, || load(file)) {
        Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => (String::new(), false, true), // and not when the other PC has gone
        text => text.map(|(text, whole)| (text, true, whole)).map_err(wrong)?,
    };
    if old.trim().is_empty() && whole {
        old = new.into();
    }
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    let answer = edit(&mut lines)?;
    if !whole {
        put_aside(file)?; // and not when it was the file of somebody else, which `edit` has refused
    }
    if lines.is_empty() {
        // nothing waits any more
        return if there { fs::remove_file(file).map(|()| answer).map_err(wrong) } else { Ok(answer) };
    }
    let text = lines.join("\n") + "\n";
    if text == old && whole {
        return Ok(answer);
    }
    let copy = file.with_extension("new");
    patient(end, || new_copy(&copy)).and_then(|mut to| to.write_all(text.as_bytes()).and_then(|()| to.sync_all())).map_err(wrong)?;
    // The caller has reported that already.
    if Instant::now() > end {
        return Err(format!("{}: it took too long, so nothing was written", file.display()));
    }
    let [from, to] = [&copy, file].map(|path| crate::start::wide(path.as_ref()));
    // A list that was not there must not take the place of one that another PC has made since then.
    let how = MOVEFILE_WRITE_THROUGH | if there { MOVEFILE_REPLACE_EXISTING } else { 0 };
    let replace = || if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), how) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    patient(end, replace).map(|()| answer).map_err(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_put_aside_and_goes_on() {
        let folder = std::env::temp_dir().join(format!("offhandy-store-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (file, aside) = (folder.join("list.md"), folder.join("list.damaged.md"));
        let add = || {
            change(&file, "# Head\n", Instant::now() + PATIENCE, |lines| {
                lines.push("new".into());
                Ok(())
            })
        };
        for (bytes, left, kept) in [
            (&b"a\nb \xff\n"[..], "a\nb \u{fffd}\nnew\n", true),
            (b"a\n\0\0\0\0", "a\nnew\n", true),
            (b"", "# Head\nnew\n", false),
            (b"\xef\xbb\xbfa\n", "a\nnew\n", false),
        ] {
            let _ = fs::remove_file(&aside);
            fs::write(&file, bytes).unwrap();
            add().unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), left);
            assert_eq!(fs::read(&aside).is_ok_and(|old| old == bytes), kept);
        }
        File::create(&file).unwrap().set_len(LARGEST + 1).unwrap();
        assert!(read(&file).unwrap().is_empty() && add().is_ok() && fs::metadata(&aside).unwrap().len() > LARGEST);
        assert_eq!(read(&file).unwrap(), "new\n");
        assert!(news().iter().any(|text| text.contains("list.damaged.md")));

        let other = folder.join("other.txt");
        fs::write(&other, "of the user").unwrap();
        fs::hard_link(&other, file.with_extension("new")).unwrap();
        add().unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), "of the user", "a link in the place of the new file is not followed");

        let held = hold(&file, Instant::now()).unwrap();
        assert!(add().is_err() && read(&file).unwrap().ends_with("new\nnew\n"), "a locked file can still be read");
        drop(held);
        let mut rights = fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&file, rights.clone()).unwrap();
        assert!(add().is_err_and(|why| why.contains("read-only")));
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        fs::set_permissions(&file, rights).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }
}
