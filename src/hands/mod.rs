//! `offhandy hands`: the real screen, mouse and keyboard, for apps that name no controls. The last resort, because it takes them from the user.
//! So it works only when they have allowed it, stops at their first touch, and gives the front window and the cursor back at the end.

pub mod apps;
pub mod controls;
mod guard;
mod input;
mod screen;
mod step;

pub use step::{parse, Step};

use crate::engine::app::desk;
use crate::engine::app::files::{is_explorer, may_open};
use crate::engine::app::verbs::{may_use, shows_files};
use crate::engine::pictures;
use crate::engine::run::{say, Caller};
use crate::engine::tabs::time;
use crate::engine::text::{cut, has, quote};
use crate::engine::win;
use crate::{name, refuse};
use guard::Guard;
use screen::{Rect, Scale, Shot, View};
use std::collections::VecDeque;
use std::panic;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use step::{Place, Press};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::UI::Shell::{SHGetSetSettings, SHELLSTATEA, SSF_DOUBLECLICKINWEBVIEW};
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

pub const HELP: &str = include_str!("help.txt");

/// It never starts while the user has touched the PC in this time.
const QUIET: Duration = Duration::from_secs(3);
/// How long it waits for that.
const PATIENCE: Duration = Duration::from_secs(10);
/// Without a call for this time, the user gets everything back.
const KEEP: Duration = Duration::from_secs(45);
/// The time in which a program shows its first field after its window.
const OPENS: Duration = Duration::from_secs(3);
/// The time in which a program asks its question after a click.
const ASKS: Duration = Duration::from_millis(900);
const BUSY: &str = "FAILED: Claude uses the mouse and the keyboard in another call or another session now; try again when that is done";

/// What stays between two calls. A PC has one mouse, so the engine keeps one of these for all sessions.
pub struct Hands {
    /// The file with which the user allows all this.
    permission: Option<PathBuf>,
    /// The session of the last call, to which the rest belongs.
    session: String,
    /// The sessions that the user has stopped since their last call. They do not know that yet.
    stopped: Vec<String>,
    view: Option<View>,
    /// The front window that Claude knows of: keys go nowhere else.
    front: isize,
    hold: Option<Hold>,
    last: Instant,
    /// When a button of the mouse was pressed last.
    pressed: Instant,
}

/// From the first step that needs them on, Offhandy has the mouse and the keyboard.
struct Hold {
    /// What the user had: their front window and the place of the cursor.
    front: isize,
    cursor: [i32; 2],
    _guard: Guard,
}

/// Not in OFFHANDY_HOME: whoever starts Offhandy can set that, also Claude.
pub fn permission() -> Option<PathBuf> {
    win::profile().map(|home| home.join(format!(".{}", name::NAME)).join("hands"))
}

impl Hands {
    /// Once in the engine, which must never crash with a button of the mouse held down.
    pub fn new() -> Hands {
        let hook = panic::take_hook();
        panic::set_hook(Box::new(move |crash| {
            input::crashed();
            hook(crash);
        }));
        Hands {
            permission: permission(),
            session: String::new(),
            stopped: Vec::new(),
            view: None,
            front: 0,
            hold: None,
            last: Instant::now(),
            pressed: Instant::now(),
        }
    }

    /// Gives the front window and the cursor back, but not when the user has taken them back already.
    fn give_back(&mut self) {
        (self.view, self.front) = (None, 0);
        let Some(hold) = self.hold.take() else { return };
        let theirs = || guard::pause(Duration::ZERO).is_err();
        if theirs() {
            return;
        }
        if win::front() != hold.front && desk::exists(hold.front) && !desk::minimized(hold.front) {
            let _ = apps::to_front(hold.front); // Windows may refuse it, and there is no other way
        }
        if !theirs() {
            unsafe { SetCursorPos(hold.cursor[0], hold.cursor[1]) };
        }
        drop(hold);
        guard::taken(); // a touch in the last moment stops nothing any more
    }
}

/// Ends the hold when no call has come for a while, or when the user has the PC again. The engine calls this once in a second, and with `ends` before it ends itself.
pub fn tidy(hands: &Mutex<Hands>, ends: bool) {
    if let Ok(mut hands) = hands.try_lock() {
        let stopped = hands.hold.is_some() && guard::pause(Duration::ZERO).is_err(); // the next call still hears of it
        if ends || stopped || hands.last.elapsed() > time("CLOSE_AFTER", KEEP) {
            hands.give_back();
        }
    }
}

/// Whether a call works with the screen, or keeps the mouse and the keyboard for the next one.
pub fn works(hands: &Mutex<Hands>) -> bool {
    hands.try_lock().map_or(true, |hands| hands.hold.is_some())
}

/// Does the steps of one call, and tells the caller what comes of them.
pub fn run(hands: &Mutex<Hands>, caller: &Caller, steps: &[Step]) -> Result<(), String> {
    let Ok(mut hands) = hands.try_lock() else { return Err(BUSY.into()) };
    if !hands.permission.as_ref().is_some_and(|file| file.is_file()) {
        hands.give_back();
        return Err(format!(
            "REFUSED: the user has not allowed {} to use the real mouse and keyboard and to see the whole screen. Ask them. They allow it with an empty file that they \
             make themselves, never you: {}",
            name::NAME,
            hands.permission.as_ref().map_or("hands".into(), |file| file.display().to_string())
        ));
    }
    if guard::taken() {
        hands.hold = None;
        let session = hands.session.clone();
        hands.stopped.push(session);
    }
    if hands.session != caller.session {
        if hands.hold.is_some() {
            return Err(BUSY.into());
        }
        (hands.session, hands.view, hands.front) = (caller.session.clone(), None, 0);
    }
    if let Some(at) = hands.stopped.iter().position(|session| *session == caller.session) {
        hands.stopped.remove(at);
        if steps.iter().any(Step::acts) {
            return Err(
                "STOPPED: the user has taken the PC back since the last call, so nothing was done. Ask them before you go on".into()
            );
        }
        say(caller.pipe, "out", "note: the user has taken the PC back since the last call");
    }
    guard::serve(Some(caller.pipe));
    let mut run = Run {
        windows: windows(),
        told: None,
        shot: None,
        hands: &mut hands,
        hosts: refuse::hosts(caller.pid()),
        clicked: None,
        ready: 0,
        effect: Effect::Nothing,
        from: None,
        caller,
    };
    let all = steps.len();
    let mut result = steps.iter().enumerate().try_for_each(|(n, step)| {
        run.step(step).map_err(|why| {
            let why = if why.starts_with("REFUSED") || why.starts_with("STOPPED") { why } else { format!("FAILED: {why}") };
            if n > 0 {
                format!("{why} (step {} of {all}; the {n} before it are done)", n + 1)
            } else {
                why
            }
        })
    });
    let stopped = |result: &Result<(), String>| result.as_ref().is_err_and(|why| why.starts_with("STOPPED"));
    let ended = result.is_ok() && steps.last() == Some(&Step::Done); // the window in front is the user's now
    if !stopped(&result) && !ended {
        let told = run.tell_changes().map_err(|why| format!("{why} (all steps are done)"));
        result = result.and(told);
    }
    hands.last = Instant::now();
    guard::serve(None);
    if result.as_ref().is_err_and(|why| why.starts_with(guard::GONE)) {
        hands.give_back();
    } else if stopped(&result) {
        guard::taken(); // Claude knows it now
        hands.hold = None;
    }
    result
}

/// The letters that can move the keyboard to another field.
const MOVES: [char; 2] = ['\n', '\t'];

type Windows = Vec<(isize, String)>;

/// The windows on the screen with their names.
fn windows() -> Windows {
    screen::windows().into_iter().map(|w| (w, screen::called(w))).collect()
}

/// A line for each window that is in the first list only.
fn only_in(these: &Windows, others: &Windows, what: &str) -> Vec<String> {
    these.iter().filter(|(w, _)| !others.iter().any(|(other, _)| other == w)).map(|(_, called)| format!("{what}: {called}")).collect()
}

fn program_of(window: isize) -> (isize, u32) {
    (desk::owner(window), desk::app_pid(window)) // not that of the frame, which all apps of the Store share
}

/// Whether the user has chosen in Explorer that a single click opens a file.
fn one_click_opens() -> bool {
    let mut state: SHELLSTATEA = unsafe { std::mem::zeroed() };
    unsafe { SHGetSetSettings(&mut state, SSF_DOUBLECLICKINWEBVIEW, 0) };
    state._bitfield1 & 0x20 == 0
}

/// Fails when another window has come to the front since the look at what has the keyboard.
fn still(front: isize) -> Result<(), String> {
    let now = win::front();
    if now == front {
        Ok(())
    } else {
        Err(format!("{} has just come to the front, so nothing more was sent", screen::called(now)))
    }
}

/// Fails when another window has come over the place that a step aims at.
fn still_there(window: isize, at: [i32; 2], what: &str) -> Result<(), String> {
    if screen::window_at(at)? == window {
        Ok(())
    } else {
        Err(format!("another window has just come over {what}, so nothing was sent; --look again"))
    }
}

/// What the last action can still do, as long as nobody has waited for it.
#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Nothing,
    /// New letters in a field, or another place in it.
    Letters,
    /// Another window, another field, another page.
    Any,
}

struct Run<'a> {
    hands: &'a mut Hands,
    /// The programs in which Claude runs.
    hosts: Vec<u32>,
    /// The windows before the first step, or at the last report about them.
    windows: Windows,
    /// The front window that this run has named last.
    told: Option<isize>,
    /// The screen before the first action since then.
    shot: Option<Shot>,
    /// The window, the place and the time of the last click, until its effect on the keyboard is known.
    clicked: Option<(isize, [i32; 2], Instant)>,
    /// The window that has had its time to open.
    ready: isize,
    effect: Effect,
    /// The program from which the last steps can have brought another window to the front, as its main window and its process.
    from: Option<(isize, u32)>,
    caller: &'a Caller<'a>,
}

impl Run<'_> {
    fn step(&mut self, step: &Step) -> Result<(), String> {
        if *step != Step::Done && !apps::reachable() {
            return Err("REFUSED: the PC is locked, or Windows asks for a permission; only the user can go on there".into());
        }
        if step.acts() {
            self.take()?;
            let place = match step {
                Step::Mouse(_, Place::At(..)) | Step::Drag(Place::At(..), _) | Step::Scroll(Place::At(..), _) => self.hands.view.as_ref(),
                _ => None,
            };
            let screen = place.map_or_else(|| self.screen_in_front(), |view| view.scale.screen);
            if self.shot.as_ref().is_none_or(|shot| shot.part != screen) {
                self.shot = Some(Shot::new(screen)?);
            }
        }
        match step {
            Step::Look(screen) => self.look(*screen),
            Step::List(text) => {
                let shot = self.settled(self.screen_in_front(), &|| false)?;
                self.hands.view = Some(View::new(shot));
                self.tell_front();
                let list = controls::list(self.view()?.scale, text, &self.hosts)?;
                self.say(&list);
                Ok(())
            }
            Step::Mouse(press, place) => {
                let (window, at, what) = self.aim(place, *press)?;
                self.effect = Effect::Any;
                let done = match press {
                    Press::None => input::point(at).map(|()| "the mouse is on"),
                    Press::Left => input::click(at, false, 1).map(|()| "clicked"),
                    Press::Double => input::click(at, false, 2).map(|()| "double-clicked"),
                    Press::Right => input::click(at, true, 1).map(|()| "right-clicked"),
                }?;
                if *press != Press::None {
                    self.hands.pressed = Instant::now();
                    (self.clicked, self.from) = (Some((window, at, Instant::now())), Some(program_of(window)));
                }
                self.say(&format!("{done} {what}"));
                Ok(())
            }
            Step::Drag(from, to) => {
                // a program opens what is dropped on it
                let ((target, to, there), (window, from, what)) = (self.aim(to, Press::Double)?, self.aim(from, Press::Left)?);
                still_there(target, to, &there)?;
                (self.effect, self.from) = (Effect::Any, Some(program_of(window)));
                input::drag(from, to)?;
                self.hands.pressed = Instant::now();
                self.say(&format!("dragged {what} to {there}"));
                Ok(())
            }
            Step::Scroll(place, notches) => {
                let (_, at, what) = self.aim(place, Press::None)?;
                self.effect = Effect::Any;
                input::scroll(at, *notches)?;
                self.say(&format!("turned the wheel over {what}"));
                Ok(())
            }
            Step::Type(text) => self.type_text(text),
            Step::Key(chords) => self.keys(chords),
            Step::Wait(texts, limit) => self.wait(texts, *limit),
            Step::App(name) => {
                (self.effect, self.clicked) = (Effect::Any, None); // also in front it can have opened just now
                let window = apps::open(name, &self.hosts)?;
                self.tell_front();
                if desk::owner(self.hands.front) != desk::owner(window) && desk::exists(window) {
                    return Err(format!(
                        "{} has come to the front in place of {}",
                        screen::called(self.hands.front),
                        screen::called(window)
                    ));
                }
                self.from = Some(program_of(self.hands.front)); // its first picture can give way to its real window
                Ok(())
            }
            Step::Done => {
                self.tell_changes()?;
                self.hands.give_back();
                self.windows = windows();
                self.say("the user has the mouse, the keyboard and their front window again");
                Ok(())
            }
        }
    }

    fn say(&self, line: &str) {
        say(self.caller.pipe, "out", line);
    }

    /// Names the window in front. From then on Claude knows it, and keys may go there.
    fn tell_front(&mut self) {
        self.hands.front = win::front();
        if self.told != Some(self.hands.front) {
            self.told = Some(self.hands.front);
            self.say(&format!("in front: {}", screen::called(self.hands.front)));
        }
    }

    /// Takes the mouse and the keyboard, unless this session has them already.
    fn take(&mut self) -> Result<(), String> {
        guard::pause(Duration::ZERO)?;
        if self.hands.hold.is_some() {
            return Ok(());
        }
        let start = Instant::now();
        while !input::untouched(QUIET) || input::held().is_some() {
            if start.elapsed() > PATIENCE {
                return Err(match input::held() {
                    Some(name) => format!(
                        "{name} is held down, so nothing was done. The user may be holding it. If nobody does, a program has left it down: ask the user to press it once"
                    ),
                    None => format!(
                        "the user is using the PC, so nothing was done; try again when they have left it alone for {} s",
                        QUIET.as_secs()
                    ),
                });
            }
            guard::pause(Duration::from_millis(50))?;
        }
        let (front, cursor) = (win::front(), screen::cursor());
        let hold = Hold { front, cursor, _guard: Guard::start()? };
        if !input::untouched(QUIET) {
            drop(hold); // they came before the guard was ready
            guard::taken();
            return Err("the user has just touched the PC, so nothing was done; try again later".into());
        }
        self.hands.hold = Some(hold);
        Ok(())
    }

    // ---------------------------------------------------------------- seeing

    /// The screen on which most of the window in front is.
    fn screen_in_front(&self) -> Rect {
        screen::of(win::front())
    }

    /// A picture of this screen that shows what the last action has done. `enough` ends the wait for that.
    fn settled(&mut self, screen: Rect, enough: &dyn Fn() -> bool) -> Result<Shot, String> {
        match std::mem::replace(&mut self.effect, Effect::Nothing) {
            Effect::Nothing => Shot::new(screen),
            effect => screen::settled(screen, self.shot.as_ref().filter(|shot| shot.part == screen), effect == Effect::Letters, enough),
        }
    }

    /// Waits for what the last action can open: it can lie at the next place, have the next name, or get the next key. A field that has the
    /// keyboard after a click on it is enough.
    fn calm(&mut self) -> Result<(), String> {
        if self.effect == Effect::Any {
            let clicked = self.clicked;
            let in_field =
                || clicked.is_some_and(|(window, at, _)| desk::owner(win::front()) == desk::owner(window) && controls::field_at(at));
            self.settled(self.screen_in_front(), &in_field)?;
        }
        Ok(())
    }

    /// Waits for a question that a button asks only after some work: a key before that would press the button once more.
    fn asked(&mut self) -> Result<(), String> {
        let Some((window, at, when)) = self.clicked.take() else { return Ok(()) };
        let front = win::front();
        // a menu is gone after the click
        if (front == window || !screen::windows().contains(&window)) && !controls::field_at(at) {
            while win::front() == front && when.elapsed() < ASKS {
                guard::pause(Duration::from_millis(15))?;
            }
        }
        Ok(())
    }

    /// Waits for the first field of a window that these steps have opened: keys before that are lost. Some programs never have one.
    fn ready(&mut self) -> Result<(), String> {
        let (front, start) = (win::front(), Instant::now());
        let empty = || controls::keyboard().map_or_else(|why| !why.starts_with("REFUSED"), |c| c.kind == "Window");
        if self.ready != front && !self.windows.iter().any(|(w, _)| *w == front) {
            while win::front() == front && empty() && start.elapsed() < OPENS {
                guard::pause(Duration::from_millis(20))?;
            }
        }
        self.ready = front;
        Ok(())
    }

    fn view(&self) -> Result<&View, String> {
        self.hands.view.as_ref().ok_or_else(|| format!("a place needs a --look or --list first, not longer than {} s ago", KEEP.as_secs()))
    }

    fn look(&mut self, number: Option<usize>) -> Result<(), String> {
        let (all, front) = (screen::all(), self.screen_in_front());
        let at = number.map_or_else(|| all.iter().position(|screen| screen.rect == front).unwrap_or(0), |n| n - 1);
        let Some(screen) = all.get(at) else { return Err(format!("there is no screen {}; the PC has {}", at + 1, all.len())) };
        let secret = || {
            if screen::shows_all() {
                desk::windows(&[]).into_iter().find(|w| refuse::holds_passwords(*w))
            // also a minimized one
            } else {
                screen::windows().into_iter().find(|w| refuse::holds_passwords(*w) && screen::in_sight(*w, screen))
            }
        };
        // before and after the picture: one can close right after it, and the step before can open one while the picture waits for that
        let before = secret();
        let view = View::new(self.settled(screen.rect, &|| false)?);
        if let Some(window) = before.or_else(secret) {
            return Err(format!(
                "REFUSED: a picture would show {}, which holds the passwords of the user. Ask them to {}",
                screen::called(window),
                if screen::shows_all() { "close it" } else { "minimize it" }
            ));
        }
        let file = pictures::file("jpg").map_err(|e| format!("the picture is not saved: {e}"))?;
        let size = view.scale.size;
        view.shot.save(&file, size)?;
        self.hands.view = Some(view);
        self.shot = None; // Claude sees it now
        self.say(&format!("picture of screen {} of {}: {} ({} x {})", at + 1, all.len(), self.caller.picture(&file), size[0], size[1]));
        self.tell_front();
        Ok(())
    }

    /// Waits for the first of the texts in the names and values of the window in front, or in the titles of all windows.
    fn wait(&mut self, texts: &str, limit: Duration) -> Result<(), String> {
        let wanted: Vec<&str> = texts.split('|').map(str::trim).filter(|text| !text.trim_start_matches('!').is_empty()).collect();
        let start = Instant::now();
        loop {
            let look = Instant::now();
            let names = controls::names(&self.hosts)?;
            let seen = |text: &&str| {
                let mut found = names.iter().filter(|(_, name)| has(text.trim_start_matches('!'), name));
                // the title of a terminal can be the command that waits here
                found.find(|(window, _)| refuse::window(*window, &self.hosts).is_none()).map(|(_, name)| name)
            };
            if let Some(name) = wanted.iter().filter(|text| text.starts_with('!')).find_map(seen) {
                return Err(format!("the screen shows \"{}\"", cut(name, 200)));
            }
            if let Some(name) = wanted.iter().filter(|text| !text.starts_with('!')).find_map(seen) {
                let line = format!("the screen shows \"{}\"", cut(name, 200));
                self.say(&line);
                return Ok(());
            }
            if start.elapsed() > limit {
                return Err(format!("none of these texts came in {} s; --look shows the screen", limit.as_secs_f32()));
            }
            guard::pause(look.elapsed().max(Duration::from_millis(50)))?;
        }
    }

    /// Says what the steps have changed on the screen, so that Claude knows whether to look.
    fn tell_changes(&mut self) -> Result<(), String> {
        let after = self.shot.as_ref().map(|before| before.part).map(|screen| self.settled(screen, &|| false)).transpose()?;
        let now = windows();
        only_in(&now, &self.windows, "new").iter().for_each(|line| self.say(line));
        only_in(&self.windows, &now, "closed").iter().for_each(|line| self.say(line));
        self.windows = now;
        let picture = self.shot.take().zip(after).map(|(before, after)| before.difference(&after, 0));
        if picture.is_some() || win::front() != self.hands.front {
            self.tell_front();
        }
        match picture {
            Some(Some([left, top, right, bottom])) => {
                let place = |at| self.hands.view.as_ref()?.scale.in_picture(at);
                let part = place([left, top]).zip(place([right - 1, bottom - 1]));
                let part = part.map_or(String::new(), |([a, b], [c, d])| format!(" between {a},{b} and {c},{d}"));
                self.say(&format!("the picture has changed{part}"));
            }
            Some(None) => self.say("nothing in the picture has changed"),
            None => {}
        }
        Ok(())
    }

    // ---------------------------------------------------------------- doing

    /// The window, the pixel and the name of a place, right before something is sent there.
    fn aim(&mut self, place: &Place, press: Press) -> Result<(isize, [i32; 2], String), String> {
        let (window, at, what) = match place {
            Place::At(x, y) => {
                let at = self.view()?.scale.on_screen([*x, *y])?;
                if screen::cursor() != at {
                    // one more click at the same place needs no wait
                    self.calm()?;
                }
                apps::allowed(screen::window_at(at)?, &self.hosts)?; // no picture knows a notification again
                let window = self.view()?.window_at(at)?;
                (window, at, format!("{x},{y} in {}", screen::called(window)))
            }
            Place::Name(name) => {
                self.calm()?;
                let (control, at) = controls::find(Scale::new(self.screen_in_front()), name, &self.hosts)?;
                (control.window, at, format!("{} \"{}\"", control.kind, cut(&control.name, 90)))
            }
        };
        apps::allowed(window, &self.hosts)?;
        self.part_allowed(window, screen::part_at(at))?;
        if press != Press::None {
            self.no_suggestion(window)?;
        }
        if matches!(press, Press::Left | Press::Double) {
            self.may_click(window, at, press == Press::Double)?;
        }
        // the last check: the ones before it take their time
        still_there(window, at, &what)?;
        Ok((window, at, what))
    }

    /// Fails for a click into the list below the address bar of Explorer, a window of its own: it opens a program as Enter does.
    fn no_suggestion(&self, window: isize) -> Result<(), String> {
        let front = win::front();
        if window == front || win::process_of(window) != win::process_of(front) || is_explorer(window) || desk::is_chromium(window) {
            return Ok(());
        }
        controls::keyboard().map_or(Ok(()), |c| refuse::address_bar(&c, "a suggestion").map_or(Ok(()), Err))
    }

    /// Fails for a click that runs a file of Explorer, or takes an entry of a menu that only the user may take.
    fn may_click(&self, window: isize, at: [i32; 2], double: bool) -> Result<(), String> {
        let c = controls::at(at, window);
        // a menu of Explorer is a window of its own
        if c.is_none() && shows_files(window) {
            return Err("Windows does not tell what is at this place, so nothing was sent; try again".into());
        }
        if let Some(c) = c.as_ref().filter(|_| is_explorer(window)) {
            if double || one_click_opens() {
                may_open(c, false).map_err(apps::why)?;
            } else {
                // two clicks are no double click
                let time = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
                guard::pause(time.saturating_sub(self.hands.pressed.elapsed()))?;
            }
        }
        c.map_or(Ok(()), |c| may_use(vec![win::front()], &c).map_err(apps::why))
    }

    /// The window that gets the keys now. Fails when Claude does not know of it, as of a chat that has just come to the front.
    fn front(&self) -> Result<isize, String> {
        let front = win::front();
        let same = |(main, process)| desk::owner(front) == main || desk::app_pid(front) == process;
        if front != self.hands.front && !self.from.is_some_and(same) {
            return Err(format!(
                "{} is in front now, and you have not seen that, so no key was sent; --look first, or --app NAME",
                screen::called(front)
            ));
        }
        apps::allowed(front, &self.hosts)?;
        self.part_allowed(front, input::focus()).map(|()| front)
    }

    /// Fails when the part of a window that gets the input is for the user only. It can belong to another program, as a terminal in an editor.
    fn part_allowed(&self, window: isize, part: isize) -> Result<(), String> {
        if win::process_of(part) == win::process_of(window) {
            Ok(())
        } else {
            apps::allowed(part, &self.hosts)
        }
    }

    fn keys(&mut self, chords: &[input::Chord]) -> Result<(), String> {
        let mut pressed = 0;
        let result = self.press(chords, &mut pressed);
        result.map_err(|why| if pressed > 0 { format!("{why}. {pressed} of {} keys were pressed before that", chords.len()) } else { why })
    }

    fn press(&mut self, chords: &[input::Chord], pressed: &mut usize) -> Result<(), String> {
        for (n, chord) in chords.iter().enumerate() {
            if chord.enters() && self.effect == Effect::Letters && is_explorer(win::front()) {
                self.effect = Effect::Any; // a busy Explorer goes to the next file later, and Enter opens that one
            }
            if n == 0 || !chord.leaves() {
                self.calm()?; // the key before can have moved the keyboard, also to a password
                self.asked()?;
                self.ready()?;
            }
            let front = self.front()?;
            let mut in_text = false;
            if !chord.leaves() {
                let c = controls::keyboard()?;
                in_text = c.can_type();
                let writes = chord.writes();
                if chord.enters() {
                    may_open(&c, true).map_err(apps::why)?;
                }
                if chord.enters() || writes.as_deref() == Some(" ") {
                    may_use(vec![front], &c).map_err(apps::why)?;
                } else if writes.is_some() && c.kind.starts_with("Menu") && shows_files(front) {
                    let instead = "use the arrow keys and enter, or --click NAME";
                    return Err(format!("REFUSED: a letter takes an entry of this menu unseen, so it was not pressed; {instead}"));
                }
                if let Some(text) = if chord.enters() { Some(c.state()) } else { writes } {
                    refuse::address_bar(&c, &text).map_or(Ok(()), Err)?;
                }
            }
            still(front)?;
            if chord.stays(in_text) {
                self.effect = if self.effect == Effect::Any { Effect::Any } else { Effect::Letters };
            } else {
                (self.effect, self.from) = (Effect::Any, Some(program_of(front)));
            }
            input::press(chord)?;
            *pressed += 1;
        }
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<(), String> {
        let (mut typed, all) = (0, text.chars().count());
        self.type_checked(text, &mut typed).map_err(|why| {
            if typed == 0 {
                return why;
            }
            let last: String = text.chars().take(typed).skip(typed.saturating_sub(30)).collect();
            format!("{why}. {typed} of {all} letters were typed before that, the last ones are {}", quote(&last, 30))
        })
    }

    fn type_checked(&mut self, text: &str, typed: &mut usize) -> Result<(), String> {
        self.calm()?;
        self.asked()?;
        self.ready()?;
        let front = self.front()?;
        // the Enter at the end can send the text, so it comes only when the text has arrived
        let (body, end) = text.split_at(text.trim_end_matches(MOVES).len());
        let shown = match self.type_parts(body, front, typed)? {
            Some((field, text, moved)) => {
                let shown = controls::shown(&field.control, &text)?;
                if moved {
                    format!("the field passed the keyboard on by itself, and the rest is in the next one: {shown}")
                } else {
                    shown
                }
            }
            None => "the field is not checked".into(),
        };
        if !end.is_empty() {
            self.type_parts(end, front, typed)?;
            (self.effect, self.from) = (Effect::Any, Some(program_of(front)));
        }
        self.say(&format!("typed {} letters: {shown}", text.chars().count()));
        Ok(())
    }

    /// Returns the last field, the letters that went into it, and whether a field has passed the keyboard on without a Tab.
    fn type_parts(&mut self, text: &str, front: isize, typed: &mut usize) -> Result<Option<(controls::Field, String, bool)>, String> {
        let mut stays = String::new(); // the Tab and the Enter that do not move the keyboard to another field here
        let (mut field, mut here, mut moved, mut focus): (Option<controls::Field>, String, _, _) = (None, String::new(), false, 0);
        let mut parts = VecDeque::from(input::parts(text));
        while let Some(part) = parts.pop_front() {
            let checked = match field.take().filter(|field| field.keeps_it()) {
                Some(field) => field,
                None => {
                    moved |= !here.is_empty() && !here.ends_with(MOVES);
                    (stays, here) = (String::new(), String::new());
                    focus = input::focus(); // before the check: when the keyboard moves on after it, no letter goes there
                    self.part_allowed(front, focus)?;
                    let c = controls::field()?;
                    if is_explorer(front) && !c.can_type() {
                        return Err(format!(
                            "{} has the keyboard, and that is no field for a text, so nothing was typed; use --key",
                            c.line(90)
                        ));
                    }
                    let rest: String = [&part].into_iter().chain(&parts).map(String::as_str).collect();
                    // an Enter sends what stands there
                    let text = if rest.trim_end_matches(MOVES).is_empty() { c.state() } else { rest };
                    refuse::address_bar(&c, &text).map_or(Ok(()), Err)?;
                    controls::Field::new(&c)
                }
            };
            self.effect = Effect::Letters;
            let before = *typed;
            input::text(&part, [front, focus], typed, &|| checked.keeps_it())?;
            here.extend(part.chars().take(*typed - before));
            let rest: String = part.chars().skip(*typed - before).collect();
            if !rest.is_empty() {
                parts.push_front(rest); // the keyboard is in another field now
                continue;
            }
            let start = Instant::now();
            // the next letters go to another field, or nowhere when that one is for the user
            while !parts.is_empty()
                && part.ends_with(|c| MOVES.contains(&c) && !stays.contains(c))
                && controls::id(&controls::keyboard()?) == checked.id
            {
                if start.elapsed() > Duration::from_millis(100) {
                    stays.extend(part.chars().last());
                }
                guard::pause(Duration::from_millis(5))?;
            }
            field = Some(checked);
        }
        Ok(field.map(|field| (field, here, moved)))
    }
}
