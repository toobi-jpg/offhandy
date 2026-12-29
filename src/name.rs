//! The name of the product, and what is called after it.

use std::ffi::{c_void, OsString};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::{env, io, mem, slice};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{TokenUser, TOKEN_INFORMATION_CLASS};
use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};

/// The program, and the pipe of its engine.
pub const NAME: &str = "offhandy";
/// Its name as the user sees it, on the second cursor. The class of every window that it draws begins with this too.
pub const WINDOWS: &str = "Offhandy";

/// Whether this program takes orders from the tests. A program for users never does: some of them switch its safety rules off.
pub const TEST_HOOKS: bool = cfg!(any(debug_assertions, feature = "test-hooks"));

/// A setting from the environment: `var("HOME")` is OFFHANDY_HOME.
fn var(name: &str) -> Option<OsString> {
    env::var_os(format!("OFFHANDY_{name}")).filter(|value| !value.is_empty())
}

/// A setting that only the tests use.
pub fn test_var(name: &str) -> Option<OsString> {
    var(name).filter(|_| TEST_HOOKS)
}

/// Where its notes, its list of faults and its Chrome profile are. Not in AppData: Windows shows packaged apps a private copy of that.
pub fn home() -> PathBuf {
    let own = var("HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    own.unwrap_or_else(|| env::home_dir().unwrap_or_default().join(".offhandy"))
}

#[link(name = "api-ms-win-security-base-l1-1-0", kind = "raw-dylib")] // advapi32 has it too, but the client would have to load that
extern "system" {
    fn GetTokenInformation(token: HANDLE, what: TOKEN_INFORMATION_CLASS, to: *mut c_void, size: u32, needed: *mut u32) -> i32;
}

/// The user of this process (`TokenUser`) or the level of its rights (`TokenIntegrityLevel`), as Windows writes them: S-1-5-21-...
pub fn sid(what: TOKEN_INFORMATION_CLASS) -> io::Result<String> {
    sid_of(-4isize as HANDLE, what)
}

/// The same for the token of another process.
pub fn sid_of(token: HANDLE, what: TOKEN_INFORMATION_CLASS) -> io::Result<String> {
    let (mut answer, mut size) = ([0usize; 16], 0); // an address, flags, and the SID itself with at most 68 bytes
    let sid = unsafe {
        if GetTokenInformation(token, what, answer.as_mut_ptr().cast(), mem::size_of_val(&answer) as u32, &mut size) == 0 {
            return Err(io::Error::last_os_error());
        }
        let start = answer[0] as *const u8;
        slice::from_raw_parts(start, 8 + 4 * *start.add(1) as usize)
    };
    let parts = sid[8..].as_chunks().0.iter().map(|part| format!("-{}", u32::from_le_bytes(*part)));
    Ok(format!("S-{}-{}{}", sid[0], sid[7], parts.collect::<String>()))
}

/// The pipe of the engine that runs from this program file for this user. A new version and a copy elsewhere are other files, so they get
/// an engine of their own, also when the copy has the same time stamp.
pub fn pipe(program: &Path) -> io::Result<String> {
    let file = OpenOptions::new().access_mode(0).open(program)?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let pair = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    let (number, written) =
        (pair(info.nFileIndexHigh, info.nFileIndexLow), pair(info.ftLastWriteTime.dwHighDateTime, info.ftLastWriteTime.dwLowDateTime));
    Ok(format!(r"\\.\pipe\{NAME}-{}-{:x}-{number:x}-{written:x}", sid(TokenUser)?, info.dwVolumeSerialNumber))
}
