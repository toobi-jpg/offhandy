//! Events for the mouse and the keyboard, as Windows gets them from real ones.

use super::screen::{desktop, shows_all, Rect};
use super::{guard, still};
use crate::engine::app::desk;
use crate::engine::win;
use crate::name;
use std::mem::{self, size_of};
use std::ptr;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetGUIThreadInfo, GetSystemMetrics, GetWindowThreadProcessId, SendMessageTimeoutW, GUITHREADINFO, SMTO_ABORTIFHUNG, SM_SWAPBUTTON,
    WHEEL_DELTA, WM_GETTEXTLENGTH,
};

/// Stands in every event of Offhandy, so that the guard knows it from those of the user.
pub const MARK: usize = 0x0ff_4a4d;

/// The time that Windows has noted for the last event of Offhandy. None as soon as the user has touched the PC.
static LAST: Mutex<Option<u32>> = Mutex::new(None);

/// When Windows has got the last event from anybody, in the milliseconds since its start.
fn last_input() -> u32 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut last) };
    last.dwTime
}

/// Sends the events in one piece: nothing comes between them, also not a touch of the user.
fn send(events: &[INPUT]) -> Result<(), String> {
    guard::pause(Duration::ZERO)?;
    send_always(events)
}

/// The same after the user has taken the PC back, to release what is held.
fn send_always(events: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32) };
    let mut last = LAST.lock().unwrap(); // a touch in this moment waits for it, and counts after it
    *last = guard::pause(Duration::ZERO).ok().map(|()| last_input());
    if sent as usize == events.len() {
        Ok(())
    } else {
        Err("Windows takes no input from programs now".into())
    }
}

/// What lets go of the button or the keys that are down now.
static HELD: Mutex<Vec<INPUT>> = Mutex::new(Vec::new());

/// Holds a button or keys during the work, and lets go of them whatever comes of it.
fn holding(down: &[INPUT], up: &[INPUT], work: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    guard::pause(Duration::ZERO)?;
    *HELD.lock().unwrap() = up.to_vec();
    let result = send_always(down).and_then(|()| {
        assert!(name::test_var("CRASH").is_none(), "a test wants this");
        work()
    });
    let released = send_always(up); // the user can have taken the mouse, and then it stays with them
    HELD.lock().unwrap().clear();
    result.and(released)
}

/// Lets go of all in a crash: the program ends without cleaning up, and the button would stay down for the user.
pub fn crashed() {
    if let Ok(up) = HELD.try_lock() {
        unsafe { SendInput(up.len() as u32, up.as_ptr(), size_of::<INPUT>() as i32) };
    }
}

/// From now on the last touch counts as one of the user.
pub fn theirs() {
    *LAST.lock().unwrap() = None;
}

/// Whether the user has left the mouse and the keyboard alone for this time. Windows counts the events of Offhandy too: when the last one was
/// its own, no user came after it.
pub fn untouched(time: Duration) -> bool {
    let (own, last) = (*LAST.lock().unwrap(), last_input());
    own == Some(last) || win::ago(last) >= time
}

// ---------------------------------------------------------------- mouse

/// A pixel in the units of SendInput, where the whole desktop is 65536 wide. Rounded up, because Windows rounds down.
fn unit(at: i32, start: i32, end: i32) -> i32 {
    let size = i64::from(end - start).max(1);
    ((i64::from(at - start) * 65536 + size - 1) / size) as i32
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32, [x, y]: [i32; 2], desktop: Rect) -> INPUT {
    let place = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    let (dx, dy) = (unit(x, desktop[0], desktop[2]), unit(y, desktop[1], desktop[3]));
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: place | flags, time: 0, dwExtraInfo: MARK } },
    }
}

/// Down and up of the button that the user has chosen as the left or the right one.
fn button(right: bool) -> [MOUSE_EVENT_FLAGS; 2] {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if right != swapped {
        [MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]
    } else {
        [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP]
    }
}

pub fn point(at: [i32; 2]) -> Result<(), String> {
    send(&[mouse(0, 0, at, desktop())])
}

pub fn click(at: [i32; 2], right: bool, times: usize) -> Result<(), String> {
    let (all, [down, up]) = (desktop(), button(right));
    let mut events = vec![mouse(0, 0, at, all)];
    for _ in 0..times {
        events.extend([mouse(down, 0, at, all), mouse(up, 0, at, all)]);
    }
    send(&events)
}

/// Moves with the button down as a hand does, because programs take a jump for no drag.
pub fn drag(from: [i32; 2], to: [i32; 2]) -> Result<(), String> {
    const MOVES: i32 = 20;
    let (all, [down, up]) = (desktop(), button(false));
    holding(&[mouse(0, 0, from, all), mouse(down, 0, from, all)], &[here(up)], || {
        let moved = (1..=MOVES + 3).try_for_each(|n| {
            // the last ones stand still, for a target that wants to see the mouse first
            guard::pause(Duration::from_millis(10))?;
            let at = [0, 1].map(|i| from[i] + (to[i] - from[i]) * n.min(MOVES) / MOVES);
            send(&[mouse(0, 0, at, all)])
        });
        // The release would drop a file halfway, and Esc cancels that. Without a file or the like it could close a window. With the Ctrl or
        // Alt of the user Windows takes it for itself: the Start menu opens, or another window comes to the front.
        moved.map_err(|why| {
            let layout = layout();
            thread::sleep(Duration::from_millis(10)); // the key that stopped it counts as down only after the hook
            let with_other = [VK_CONTROL, VK_MENU].iter().any(|key| unsafe { GetAsyncKeyState((*key).into()) } < 0);
            if carries() && !with_other && send_always(&[key(VK_ESCAPE, false, layout), key(VK_ESCAPE, true, layout)]).is_ok() {
                format!("{why}. The drag was cancelled on its way")
            } else {
                format!("{why}. The mouse button was let go on the way, so what was dragged can be at a wrong place")
            }
        })
    })
}

/// Whether something is dragged that other windows can take, as a file: a hidden window of Windows has the mouse then.
fn carries() -> bool {
    desk::class(threads().hwndCapture as isize) == "CLIPBRDWNDCLASS"
}

pub fn scroll(at: [i32; 2], notches: i32) -> Result<(), String> {
    let all = desktop();
    let turn = mouse(MOUSEEVENTF_WHEEL, -notches.signum() * WHEEL_DELTA as i32, at, all);
    send(&[mouse(0, 0, at, all)])?;
    (0..notches.unsigned_abs()).try_for_each(|_| {
        send(&[turn])?;
        guard::pause(Duration::from_millis(10)) // Windows joins notches that wait in a queue, and can lose one of them
    })
}

/// An event of the mouse where it is.
fn here(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: MARK } },
    }
}

/// An empty event. Windows lets only the program with the last input bring a window to the front, and by this Offhandy is that program.
pub fn nudge() -> Result<(), String> {
    send(&[here(0)])
}

// ---------------------------------------------------------------- keyboard

/// The letters between two looks at the field that gets them.
const PART: usize = 16;

const KEYS: [(&str, VIRTUAL_KEY); 28] = [
    ("ctrl", VK_CONTROL),
    ("control", VK_CONTROL),
    ("shift", VK_SHIFT),
    ("alt", VK_MENU),
    ("win", VK_LWIN),
    ("enter", VK_RETURN),
    ("return", VK_RETURN),
    ("tab", VK_TAB),
    ("esc", VK_ESCAPE),
    ("escape", VK_ESCAPE),
    ("space", VK_SPACE),
    ("backspace", VK_BACK),
    ("delete", VK_DELETE),
    ("del", VK_DELETE),
    ("insert", VK_INSERT),
    ("up", VK_UP),
    ("down", VK_DOWN),
    ("left", VK_LEFT),
    ("right", VK_RIGHT),
    ("home", VK_HOME),
    ("end", VK_END),
    ("pageup", VK_PRIOR),
    ("pagedown", VK_NEXT),
    ("menu", VK_APPS),
    ("pause", VK_PAUSE),
    ("capslock", VK_CAPITAL),
    ("numlock", VK_NUMLOCK),
    ("scrolllock", VK_SCROLL),
];

/// The keys that a keyboard sends with the extended bit. Without it Windows takes them for those of the number pad.
const EXTENDED: [VIRTUAL_KEY; 13] =
    [VK_INSERT, VK_DELETE, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_LWIN, VK_APPS, VK_NUMLOCK];

/// Where the signs of a US keyboard are, without and with Shift.
const US: [(VIRTUAL_KEY, &str); 21] = [
    (VK_1, "1!"),
    (VK_2, "2@"),
    (VK_3, "3#"),
    (VK_4, "4$"),
    (VK_5, "5%"),
    (VK_6, "6^"),
    (VK_7, "7&"),
    (VK_8, "8*"),
    (VK_9, "9("),
    (VK_0, "0)"),
    (VK_OEM_MINUS, "-_"),
    (VK_OEM_PLUS, "=+"),
    (VK_OEM_4, "[{"),
    (VK_OEM_6, "]}"),
    (VK_OEM_5, "\\|"),
    (VK_OEM_1, ";:"),
    (VK_OEM_7, "'\""),
    (VK_OEM_3, "`~"),
    (VK_OEM_COMMA, ",<"),
    (VK_OEM_PERIOD, ".>"),
    (VK_OEM_2, "/?"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Named(VIRTUAL_KEY),
    Sign(char),
}

/// Keys that are pressed together: all but the last one are held.
#[derive(Clone, Debug, PartialEq)]
pub struct Chord(Vec<Key>);

impl Chord {
    /// Whether it only changes the field or the list that has the keyboard, so that nothing else can open or get the keyboard. Outside of a field
    /// for text, Delete can ask a question.
    pub fn stays(&self, in_text: bool) -> bool {
        const MOVES: [VIRTUAL_KEY; 8] = [VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT];
        let held = |key| self.0.contains(&Key::Named(key));
        let only = |key: &VIRTUAL_KEY| MOVES.contains(key) || in_text && [VK_BACK, VK_DELETE].contains(key);
        !held(VK_MENU) && !held(VK_LWIN) && matches!(self.0.last(), Some(Key::Named(key)) if only(key))
            || self.0 == [Key::Named(VK_CONTROL), Key::Sign('a')]
    }

    /// Whether it opens or sends what stands in a field.
    pub fn enters(&self) -> bool {
        matches!(self.0.last(), Some(Key::Named(VK_RETURN)))
    }

    /// The sign that it writes into a field, or that stands for what it puts there.
    pub fn writes(&self) -> Option<String> {
        let (last, held) = self.0.split_last()?;
        let [ctrl, alt, shift, win] = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].map(|key| held.contains(&Key::Named(key)));
        match last {
            Key::Sign(sign) if !win && (ctrl == alt || ctrl && "vyz".contains(*sign)) => Some(sign.to_string()),
            Key::Named(VK_SPACE) if ctrl == alt => Some(" ".into()),
            Key::Named(VK_INSERT) if shift => Some("insert".into()),
            _ => None,
        }
    }

    /// Whether it only goes away from a field.
    pub fn leaves(&self) -> bool {
        matches!(self.0.last(), Some(Key::Named(VK_TAB | VK_ESCAPE)))
    }
}

/// "ctrl+s" or several in a row: "down down enter".
pub fn chords(text: &str) -> Result<Vec<Chord>, String> {
    text.split_whitespace().map(chord).collect()
}

fn chord(text: &str) -> Result<Chord, String> {
    let (held, last) = match text.strip_suffix('+') {
        Some("") => (None, "+"),
        Some(held) => (Some(held.strip_suffix('+').ok_or_else(|| format!("\"{text}\": there is no key after the +"))?), "+"), // "ctrl++"
        None => text.rsplit_once('+').map_or((None, text), |(held, last)| (Some(held), last)),
    };
    let keys: Vec<Key> = held.iter().flat_map(|held| held.split('+')).chain([last]).map(key_named).collect::<Result<_, _>>()?;
    let (last, held) = keys.split_last().ok_or("no key")?;
    if held.iter().any(|key| !matches!(key, Key::Named(VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN))) {
        return Err(format!(
            "\"{text}\": only ctrl, shift, alt and win can be held; write other keys one after the other, as \"down down enter\""
        ));
    }
    if *last == Key::Named(VK_DELETE) && [VK_CONTROL, VK_MENU].iter().all(|key| held.contains(&Key::Named(*key))) {
        return Err("Windows takes Ctrl+Alt+Del only from a real keyboard".into());
    }
    if *last == Key::Sign('l') && held.contains(&Key::Named(VK_LWIN)) {
        return Err("Win+L locks the PC, and only the user can open it again".into());
    }
    if matches!(last, Key::Sign('v' | '.' | ';')) && held.contains(&Key::Named(VK_LWIN)) {
        return Err(format!("\"{text}\" shows what the user has copied before, and that is not for you; --type writes any sign"));
    }
    Ok(Chord(keys))
}

fn key_named(name: &str) -> Result<Key, String> {
    let small = name.to_lowercase();
    let mut letters = small.chars();
    if let (Some(sign), None) = (letters.next(), letters.next()) {
        return Ok(Key::Sign(sign));
    }
    let function = small.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)).map(|n: u16| VK_F1 + n - 1);
    let named = function.or_else(|| KEYS.iter().find(|(key, _)| *key == small).map(|(_, key)| *key));
    named.map(Key::Named).ok_or_else(|| {
        let names: Vec<&str> = KEYS.iter().map(|(name, _)| *name).collect();
        format!("there is no key \"{name}\", only letters, digits, signs, f1 to f24, {}", names.join(", "))
    })
}

/// The key of a sign on this keyboard, and whether Shift, Ctrl and Alt must be held for it. `alone` stands for a sign without other keys.
fn key_of(sign: char, alone: bool, layout: HKL) -> Option<(VIRTUAL_KEY, [bool; 3])> {
    let on = |sign: char| {
        let mut units = [0; 2];
        let found = if sign.encode_utf16(&mut units).len() == 1 { unsafe { VkKeyScanExW(units[0], layout) } } else { -1 };
        (found != -1).then(|| (found as u16 & 0xff, [0x100, 0x200, 0x400].map(|bit| found & bit != 0)))
    };
    // A keyboard without Latin letters has other signs on other keys, and there a shortcut means the key of a US keyboard.
    let us = || US.iter().find_map(|(key, signs)| Some((*key, [signs.find(sign)? == 1, false, false])));
    if sign.is_ascii_alphanumeric() {
        let own = (sign.to_ascii_uppercase() as u16, [false; 3]); // a shortcut goes by this key, whatever stands on it
        return on(sign).filter(|_| alone).or(Some(own));
    }
    if on('a').is_some() || !sign.is_ascii() {
        on(sign)
    } else {
        us()
    }
}

fn key(key: VIRTUAL_KEY, up: bool, layout: HKL) -> INPUT {
    let scan = unsafe { MapVirtualKeyExW(key.into(), MAPVK_VK_TO_VSC, layout) } as u16;
    let extended = if EXTENDED.contains(&key) { KEYEVENTF_EXTENDEDKEY } else { 0 };
    keyboard(key, scan, extended | if up { KEYEVENTF_KEYUP } else { 0 })
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARK } },
    }
}

/// The keyboard layout of the program in front.
fn layout() -> HKL {
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(win::front() as HWND, ptr::null_mut())) }
}

pub fn press(chord: &Chord) -> Result<(), String> {
    let layout = layout();
    let mut keys = Vec::new();
    for one in &chord.0 {
        match one {
            Key::Named(key) => keys.push(*key),
            Key::Sign(sign) => {
                let (key, held) = key_of(*sign, chord.0.len() == 1, layout)
                    .ok_or_else(|| format!("no key of the user's keyboard gives {sign}; --type can write it"))?;
                keys.extend([VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().zip(held).filter(|(_, held)| *held).map(|(key, _)| key));
                keys.push(key);
            }
        }
    }
    let down: Vec<INPUT> = keys.iter().map(|one| key(*one, false, layout)).collect();
    let up: Vec<INPUT> = keys.iter().rev().map(|one| key(*one, true, layout)).collect();
    if !keys.contains(&VK_MENU) || !keys.ends_with(&[VK_TAB]) {
        return send(&[down, up].concat());
    }
    // the list of the windows has to open: when Alt goes up before that, the old window can stay in front
    holding(&down, &up, || guard::pause(Duration::from_millis(100)))?;
    // and for a moment it can still be in front of the window that comes
    let start = Instant::now();
    while shows_all() && start.elapsed() < Duration::from_secs(1) {
        guard::pause(Duration::from_millis(10))?;
    }
    Ok(())
}

/// The text in parts, with a look at the field before each. After a Tab or an Enter another field can have the keyboard, so there a part ends.
pub fn parts(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for letter in text.chars() {
        let part = parts.last_mut().expect("there is always one");
        part.push(letter);
        if "\n\t".contains(letter) || part.chars().count() == PART {
            parts.push(String::new());
        }
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// The time in which nothing goes to a rich edit field after a space or a line break: the one of Notepad works on the word then.
const WORD: Duration = Duration::from_millis(30);
/// The time in which such a field has to show a letter.
const SHOWS: Duration = Duration::from_secs(3);
/// The same for other fields, which may leave out a letter that they do not take.
const TAKES: Duration = Duration::from_millis(50);

/// Types letters without the keyboard layout, as long as this window is in front and its part `field` has the keyboard. A line break is the Enter
/// key and a tab the Tab key.
/// `typed` counts those that have got there. When a letter has moved the keyboard away from the field, as the last digit of a code can do, the
/// rest is not typed: the next field can be one for a password. `there` tells whether the field still has it.
pub fn text(text: &str, [front, field]: [isize; 2], typed: &mut usize, there: &dyn Fn() -> bool) -> Result<(), String> {
    let layout = layout();
    let class = desk::class(field).to_lowercase();
    let (edit, rich) = (class.contains("edit"), class.contains("richedit"));
    guard::letters_for(front);
    let mut moved = false;
    let sent = text.encode_utf16().enumerate().try_for_each(|(n, unit)| {
        // When a program takes several keys at once, as a busy Notepad does, Windows gives it the last letter for each of them. So the next
        // one waits until the program has taken the key and then its letter: a program answers when it asks for its next message.
        let takes = (0..3).all(|_| desk::answers(focus()));
        still(front)?;
        if !takes {
            return Err("the window takes no more letters; --look shows it".into());
        }
        moved |= !(0xdc00..0xe000).contains(&unit) && (focus() != field || n > 0 && !there());
        if moved {
            return Ok(());
        }
        let events = match unit {
            0x0a => [key(VK_RETURN, false, layout), key(VK_RETURN, true, layout)],
            0x09 => [key(VK_TAB, false, layout), key(VK_TAB, true, layout)],
            _ => [keyboard(0, unit, KEYEVENTF_UNICODE), keyboard(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)],
        };
        let half = (0xd800..0xdc00).contains(&unit); // an emoji has two units, and a field shows it after the second one
        let before = if edit { told(field) } else { None };
        send(&events)?;
        if guard::kept() {
            still(front)?;
            return Err("another window was in front for a moment, so nothing more was sent; --look shows it".into());
        }
        // The Notepad of Windows 11 mixes up letters that come while it draws one. One that it does not show can be lost or only late, and
        // nobody can tell, so it never goes there again: it could stand there twice.
        // Any other field shows it before the program can move the keyboard, so the look for that comes after it.
        if edit && unit >= 0x20 && !half && !shows(field, before, if rich { SHOWS } else { TAKES })? && rich {
            return Err("the field does not show the next letter, which can still come, so nothing more was sent; --look shows it".into());
        }
        *typed += usize::from(!half);
        let in_word = char::from_u32(unit.into()).is_some_and(char::is_alphanumeric);
        guard::pause(if rich && !in_word { WORD } else { Duration::ZERO })
    });
    guard::letters_for(0);
    sent
}

/// What a field tells of its text: how long it is, and where the text cursor stands. None when it does not answer.
fn told(field: isize) -> Option<[usize; 2]> {
    let ask = |question| {
        let mut answer = 0;
        let told = unsafe { SendMessageTimeoutW(field as HWND, question, 0, 0, SMTO_ABORTIFHUNG, 2000, &mut answer) };
        (told != 0).then_some(answer)
    };
    Some([ask(WM_GETTEXTLENGTH)?, ask(EM_GETSEL)?])
}

/// Whether a letter changes what the field tells in this time.
fn shows(field: isize, before: Option<[usize; 2]>, time: Duration) -> Result<bool, String> {
    let start = Instant::now();
    while told(field).is_none_or(|now| Some(now) == before) {
        if start.elapsed() > time {
            return Ok(false);
        }
        // most fields need less than the shortest sleep of Windows
        guard::pause(Duration::from_millis(u64::from(start.elapsed() > Duration::from_millis(3))))?;
    }
    Ok(true)
}

/// Which windows have the keyboard and the mouse in the program in front.
fn threads() -> GUITHREADINFO {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..unsafe { mem::zeroed() } };
    unsafe { GetGUIThreadInfo(0, &mut info) };
    info
}

/// The window that gets the keys: in some programs it belongs to another thread than the one in front.
pub fn focus() -> isize {
    let info = threads();
    if info.hwndFocus.is_null() {
        win::front()
    } else {
        info.hwndFocus as isize
    }
}

/// A mouse button or a key for shortcuts that is down. With it a click or a letter does something else. Nobody can tell whether the user holds
/// it or a program has left it so.
pub fn held() -> Option<&'static str> {
    const ALL: [(VIRTUAL_KEY, &str); 10] = [
        (VK_LBUTTON, "the left mouse button"),
        (VK_RBUTTON, "the right mouse button"),
        (VK_MBUTTON, "the middle mouse button"),
        (VK_XBUTTON1, "a side button of the mouse"),
        (VK_XBUTTON2, "a side button of the mouse"),
        (VK_SHIFT, "Shift"),
        (VK_CONTROL, "Ctrl"),
        (VK_MENU, "Alt"),
        (VK_LWIN, "the Windows key"),
        (VK_RWIN, "the Windows key"),
    ];
    ALL.into_iter().find(|(key, _)| unsafe { GetAsyncKeyState((*key).into()) } < 0).map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pixel_has_its_unit() {
        // one screen, two, and three with one left of the main screen and one above it
        for (start, end) in [(0, 800), (0, 1920), (0, 3840), (-1920, 2560), (-3840, 3840), (-1080, 1440), (-7680, 7680)] {
            for at in start..end {
                let unit = unit(at, start, end);
                assert!((0..=65535).contains(&unit));
                assert_eq!((i64::from(unit) * i64::from(end - start) / 65536) as i32 + start, at, "{start} to {end}");
            }
        }
    }

    #[test]
    fn keys_by_name() {
        let named = |keys: &[VIRTUAL_KEY]| Chord(keys.iter().map(|key| Key::Named(*key)).collect());
        assert_eq!(chords("down  Down enter").unwrap(), [named(&[VK_DOWN]), named(&[VK_DOWN]), named(&[VK_RETURN])]);
        assert_eq!(chords("ctrl+shift+F5 alt+f4").unwrap(), [named(&[VK_CONTROL, VK_SHIFT, VK_F5]), named(&[VK_MENU, VK_F4])]);
        assert_eq!(chords("ctrl+S").unwrap(), [Chord(vec![Key::Named(VK_CONTROL), Key::Sign('s')])]);
        assert_eq!(
            chords("+ ctrl++ -").unwrap(),
            [Chord(vec![Key::Sign('+')]), Chord(vec![Key::Named(VK_CONTROL), Key::Sign('+')]), Chord(vec![Key::Sign('-')])]
        );
        let writes = |text: &str| chords(text).unwrap()[0].writes().is_some();
        assert!(["c", "shift+c", "space", "ctrl+alt+q", "ctrl+v", "ctrl+z", "shift+insert"].into_iter().all(writes));
        assert!(!["alt+d", "ctrl+e", "ctrl+a", "f5", "win+e", "alt+space", "insert", "end"].into_iter().any(writes));
        for (text, why) in [
            ("ctrl+alt+delete", "real keyboard"),
            ("win+L", "locks"),
            ("win+v", "copied"),
            ("win+.", "copied"),
            ("f25", "no key"),
            ("a+b", "can be held"),
            ("ctrl+", "no key"),
            ("ctrl+foo", "foo"),
            ("win+printscreen", "no key"), // its picture would show a password manager too
        ] {
            assert!(chords(text).is_err_and(|e| e.contains(why)), "{text}: {:?}", chords(text));
        }
    }

    #[test]
    fn shortcuts_without_latin_letters() {
        // no layout with this number is loaded, so Windows finds no letter in it: as with a Russian or a Greek one
        let none = 0xf0ff_f0ffu32 as usize as HKL;
        if unsafe { VkKeyScanExW(b'a'.into(), none) } == -1 {
            assert_eq!(key_of(')', false, none), Some((VK_0, [true, false, false])));
            assert_eq!(key_of('/', false, none), Some((VK_OEM_2, [false; 3])));
            assert_eq!(key_of('s', true, none), Some((VK_S, [false; 3])));
        }
        assert_eq!(key_of('s', false, none), Some((VK_S, [false; 3])));
        assert_eq!(key_of('7', false, none), Some((VK_7, [false; 3])));
    }
}
