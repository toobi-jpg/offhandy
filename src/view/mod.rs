//! The live view: it shows where the engine works. Around the window it uses lies a thin frame that lights up with every step, a second
//! cursor moves on the page. When the user wants it, a small card in the title bar names the step of this moment and the last ones. They lie
//! directly above that window and under every other one, so nothing of this covers a window of the user. While a step only
//! waits, all but one line of the card goes away. When the user cannot see the window, card and hand stand in the corner of the screen.
//! The engine writes one JSON message per line to stdin; the process ends when stdin closes.
//! For tests: OFFHANDY_VIEW_CAPTURE=1 puts the windows into screenshots, OFFHANDY_VIEW_SCALE=1.5 draws as on a monitor with 150 %.

mod art;
mod hand;
mod job;
mod text;
mod window;

use job::{Job, Outcome, State, Step};
use serde_json::Value;
use std::io::BufRead;
use std::sync::mpsc::{channel, Sender};
use std::time::Instant;
use windows::core::{Owned, Result};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, INFINITE};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
};

/// The jobs in the order in which they began. The engine names a job by its window, or by a text before it has one. The menus and the dialogs of a
/// main window belong to the job of that window: an app has one hand.
type Jobs = Vec<(Value, Job)>;

/// The name of the job that this one belongs to. A menu that has closed is still known.
fn home(jobs: &Jobs, name: &Value) -> Value {
    let Some(window) = name.as_i64() else { return name.clone() };
    let known = jobs.iter().find(|(key, job)| key == name || job.parts.contains(&window));
    known.map_or_else(|| (window::main(window::handle(window)).0 as i64).into(), |(key, _)| key.clone())
}

fn find<'a>(jobs: &'a mut Jobs, name: &Value) -> Option<&'a mut Job> {
    jobs.iter_mut().find(|(key, _)| key == name).map(|(_, job)| job)
}

/// Returns None when it is not a message for this version.
fn receive(jobs: &mut Jobs, message: &Value, now: f64) -> Option<()> {
    let (op, name) = (message["op"].as_str()?, &home(jobs, message.get("job")?));
    if op == "move" {
        // the first steps of a run came before its window was open
        let to = &home(jobs, message.get("to")?);
        let at = jobs.iter().position(|(key, _)| key == name)?;
        let (_, job) = jobs.remove(at);
        match find(jobs, to) {
            Some(there) => {
                there.wake(now);
                job.steps.into_iter().for_each(|step| there.add(step));
            }
            None => jobs.push((to.clone(), job)),
        }
        return Some(());
    }
    if matches!(op, "job" | "step") && find(jobs, name).is_none() {
        jobs.push((name.clone(), Job::new(now)));
    }
    let job = find(jobs, name)?;
    job.listed = message["steps"] == true;
    let words = |key: &str| message[key].as_str().unwrap_or("");
    match op {
        "job" => {
            if let Some(window) = message["window"].as_i64().filter(|&window| window != 0) {
                job.window = window::main(window::handle(window));
                job.parts.retain(|&part| part != window);
                job.parts.push(window);
            }
            job.wake(now);
            job.locate(now);
        }
        "step" => {
            job.wake(now);
            job.begin(Step::new(message["n"].clone(), words("kind"), words("verb"), words("text"), now), now);
        }
        "rest" => job.rest(Outcome::from(words("state")), words("text"), now),
        "rect" => {
            let at = job.steps.iter().rposition(|step| step.n == message["n"])?;
            job.locate(now);
            let numbers: Vec<i32> = message["rect"].as_array()?.iter().map(|v| Some(v.as_f64()? as i32)).collect::<Option<_>>()?;
            job.target(at, numbers.try_into().ok()?, message["scrolled"] == true);
        }
        "end" => {
            let step = job.steps.iter_mut().rfind(|step| step.n == message["n"])?;
            step.state = if message["ok"] == false { State::Bad } else { State::Ok };
            if !words("text").is_empty() {
                step.say(words("verb"), words("text"));
            }
        }
        _ => {}
    }
    Some(())
}

/// Passes on the messages from stdin. The program ends when the sender is gone.
fn read(messages: Sender<Value>, wake: usize) {
    let wake = HANDLE(wake as _);
    for line in std::io::stdin().lock().split(b'\n').map_while(|line| line.ok()) {
        let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue };
        if message["op"] == "quit" {
            break;
        }
        let _ = messages.send(message);
        unsafe { SetEvent(wake) }.ok();
    }
    drop(messages);
    unsafe { SetEvent(wake) }.ok();
}

pub fn main() {
    let _ = show(); // nobody is there to hear of an error
}

fn show() -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.ok();
    window::register();
    let wake = unsafe { Owned::new(CreateEventW(None, false, false, None)?) };
    let (sender, inbox) = channel();
    let event = wake.0 as usize; // a HANDLE cannot go to another thread
    std::thread::spawn(move || read(sender, event));

    let mut art = art::Art::new()?;
    let (mut jobs, clock, mut fine) = (Jobs::new(), Instant::now(), false);
    loop {
        let now = clock.elapsed().as_secs_f64();
        loop {
            match inbox.try_recv() {
                Ok(message) => receive(&mut jobs, &message, now),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => return Ok(()),
            };
        }
        let again = jobs.iter_mut().map(|(_, job)| job.tick(now, &mut art)).fold(f64::INFINITY, f64::min);
        jobs.retain(|(_, job)| job.awake);
        job::put_cards(jobs.iter_mut().map(|(_, job)| job));

        let left = again - clock.elapsed().as_secs_f64();
        if fine != (left < 0.03) {
            // exact timers only while something moves
            fine = !fine;
            unsafe {
                if fine {
                    timeBeginPeriod(1)
                } else {
                    timeEndPeriod(1)
                }
            };
        }
        let timeout = if left.is_infinite() { INFINITE } else { (left * 1000.0).ceil().max(0.0) as u32 };
        unsafe {
            MsgWaitForMultipleObjectsEx(Some(&[*wake]), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}
