//! Starts a program so that it inherits exactly the handles it needs. std::process::Command would pass on every handle that
//! can be inherited, also the caller's output pipe: the caller's shell would then wait for the engine.

use std::ffi::{c_void, OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::{mem, ptr};
use windows_sys::Win32::Foundation::{CloseHandle, SetHandleInformation, ERROR_ACCESS_DENIED, HANDLE, HANDLE_FLAG_INHERIT};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList, UpdateProcThreadAttribute, CREATE_BREAKAWAY_FROM_JOB,
    CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

pub fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

/// One argument for a command line, in the way that Windows programs take it apart.
fn quoted(arg: &OsStr) -> OsString {
    let text = arg.to_string_lossy();
    if !text.is_empty() && !text.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let (mut out, mut slashes) = (String::from("\""), 0);
    for c in text.chars() {
        if c == '"' {
            out.push_str(&"\\".repeat(slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out.into()
}

/// `stdio` is for all three standard handles, `others` are inherited too, `show` is how the first window opens.
/// Returns the process and its id.
pub fn start(
    program: &Path,
    args: &[OsString],
    stdio: Option<[HANDLE; 3]>,
    others: &[HANDLE],
    show: Option<u16>,
) -> io::Result<(OwnedHandle, u32)> {
    start_from(ptr::null_mut(), program, args, stdio, others, show)
}

/// The same with another process as the parent, or null. Handles for the new process would have to be handles of that parent.
pub fn start_from(
    parent: HANDLE,
    program: &Path,
    args: &[OsString],
    stdio: Option<[HANDLE; 3]>,
    others: &[HANDLE],
    show: Option<u16>,
) -> io::Result<(OwnedHandle, u32)> {
    let mut command = OsString::from("\"");
    command.push(program);
    command.push("\"");
    for arg in args {
        command.push(" ");
        command.push(quoted(arg));
    }
    if command.encode_wide().any(|unit| unit == 0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a text for the program holds a NUL"));
        // Windows would leave out the rest
    }
    let application = wide(program.as_os_str());
    let folder = wide(program.parent().unwrap_or(Path::new(".")).as_os_str());
    let mut handles: Vec<HANDLE> = stdio.iter().flatten().chain(others).copied().collect();
    handles.sort();
    handles.dedup(); // Windows refuses a list that names a handle twice, or none
    let inherit = !handles.is_empty();
    let (attribute, value, length): (u32, *const c_void, usize) = if parent.is_null() {
        (PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_ptr().cast(), mem::size_of_val(&handles[..]))
    } else {
        (PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, ptr::from_ref(&parent).cast(), mem::size_of::<HANDLE>())
    };

    unsafe {
        for handle in &handles {
            if SetHandleInformation(*handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut size = 0;
        InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut size);
        let mut buffer = vec![0usize; size.div_ceil(mem::size_of::<usize>())];
        let attributes = buffer.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(attributes, 1, 0, &mut size) == 0 {
            return Err(io::Error::last_os_error());
        }
        if (inherit || !parent.is_null())
            && UpdateProcThreadAttribute(attributes, 0, attribute as usize, value, length, ptr::null_mut(), ptr::null()) == 0
        {
            return Err(io::Error::last_os_error());
        }

        let mut startup: STARTUPINFOEXW = mem::zeroed();
        startup.StartupInfo.cb = mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes;
        if let Some([input, output, error]) = stdio {
            startup.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = input;
            startup.StartupInfo.hStdOutput = output;
            startup.StartupInfo.hStdError = error;
        }
        if let Some(show) = show {
            startup.StartupInfo.dwFlags |= STARTF_USESHOWWINDOW;
            startup.StartupInfo.wShowWindow = show;
        }

        let create = |breakaway: u32| {
            // CreateProcessW may write into the command line, so each try gets its own copy.
            let mut line = wide(&command);
            let mut process: PROCESS_INFORMATION = mem::zeroed();
            if CreateProcessW(
                application.as_ptr(),
                line.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                inherit as i32,
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | EXTENDED_STARTUPINFO_PRESENT | breakaway,
                ptr::null(),
                folder.as_ptr(),
                &startup.StartupInfo,
                &mut process,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            CloseHandle(process.hThread);
            Ok((OwnedHandle::from_raw_handle(process.hProcess), process.dwProcessId))
        };
        let mut result = create(CREATE_BREAKAWAY_FROM_JOB); // it outlives the caller's job
        if matches!(&result, Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)) {
            result = create(0);
        }
        DeleteProcThreadAttributeList(attributes);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_gets_its_arguments_back() {
        for (arg, line) in
            [("plain", "plain"), ("", "\"\""), (r"C:\My files\", r#""C:\My files\\""#), (r#"a\"b"#, r#""a\\\"b""#), (r"C:\x\", r"C:\x\")]
        {
            assert_eq!(quoted(arg.as_ref()), line);
        }
    }

    #[test]
    fn no_argument_can_cut_off_the_others() {
        let program = std::env::current_exe().unwrap();
        let result = start(&program, &["--list\0".into(), "--exact".into()], None, &[], None);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}
