//! The client: passes its arguments to the engine, the same program that stays in memory, over a named pipe and prints the answer.

use crate::engine::run::NOTHING_OPEN;
use crate::start::{start, wide};
use crate::{hands, name, settings};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::process::exit;
use std::time::{Duration, Instant};
use std::{env, ptr, thread};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, HANDLE};
use windows_sys::Win32::Security::{TokenIntegrityLevel, TokenUser, TOKEN_QUERY};
use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
use windows_sys::Win32::System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW};
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};

#[link(name = "api-ms-win-core-processthreads-l1-1-0", kind = "raw-dylib")] // advapi32 has it too, see name.rs
extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, token: *mut HANDLE) -> i32;
}

/// The level of the rights of a normal program.
const MEDIUM: u32 = 0x2000;
const BUSY_LIMIT: Duration = Duration::from_secs(5);
const START_LIMIT: Duration = Duration::from_secs(10);

/// The engine that runs from the file of this program. Its errors are texts for the caller.
pub struct Engine {
    file: PathBuf,
}

impl Engine {
    pub fn new() -> Result<Engine, String> {
        env::current_exe().map(|file| Engine { file }).map_err(|e| format!("cannot find the file of this program: {e}"))
    }

    fn pipe(&self) -> Result<String, String> {
        name::pipe(&self.file).map_err(|e| format!("cannot read {}: {e}", self.file.display()))
    }

    fn start(&self) -> io::Result<()> {
        let nul = OpenOptions::new().read(true).write(true).open("NUL")?;
        start(&self.file, &["--engine".into()], Some([nul.as_raw_handle(); 3]), &[], None)?;
        Ok(())
    }

    /// Any program could make a pipe with this name before the engine starts, and the request holds all that gets typed. One with fewer
    /// rights could also start the program of the engine and change it in memory.
    fn owns(&self, pipe: &File) -> bool {
        let Some((process, program)) = server(pipe) else { return false };
        let same = fs::canonicalize(program).is_ok_and(|program| fs::canonicalize(&self.file).is_ok_and(|own| own == program));
        same && has_rights(&process).unwrap_or(false)
    }

    /// A pipe to the engine, which starts now when it does not run.
    pub fn connect(&self) -> Result<File, String> {
        let name = self.pipe()?;
        let wide_name = wide(OsStr::new(&name));
        let mut deadline = Instant::now() + BUSY_LIMIT;
        let mut started = false;
        loop {
            let error = match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(&name) {
                Ok(pipe) if self.owns(&pipe) => return Ok(pipe),
                Ok(_) => return Err("another program has made the pipe of the engine, so nothing was sent".into()),
                Err(error) => error,
            };
            let code = error.raw_os_error().unwrap_or(0) as u32;
            if code == ERROR_FILE_NOT_FOUND && !started {
                self.start().map_err(|e| format!("the engine did not start: {e}"))?;
                started = true;
                deadline = Instant::now() + START_LIMIT;
                continue;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match code {
                ERROR_FILE_NOT_FOUND if left.is_zero() => return Err("the engine did not start".into()),
                ERROR_FILE_NOT_FOUND => thread::sleep(Duration::from_millis(5)),
                ERROR_PIPE_BUSY if left.is_zero() => return Err("the engine is busy".into()),
                ERROR_PIPE_BUSY => unsafe {
                    WaitNamedPipeW(wide_name.as_ptr(), left.as_millis().max(1) as u32);
                },
                ERROR_ACCESS_DENIED => {
                    return Err("the engine runs with more rights than this program, for example as administrator, so it takes no orders from here. It ends 10 minutes after its last work, or with its last page".into())
                }
                _ => return Err(format!("cannot open the engine's pipe: {error}")),
            }
        }
    }
}

/// Whether a process runs for the user of this one, and with the rights of a normal program or with those of this one. The engine of a
/// normal program is good enough for one that runs as administrator.
fn has_rights(process: &OwnedHandle) -> io::Result<bool> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let level = |sid: String| sid.rsplit('-').next().and_then(|level| level.parse().ok()).unwrap_or(0);
    let (its, own) = (level(name::sid_of(token.as_raw_handle(), TokenIntegrityLevel)?), level(name::sid(TokenIntegrityLevel)?));
    Ok(its >= own.min(MEDIUM) && name::sid_of(token.as_raw_handle(), TokenUser)? == name::sid(TokenUser)?)
}

/// The process at the other end of a pipe, and its program.
fn server(pipe: &File) -> Option<(OwnedHandle, PathBuf)> {
    let (mut pid, mut path, mut size) = (0, [0u16; 1024], 1024);
    unsafe {
        GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        let known = QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut size) != 0;
        known.then(|| (process, OsString::from_wide(&path[..size as usize]).into()))
    }
}

/// The programs of the engines that belong to other versions or copies.
pub fn others() -> Vec<PathBuf> {
    let own = Engine::new().and_then(|engine| engine.pipe()).unwrap_or_default();
    let pipes = fs::read_dir(r"\\.\pipe\").into_iter().flatten().flatten().map(|pipe| format!(r"\\.\pipe\{}", pipe.file_name().display()));
    let engines = pipes.filter(|pipe| *pipe != own && pipe.starts_with(&format!(r"\\.\pipe\{}-", name::NAME)));
    engines
        .filter_map(|pipe| server(&OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(pipe).ok()?))
        .map(|(_, program)| program)
        .collect()
}

/// Sends the steps, gives each part of the answer to `part`, and returns the exit code. `pictures`: the answer holds the pictures of
/// --look themselves, not the paths of their files.
pub fn ask(mut pipe: &File, args: &[String], session: &str, pictures: bool, mut part: impl FnMut(&Value)) -> Result<i32, String> {
    let chrome = name::test_var("CHROME_ARGS").and_then(|list| serde_json::from_str(&list.to_string_lossy()).ok()).filter(Value::is_array);
    let request = json!({"argv": args, "session": session, "pictures": pictures, "chrome": chrome.unwrap_or_else(|| json!([]))});
    let request = request.to_string() + "\n";
    // After a failed write the engine may still have the request: read on, and never send it again.
    let _ = pipe.write_all(request.as_bytes());

    let mut answers = BufReader::new(pipe);
    let mut line = Vec::new();
    loop {
        line.clear();
        if !matches!(answers.read_until(b'\n', &mut line), Ok(n) if n > 0) || !line.ends_with(b"\n") {
            return Err("the engine stopped in the middle; look at the page before you repeat a step".into());
        }
        // No answer of the engine is anything but JSON: then show the line as it is.
        let answer = serde_json::from_slice(&line).unwrap_or_else(|_| json!({"out": String::from_utf8_lossy(line.trim_ascii_end())}));
        part(&answer);
        if let Some(code) = answer["exit"].as_i64() {
            return Ok(code as i32);
        }
    }
}

/// The conversation that this call belongs to, as Claude Code, Codex and Antigravity name it to a shell. One that another one has started has
/// the names of both.
pub fn session() -> String {
    let names = ["CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "ANTIGRAVITY_CONVERSATION_ID"].into_iter().filter_map(env::var_os);
    names.map(|name| name.to_string_lossy().into_owned()).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Takes `--as NAME` from the front of the steps, and returns the session that they belong to. With it an agent that works beside
/// another one in the same conversation gets a session of its own.
pub fn take_name(args: &mut Vec<String>, session: &str) -> Result<String, String> {
    let Some(first) = args.first().filter(|arg| *arg == "--as" || arg.starts_with("--as=")) else { return Ok(session.into()) };
    let name = match first.split_once('=') {
        Some((_, name)) => name.to_string(),
        None if args.len() > 1 => args.remove(1),
        None => String::new(),
    };
    args.remove(0);
    match name.trim().to_lowercase() {
        name if name.is_empty() || name.starts_with('-') => {
            Err("argument --as: a name must follow, and then the window and the steps".into())
        }
        name => Ok(format!("{session} {name}")),
    }
}

pub const VERSION: &str = if name::TEST_HOOKS {
    concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"), ", built for tests")
} else {
    concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"))
};

const HELP: &str = include_str!("help.txt");

/// What the help says about one step: the parts that begin with it, or else those that name it. None when it names no such step.
fn help_of(step: &str) -> Option<String> {
    let step = format!("--{}", step.trim_start_matches('-'));
    let depth = |line: &str| line.len() - line.trim_start().len();
    let lines: Vec<&str> = HELP.lines().collect();
    // a line that begins further in goes on with the one above it, and so does each line of a paragraph at the edge
    let parts: Vec<_> = lines.chunk_by(|a, b| depth(b) > 2 || !a.is_empty() && !b.is_empty() && depth(a) + depth(b) == 0).collect();
    let first = |name: &str| name.split(' ').find(|word| !["edge", "chrome", "brave"].contains(word)) == Some(&step);
    let begins = |part: &&[&str]| part[0].trim_start().split(", ").any(first);
    let word = |c: char| c.is_alphanumeric() || c == '-';
    let names = |part: &&[&str]| part.iter().any(|line| line.split(|c| !word(c)).any(|name| name == step));
    let mut found: Vec<_> = parts.iter().copied().filter(begins).collect();
    if found.is_empty() {
        found = parts.into_iter().filter(names).collect();
    }
    (!found.is_empty()).then(|| found.concat().join("\n"))
}

/// What needs no engine.
pub fn about(args: &[String]) -> Option<Cow<'static, str>> {
    match args.first()?.as_str() {
        "-h" | "--help" => Some(args.get(1).and_then(|step| help_of(step)).map_or(HELP.trim_end().into(), Cow::from)),
        "hands" if args[1..].iter().all(|arg| arg == "-h" || arg == "--help") => Some(hands::HELP.trim_end().into()),
        "--version" if args.len() == 1 => Some(VERSION.into()),
        _ => None,
    }
}

/// A reader that has gone away (`offhandy ... | head -1`) must not stop the steps, so errors are ignored.
pub fn print(mut to: impl Write, text: &[u8]) {
    let _ = to.write_all(&[text, b"\n"].concat());
    let _ = to.flush();
}

pub fn main() {
    let mut args: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let agent = session();
    let session = take_name(&mut args, &agent);
    if let Some(text) = about(&args) {
        return print(io::stdout(), text.as_bytes());
    }
    if let Some(why) = settings::refused().filter(|_| !agent.is_empty()) {
        print(io::stderr(), why.as_bytes()); // the user themselves can still call it
        exit(1);
    }

    let over = !args.is_empty() && args.iter().all(|arg| arg == "--done" || arg == "--close");
    let result = session.and_then(|session| {
        let engine = Engine::new()?;
        if over && !fs::exists(engine.pipe()?).unwrap_or(true) {
            if args.iter().any(|arg| arg == "--close") {
                print(io::stdout(), NOTHING_OPEN.as_bytes());
            }
            return Ok(0); // an engine that does not run has nothing to end
        }
        ask(&engine.connect()?, &args, &session, false, |answer| {
            if let Some(text) = answer["out"].as_str() {
                print(io::stdout(), text.as_bytes());
            }
            if let Some(text) = answer["err"].as_str() {
                print(io::stderr(), text.as_bytes());
            }
        })
    });
    exit(result.unwrap_or_else(|error| {
        print(io::stderr(), format!("FAILED: {error}").as_bytes());
        1
    }));
}
