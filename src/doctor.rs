//! `offhandy doctor`: whether this PC has what Offhandy needs, a line for each part. It changes nothing and opens no window.

use crate::client::{self, Engine};
use crate::engine::app::browsers::{own, Browser, BROWSERS};
use crate::engine::theirs::door;
use crate::engine::win::limited;
use crate::{hands, name, settings};
use std::path::Path;
use std::process::{self, exit};
use std::time::Instant;
use std::{env, fs, io};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};

fn engine() -> Result<String, String> {
    let began = Instant::now();
    // Without steps it lists the open windows, in less than a second.
    let done = limited(20, || Engine::new().and_then(|engine| client::ask(&engine.connect()?, &[], "doctor", false, |_| {})));
    let why = match done {
        Some(Ok(0)) => return Ok(format!("the engine answers, after {:.2} s", began.elapsed().as_secs_f64())),
        Some(Ok(_)) => "the engine cannot list the open windows".into(),
        Some(Err(why)) => why,
        None => "the engine does not answer".into(),
    };
    Err(format!("{why}. End every {0}.exe in the Task Manager and try again. An antivirus program must allow {0}.exe", name::NAME))
}

fn browser() -> Result<String, String> {
    let own = own()
        .map_err(|why| format!("{why}. Install one, for example from https://www.google.com/chrome, or see offhandy config own-browser"))?;
    Ok(format!("{} {} for Offhandy's own window", own.called, version(&own.program).unwrap_or("of an unknown version".into())))
}

/// Chrome keeps each of its versions in a folder beside the program. After an update there are two for a while, and the next start takes
/// the newer one.
fn version(program: &Path) -> Option<String> {
    let folders = fs::read_dir(program.parent()?).ok()?.flatten().filter_map(|entry| entry.file_name().into_string().ok());
    let numbers = |name: String| name.split('.').map(|number| number.parse().ok()).collect::<Option<Vec<u32>>>();
    let newest = folders.filter_map(numbers).filter(|numbers| numbers.len() == 4).max()?;
    Some(newest.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
}

fn home() -> Result<String, String> {
    let home = name::home();
    let file = home.join(format!("doctor-{}", process::id()));
    match fs::write(&file, name::NAME).and_then(|()| fs::remove_file(&file)) {
        Ok(()) => Ok(format!("{} can be written: its notes, faults, settings and browser profile are there", home.display())),
        Err(e) => Err(format!("cannot write in {}: {e}. Repair the folder, or name another one in OFFHANDY_HOME", home.display())),
    }
}

fn screens() -> String {
    match unsafe { GetSystemMetrics(SM_CMONITORS) } {
        0 | 1 => "one screen: the work stays behind the other windows".into(),
        count => format!("{count} screens: the user can watch on the leftmost side screen"),
    }
}

/// How Offhandy can work in the user's own browsers. Both ways are fine, so none is a problem.
fn theirs() -> impl Iterator<Item = String> {
    BROWSERS.iter().filter(|browser| browser.file().is_some()).map(|browser| {
        let Browser { window, called, .. } = browser;
        if door(browser, &[]).is_some() {
            return format!("the user's own {called}: remote debugging is on, so the steps work there beside them, after they press Allow");
        }
        format!("the user's own {called}: remote debugging is off, or it is closed, so the steps work there only while they are in another program. Only the user can switch it on, in {window}://inspect/#remote-debugging")
    })
}

/// It is off until the user allows it, so that is no problem.
fn hands() -> String {
    let file = hands::permission().unwrap_or_default();
    let state = if file.is_file() { "allowed, by" } else { "not allowed. Only the user can change that, with" };
    format!("the real mouse and keyboard ({} hands): {state} the empty file {}", name::NAME, file.display())
}

/// Another version, or a copy in another folder, has an engine of its own.
fn others() -> Option<String> {
    let files = client::others();
    let more = if files.len() > 1 { format!(" and {} more", files.len() - 1) } else { String::new() };
    let why =
        "Only one at a time can use the same home folder for websites. Each ends 10 minutes after its last work, or with its last page";
    Some(format!("another version runs too: {}{more}. {why}", files.first()?.display()))
}

/// The lines, and whether something keeps Offhandy from working.
pub fn report() -> (String, bool) {
    let program = env::current_exe().unwrap_or_default();
    let mut lines = vec![format!("{}: {}", client::VERSION, program.display())];
    // The engine first: it makes the home folder when it starts for the first time.
    let parts: Vec<_> = [engine(), browser(), home(), Ok(screens())].into_iter().chain(theirs().map(Ok)).chain([Ok(hands())]).collect();
    let problems = parts.iter().any(Result::is_err);
    lines.extend(parts.into_iter().map(|part| part.map_or_else(|text| format!("PROBLEM  {text}"), |text| format!("ok       {text}"))));
    lines.extend(settings::unusual().into_iter().chain(others()).map(|text| format!("note     {text}")));
    (lines.join("\n"), problems)
}

pub fn main() {
    let (lines, problems) = report();
    client::print(io::stdout(), lines.as_bytes());
    exit(problems.into());
}
