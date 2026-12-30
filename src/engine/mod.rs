//! The engine: it drives Offhandy's own Chrome and the windows of apps, and stays in memory for 10 minutes after the last job.
//! The client starts it and talks to it over a named pipe that only this user can open. The pipe's name holds the time stamp
//! of this program, so a new build gets a new engine.

pub mod app;
mod args;
mod cdp;
mod clipboard;
mod faults;
mod front;
mod notes;
mod page;
pub mod pictures;
pub mod run;
mod socket;
mod split;
mod steps;
pub mod store;
pub mod tabs;
pub mod text;
pub mod theirs;
mod wait;
pub mod watch;
pub mod win;

use crate::hands::{self, Hands};
use crate::{name, settings, start};
use faults::Busy;
use run::{say, work, Caller, Engine};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, process, ptr, thread};
use tabs::{time, CLOSE_AFTER, LASTS};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::{TokenIntegrityLevel, TokenUser, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS};
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

/// So many calls at a time. More of them wait until one has ended.
const CALLS: u32 = 64;
/// A client sends its request as one line with not more bytes than this.
const LONGEST: u64 = 1 << 20;

fn request(pipe: &File) -> Option<Value> {
    let mut line = Vec::new();
    BufReader::new(pipe.take(LONGEST)).read_until(b'\n', &mut line).ok()?;
    serde_json::from_slice(&line).ok()
}

/// `_busy`: from the moment on that the caller is there, the engine does not end.
fn serve(engine: &Engine, pipe: File, _busy: Busy) {
    let Some(request) = request(&pipe) else { return };
    let texts =
        |name: &str| request[name].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>();
    let caller = Caller {
        pipe: &pipe,
        session: request["session"].as_str().unwrap_or("").into(),
        chrome: if name::TEST_HOOKS { texts("chrome") } else { Vec::new() },
        pictures: request["pictures"] == true,
    };
    let argv = texts("argv");
    let (mut faults, learns) = (Vec::new(), settings::learning().is_ok());
    let result = if argv.first().is_some_and(|word| word == "hands") {
        use_hands(engine, &caller, &argv[1..])
    } else {
        let session = engine.sessions.lock().unwrap().entry(caller.session.clone()).or_default().clone();
        work(engine, &session, &caller, &argv, &mut faults)
    };
    if let Err(text) = &result {
        say(&pipe, "err", text);
    }
    let recorded = if learns { faults::record(&engine.home, &faults) } else { None };
    for text in settings::news().into_iter().chain(store::news()).chain(recorded) {
        say(&pipe, "out", &text);
    }
    let _ = (&pipe).write_all(format!("{}\n", json!({"exit": result.is_err() as i32})).as_bytes());
    if !hands::works(&engine.hands) {
        engine.tidy(); // a window that closes can ask something, in front of the one that hands works in
        split::tidy();
    }
    drop(pipe); // the caller has its answer already, and the list can take long: others need the place
    if learns {
        faults::move_over(&engine.home);
    }
}

/// The steps of `offhandy hands`.
fn use_hands(engine: &Engine, caller: &Caller, argv: &[String]) -> Result<(), String> {
    let result = hands::parse(argv)
        .map_err(|why| format!("FAILED: {why}. offhandy hands --help shows the steps"))
        .and_then(|steps| hands::run(&engine.hands, caller, &steps));
    // it works on, so its page stays open. A run that holds the session tells that itself
    if let Some(mut session) = engine.sessions.lock().unwrap().get(&caller.session).and_then(|session| session.try_lock().ok()) {
        session.last_run = Some(Instant::now());
    }
    *engine.last_run.lock().unwrap() = Instant::now();
    result
}

/// The frame, the card with the steps and the second cursor are a process of their own: it can never hold up a step.
fn show(program: &Path, messages: Receiver<String>) {
    let mut view: Option<(OwnedHandle, File)> = None;
    for message in messages {
        if view.as_ref().is_none_or(|(process, _)| win::ended(process, 0)) {
            view = start_view(program);
        }
        if let Some((_, pipe)) = &mut view {
            let _ = pipe.write_all(message.as_bytes());
        }
    }
}

fn start_view(program: &Path) -> Option<(OwnedHandle, File)> {
    let (input, pipe) = win::pipe().ok()?;
    let nul = File::options().read(true).write(true).open("NUL").ok()?;
    let stdio = [input.as_raw_handle(), nul.as_raw_handle(), nul.as_raw_handle()];
    Some((start::start(program, &["--view".into()], Some(stdio), &[], None).ok()?.0, pipe))
}

fn housekeeping(engine: &Engine, exe: &Path, first: Option<String>) {
    engine.clear_downloads();
    loop {
        thread::sleep(Duration::from_secs(1));
        let busy = || engine.busy.load(Ordering::SeqCst) > 0 || hands::works(&engine.hands);
        let new = name::pipe(exe).ok() != first; // the time stamp is not enough: all files of a release have the same one
        pictures::tidy(false);
        hands::tidy(&engine.hands, new);
        if !busy() {
            let quiet = if new { Duration::ZERO } else { time("CLOSE_AFTER", CLOSE_AFTER) };
            // A pause inside a job, such as a question to the user, can be longer than that, and half a job must not be kept. So its steps wait until
            // just before the engine ends.
            let over = if new { quiet } else { time("SESSION_LASTS", LASTS).saturating_sub(Duration::from_secs(5)) };
            app::put_back(None, quiet); // nobody said --done
            app::worked::store_idle(engine, over);
            engine.tidy();
        } else if !hands::works(&engine.hands) {
            engine.see_user(); // a long run of another session must not hide that they were there
        }
        if !hands::works(&engine.hands) {
            split::tidy();
        }
        let idle = engine.last_run.lock().unwrap().elapsed();
        // a run with --every counts as busy also between two looks
        if (idle > Duration::from_secs(600) || new) && !hands::works(&engine.hands) && !Busy::any() && engine.close_all(new) && !Busy::any()
        {
            pictures::tidy(true); // the last question comes after it, because it can take long
            if !Busy::any() {
                split::tidy(); // the last pages have just closed
                process::exit(0);
            }
        }
    }
}

pub fn main() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let Ok(exe) = env::current_exe() else { return };
    let Ok(pipe) = name::pipe(&exe) else { return };
    let (stamp, home) = (Some(pipe.clone()), name::home());
    let _ = fs::create_dir_all(&home); // what needs it says so
    let (view, messages) = channel();
    let engine: &'static Engine = Box::leak(Box::new(Engine {
        downloads: name::test_var("DOWNLOADS").map(Into::into).or_else(win::downloads).unwrap_or(home.join("downloads")),
        hands: Mutex::new(Hands::new()),
        home,
        chrome: Mutex::new(None),
        theirs: Default::default(),
        sign_in: Mutex::new(None),
        opening: Mutex::new(()),
        sessions: Mutex::new(HashMap::new()),
        busy: AtomicUsize::new(0),
        last_run: Mutex::new(Instant::now()),
        view,
        count: AtomicU64::new(1),
    }));
    let name = start::wide(pipe.as_ref());
    // The pipe is for the user who started this program, and no program with fewer rights than this one may open it.
    let mut access =
        SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: ptr::null_mut(), bInheritHandle: 0 };
    let (Ok(user), Ok(level)) = (name::sid(TokenUser), name::sid(TokenIntegrityLevel)) else { return };
    let rights = start::wide(format!("D:P(A;;GA;;;{user})S:(ML;;NRNWNX;;;{level})").as_ref());
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rights.as_ptr(),
            SDDL_REVISION_1,
            &mut access.lpSecurityDescriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return;
    }
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE; // only one engine
    let program = exe.clone();
    thread::spawn(move || show(&program, messages));
    loop {
        // both ways, bytes, no callers from other computers
        let handle = unsafe {
            CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX | first, PIPE_REJECT_REMOTE_CLIENTS, CALLS, 65536, 65536, 0, &access)
        };
        if handle == INVALID_HANDLE_VALUE && first != 0 {
            return; // there is an engine already
        }
        if handle == INVALID_HANDLE_VALUE {
            thread::sleep(Duration::from_millis(20)); // too many calls: the next client waits
            continue;
        }
        if first != 0 {
            thread::spawn(watch::guard);
            let (exe, stamp) = (exe.clone(), stamp.clone());
            thread::spawn(move || housekeeping(engine, &exe, stamp));
            first = 0;
        }
        let pipe = unsafe { File::from_raw_handle(handle) };
        if unsafe { ConnectNamedPipe(handle, ptr::null_mut()) != 0 || GetLastError() == ERROR_PIPE_CONNECTED } {
            let work = thread::Builder::new().stack_size(16 << 20); // the controls of a page are a deep tree
            let busy = Busy::new();
            let _ = work.spawn(move || serve(engine, pipe, busy));
        }
    }
}
