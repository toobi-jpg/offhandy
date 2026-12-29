//! The visible controls of the window in front, as UI Automation names them, and the one that gets the keys.

use super::screen::{self, Rect, Scale};
use super::{guard, input};
use crate::engine::app::browsers::is_sign_in;
use crate::engine::app::desk;
use crate::engine::app::uia::{found, uia, Control};
use crate::engine::text::{cut, has, norm, perhaps, plain};
use crate::engine::win;
use crate::refuse;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomationTextPattern, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_IsPasswordPropertyId,
    UIA_IsValuePatternAvailablePropertyId, UIA_TextPatternId, UIA_ValueIsReadOnlyPropertyId, UIA_PROPERTY_ID,
};

/// How long a control gets to appear.
const APPEARS: Duration = Duration::from_secs(5);
const SILENT: &str = "the window in front does not answer; --look shows it";
/// How many lines a list has at most.
const MOST: usize = 150;

/// The window in front, with its menus and dialogs above it.
fn in_front() -> Vec<isize> {
    let front = desk::root(win::front());
    let mut windows = screen::windows();
    windows.truncate(windows.iter().position(|w| *w == front).map_or(0, |at| at + 1));
    windows.retain(|w| *w == front || win::process_of(*w) == win::process_of(front) || desk::owner(*w) == desk::owner(front));
    windows
}

/// Every visible control with a name. Fails when a window is for the user only. `hosts` are the programs in which Claude runs.
fn visible(hosts: &[u32]) -> Result<Vec<Control>, String> {
    let windows = in_front();
    if let Some(why) = windows.iter().find_map(|w| refuse::window(*w, hosts)) {
        return Err(why);
    }
    let start = Instant::now();
    let every = win::limited(5, move || {
        let uia = uia().ok()?;
        let of = |w: &isize| {
            uia.window(*w)
                .and_then(|root| uia.everything(&root))
                .unwrap_or_default()
                .into_iter()
                .map(|e| Control::new(e, *w))
                .collect::<Vec<_>>()
        };
        Some(windows.iter().flat_map(of).filter(|c| !c.name.is_empty() && !c.offscreen() && middle(c).is_some()).collect::<Vec<_>>())
    });
    // a window that hangs has no controls either, but it takes long to say so
    let answer = every.flatten().filter(|every| !every.is_empty() || start.elapsed() < Duration::from_secs(2));
    answer.ok_or_else(|| SILENT.into())
}

/// The middle of the part of a control that its window and the screen can show.
fn middle(c: &Control) -> Option<[i32; 2]> {
    let window = win::rect(c.window);
    let (r, w, all): (Rect, Rect, Rect) = (c.rect()?, [window.left, window.top, window.right, window.bottom], screen::desktop());
    let part = [r[0].max(w[0]).max(all[0]), r[1].max(w[1]).max(all[1]), r[2].min(w[2]).min(all[2]), r[3].min(w[3]).min(all[3])];
    (part[2] > part[0] && part[3] > part[1]).then(|| [(part[0] + part[2]) / 2, (part[1] + part[3]) / 2])
}

/// Whether two controls stand at one place, as a button and the text in it.
fn together(a: &Control, b: &Control) -> bool {
    let inside =
        |a: &Control, b: &Control| a.rect().zip(middle(b)).is_some_and(|(r, [x, y])| r[0] <= x && x < r[2] && r[1] <= y && y < r[3]);
    inside(a, b) && inside(b, a)
}

fn line(c: &Control, scale: Scale) -> String {
    let place = middle(c).and_then(|at| scale.in_picture(at));
    format!("{}{}", c.line(120), place.map_or(" on another screen".into(), |[x, y]| format!(" at {x},{y}")))
}

/// The controls with this text in their name or value, one in each line, with their places.
pub fn list(scale: Scale, text: &str, hosts: &[u32]) -> Result<String, String> {
    let start = Instant::now();
    let lines = loop {
        let look = Instant::now();
        let every = visible(hosts)?;
        let mut labelled: HashMap<String, Vec<&Control>> = HashMap::new();
        every.iter().filter(|c| c.kind != "Text").for_each(|c| labelled.entry(norm(&c.name)).or_default().push(c));
        let telling = |c: &&Control| match c.kind {
            "Text" => c.named && !labelled.get(&norm(&c.name)).is_some_and(|these| these.iter().any(|other| together(other, c))),
            "Pane" | "Group" | "Custom" => c.named,
            _ => true,
        };
        let (these, wanted): (Vec<Control>, String) = (every.iter().filter(telling).cloned().collect(), norm(text));
        let lines = move || {
            let these = these.iter().filter(|c| norm(&format!("{} {}", c.name, c.state())).contains(&wanted));
            these.map(|c| line(c, scale)).collect::<Vec<_>>()
        };
        let lines = win::limited(5, lines).ok_or(SILENT)?;
        if !lines.is_empty() || start.elapsed() > APPEARS || text.is_empty() {
            break lines;
        }
        guard::pause(look.elapsed().max(Duration::from_millis(50)))?;
    };
    if lines.is_empty() {
        let with = if text.is_empty() { "with a name".into() } else { format!("with \"{text}\"") };
        return Ok(format!("no visible control {with} there; --look shows the window"));
    }
    let more = lines.len().checked_sub(MOST).filter(|n| *n > 0).map(|n| format!("\n... {n} more: use --list TEXT")).unwrap_or_default();
    Ok(format!("{}{more}", lines[..lines.len().min(MOST)].join("\n")))
}

/// The one visible control with this name, and the place on the screen where a click gets to it.
pub fn find(scale: Scale, name: &str, hosts: &[u32]) -> Result<(Control, [i32; 2]), String> {
    let start = Instant::now();
    loop {
        let look = Instant::now();
        let every = visible(hosts)?;
        let named = |test: &dyn Fn(&str) -> bool| every.iter().filter(|c| test(&c.name)).cloned().collect::<Vec<_>>();
        let mut these = named(&|other| norm(other) == norm(name));
        if these.is_empty() {
            these = named(&|other| has(name, other));
        }
        if these.iter().any(Control::can_use) {
            these.retain(Control::can_use); // and not their labels
        }
        let first = these.first().cloned();
        these.retain(|c| first.as_ref().is_some_and(|first| !together(first, c)));
        let late = start.elapsed() > APPEARS;
        match first {
            Some(first) if these.is_empty() => {
                let clickable = win::limited(2, {
                    let c = first.clone();
                    move || clickable(&c)
                })
                .flatten();
                if let Some(at) = clickable {
                    return Ok((first, at));
                }
                if late {
                    return Err(format!("something covers {}", line(&first, scale)));
                }
            }
            Some(first) => {
                let all: Vec<String> = [first].iter().chain(&these).take(10).map(|c| line(c, scale)).collect();
                return Err(format!("{} controls have this name; use the place of the right one:\n{}", these.len() + 1, all.join("\n")));
            }
            None if late => {
                let near = perhaps(name, &every, |c| (c.kind, &c.name), |_| true);
                return Err(format!(
                    "no visible control in {} has the name \"{name}\"{near}; --look shows the window",
                    screen::called(win::front())
                ));
            }
            None => {}
        }
        guard::pause(look.elapsed().max(Duration::from_millis(50)))?;
    }
}

/// Where a click gets to the control: in its middle, or where the program says. None while something else lies there.
fn clickable(c: &Control) -> Option<[i32; 2]> {
    let mut own = POINT::default();
    let said = unsafe { c.e.GetClickablePoint(&mut own) }.is_ok_and(|there| there.as_bool()).then_some([own.x, own.y]);
    [middle(c), said]
        .into_iter()
        .flatten()
        .find(|at| screen::window_at(*at).is_ok_and(|window| window == c.window) && on_top(c, *at).unwrap_or(false))
}

/// Whether the control at this place is this one or a part of it.
fn on_top(c: &Control, [x, y]: [i32; 2]) -> windows::core::Result<bool> {
    let (api, own) = (&uia().map_err(|_| windows::core::Error::empty())?.api, c.runtime_id());
    unsafe {
        let walker = api.RawViewWalker()?;
        let mut at = found(api.ElementFromPoint(POINT { x, y }))?;
        for _ in 0..8 {
            let Some(e) = at else { break };
            if Control::new(e.clone(), c.window).runtime_id() == own {
                return Ok(true);
            }
            at = found(walker.GetParentElement(&e))?;
        }
    }
    Ok(false)
}

/// The control at this place of a window. None when the window does not answer.
pub fn at([x, y]: [i32; 2], window: isize) -> Option<Control> {
    let ask = move || {
        let uia = uia().ok()?;
        Some(Control::new(unsafe { uia.api.ElementFromPointBuildCache(POINT { x, y }, &uia.one) }.ok()?, window))
    };
    win::limited(2, ask).flatten()
}

/// What a wait looks at: the names and values of the controls in front, and the titles of all windows, each with its window.
pub fn names(hosts: &[u32]) -> Result<Vec<(isize, String)>, String> {
    let every = match visible(hosts) {
        Err(why) if why.starts_with("REFUSED") => return Err(why),
        every => every.unwrap_or_default(), // a window that opens or closes tells nothing for a moment
    };
    let texts = move || every.iter().flat_map(|c| [(c.window, c.name.clone()), (c.window, c.state())]).collect::<Vec<_>>();
    let titles = screen::windows().into_iter().map(|w| (w, desk::title(w)));
    Ok(win::limited(5, texts).unwrap_or_default().into_iter().chain(titles).filter(|(_, text)| !text.is_empty()).collect())
}

// ---------------------------------------------------------------- what gets the keys

/// What a sign-in window is called.
const SIGN_IN: [&str; 14] = [
    "sign in",
    "sign-in",
    "signin",
    "log in",
    "log-in",
    "login",
    "logon",
    "password",
    "anmelden",
    "anmeldung",
    "iniciar sesión",
    "войти",
    "登录",
    "ログイン",
];

/// The same, but only as a whole word: they stand in others too, as in "Centrar texto" and "Déconnexion".
const SIGN_IN_WORDS: [&str; 3] = ["accedi", "connexion", "entrar"];

fn names_a_sign_in(title: &str) -> bool {
    let title = title.to_lowercase();
    SIGN_IN.iter().any(|words| title.contains(words))
        || title.split(|c: char| !c.is_alphanumeric()).any(|word| SIGN_IN_WORDS.contains(&word))
}

/// Whether the control belongs to a browser, or to a page in the window of another program.
fn in_browser(c: &Control) -> bool {
    desk::is_chromium(c.window) || desk::class(c.window) == "MozillaWindowClass" || c.framework() == "Chrome"
}

/// The first control in this window with this property.
fn first(window: isize, property: UIA_PROPERTY_ID, value: impl Into<VARIANT>) -> Option<Control> {
    let uia = uia().ok()?;
    let found = uia.first(&uia.window(window).ok()?, &uia.is(property, value).ok()?).ok()??;
    Some(Control::new(found, window))
}

/// The addresses of the page around a control, and of the pages around that: a frame in a page is a page too.
pub fn addresses(c: &Control) -> windows::core::Result<Vec<String>> {
    let uia = uia().map_err(|_| windows::core::Error::empty())?;
    let mut addresses = Vec::new();
    unsafe {
        let pages = uia.api.CreateTreeWalker(&uia.is(UIA_ControlTypePropertyId, UIA_DocumentControlTypeId.0)?)?;
        // where there is no page, Windows answers NormalizeElement with an error, but this question with nothing
        let mut next = if c.kind == "Document" { Some(c.e.clone()) } else { found(pages.GetParentElementBuildCache(&c.e, &uia.one))? };
        while let Some(page) = next {
            next = found(pages.GetParentElementBuildCache(&page, &uia.one))?;
            addresses.push(Control::new(page, c.window).state());
        }
    }
    // the value of another document, as in an editor, is its text
    let scheme =
        |text: &str| text.split_once("://").is_some_and(|(scheme, _)| scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    addresses.retain(|text| scheme(text));
    Ok(addresses)
}

/// Whether the control is in a window or a page for signing in, as far as the title, the address and the other controls say so.
fn signs_in(c: &Control) -> windows::core::Result<bool> {
    // A program that names no controls cannot tell which of its fields holds a password.
    let silent = || matches!(c.kind, "Window" | "Pane" | "Custom" | "?") || first(c.window, UIA_IsPasswordPropertyId, true).is_some();
    let named = names_a_sign_in(&desk::title(c.window)) && (in_browser(c) || silent());
    Ok(named || addresses(c)?.iter().any(|address| is_sign_in(address)))
}

/// The control that has the keyboard, and whether it holds a password or does not tell. None when the window does not answer.
fn focused() -> Option<(Control, bool)> {
    /// The last page that has got its time to name its controls.
    static AWAKE: Mutex<Option<Arc<str>>> = Mutex::new(None);
    let (front, start) = (win::front(), Instant::now());
    loop {
        let answer = win::limited(2, move || {
            let uia = uia().ok()?;
            let c = Control::new(unsafe { uia.api.GetFocusedElementBuildCache(&uia.one) }.ok()?, front);
            let secret = c.is(UIA_IsPasswordPropertyId) || c.secret();
            let page = matches!(c.kind, "Window" | "Pane" | "Document") && in_browser(&c);
            Some((secret, page.then(|| c.runtime_id()), c))
        })
        .flatten();
        // A browser names the controls of a page only when somebody asks for them, and when it has drawn the page. Until then a field for
        // a password is just "the page" or a part of the window.
        let patience = match &answer {
            None => Duration::from_secs(1), // nothing has the keyboard while a window opens or closes
            Some((_, Some(page), c)) if c.kind == "Document" && AWAKE.lock().unwrap().as_ref() != Some(page) => Duration::from_millis(1500),
            Some((_, Some(_), c)) if c.kind != "Document" => APPEARS,
            _ => Duration::ZERO,
        };
        if start.elapsed() >= patience {
            let (secret, page, c) = answer.filter(|_| patience < APPEARS)?;
            if page.is_some() {
                *AWAKE.lock().unwrap() = page;
            }
            return Some((c, secret));
        }
        if answer.is_some() {
            win::limited(2, move || _ = first(front, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId.0));
        }
        guard::pause(Duration::from_millis(30)).ok()?;
    }
}

/// What tells this control from another one.
pub fn id(c: &Control) -> Option<Arc<str>> {
    let c = c.clone();
    win::limited(2, move || c.runtime_id())
}

/// Whether a field for text at this place has the keyboard.
pub fn field_at([x, y]: [i32; 2]) -> bool {
    focused().filter(|(c, _)| c.can_type()).and_then(|(c, _)| c.rect()).is_some_and(|r| r[0] <= x && x < r[2] && r[1] <= y && y < r[3])
}

/// The control that gets the keys now. Fails when only the user may press keys there.
pub fn keyboard() -> Result<Control, String> {
    let private = focused().and_then(|(c, secret)| {
        let own = c.clone();
        Some((c, secret || win::limited(2, move || signs_in(&own))?.ok()?))
    });
    guard::pause(Duration::ZERO)?;
    match private {
        Some((c, false)) => Ok(c),
        Some((c, true)) => {
            Err(format!("REFUSED: {} wants a password or a sign-in, and only the user may type there", screen::called(c.window)))
        }
        None => Err("the window in front does not tell what has the keyboard, so no key was sent; --look shows it".into()),
    }
}

/// A field that has been checked already.
pub struct Field {
    pub control: Control,
    pub id: Option<Arc<str>>,
    /// Its own window, or 0 when only the program knows where the keyboard is, as in a page.
    window: isize,
    /// What it showed after the last letter. None when it does not show letters.
    shows: RefCell<Option<String>>,
}

impl Field {
    pub fn new(c: &Control) -> Field {
        let window = Some(c.own_window()).filter(|own| *own != c.window).unwrap_or(0);
        Field { control: c.clone(), id: id(c), window, shows: RefCell::new(Some(c.state())) }
    }

    /// Whether it still has the keyboard after a letter. A page shows the letter and moves the keyboard in one piece, so this waits for that.
    pub fn keeps_it(&self) -> bool {
        if self.window != 0 {
            return self.window == input::focus();
        }
        let start = Instant::now();
        while let Some((c, false)) = focused() {
            if self.id.is_none() || id(&c) != self.id {
                return false;
            }
            let (now, mut shows) = (c.state(), self.shows.borrow_mut());
            if shows.as_ref().is_none_or(|before| *before != now) {
                *shows = shows.is_some().then_some(now);
                return true;
            }
            if start.elapsed() > Duration::from_millis(200) {
                *shows = None;
                return true;
            }
            if guard::pause(Duration::from_millis(1)).is_err() {
                break;
            }
        }
        false
    }
}

/// The control that gets a text now. Fails when it is none for texts: a space would press a button.
pub fn field() -> Result<Control, String> {
    let c = keyboard()?;
    // letters are shortcuts in many pages
    let only_page = c.kind == "Document" && c.is(UIA_ValueIsReadOnlyPropertyId) && in_browser(&c);
    if only_page || ["Button", "SplitButton", "CheckBox", "RadioButton", "Hyperlink", "MenuItem", "TabItem", "Slider"].contains(&c.kind) {
        return Err(format!(
            "{} has the keyboard, and that is no field for a text, so nothing was typed; --click the field first",
            c.line(90)
        ));
    }
    Ok(c)
}

/// Whether the field shows the text, as soon as its last line has arrived there. Fails when it shows something else.
pub fn shown(c: &Control, text: &str) -> Result<String, String> {
    let (start, last) = (Instant::now(), text.rsplit(['\n', '\t']).next().unwrap_or(text));
    // Programs put spaces, brackets and hyphens in by themselves.
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let typed = |shows: &str| plain(shows).contains(&plain(last)) || !letters(last).is_empty() && letters(shows).contains(&letters(last));
    loop {
        let own = c.clone();
        // Chrome answers for a control that is gone, but without a kind
        let now = win::limited(2, move || own.fresh().ok().filter(|c| c.kind != "?").map(|c| (text_of(&c), c))).flatten();
        let named = |c: &Control| format!("{} \"{}\"", c.kind, cut(&c.name, 60));
        let Some((shows, c)) = now else {
            // a page can have built it anew
            return match field() {
                Err(_) => Ok("the field has closed".into()),
                Ok(new) if text_of(&new).is_some_and(|shows| typed(&shows)) => Ok(format!("{} has them", named(&new))),
                Ok(_) if start.elapsed() < Duration::from_secs(1) => {
                    guard::pause(Duration::from_millis(10))?;
                    continue;
                }
                Ok(new) => Ok(format!("{} has the keyboard now, so --look", named(&new))),
            };
        };
        let line = named(&c);
        match shows {
            None => return Ok(format!("{line} does not tell what it shows, so --look")),
            Some(shows) if typed(&shows) => return Ok(format!("{line} has them")),
            Some(_) if start.elapsed() < Duration::from_secs(1) => guard::pause(Duration::from_millis(10))?,
            Some(shows) if c.kind == "Edit" => {
                return Err(format!("{line} does not show the text that was typed, but \"{}\"", cut(&shows, 200)))
            }
            Some(_) => return Ok(format!("{line} does not show them, so --look")),
        }
    }
}

/// The text in a field. None when the program does not tell.
fn text_of(c: &Control) -> Option<String> {
    if c.kind != "Document" && c.is(UIA_IsValuePatternAvailablePropertyId) {
        // the value of a page is its address
        return Some(c.state());
    }
    let whole = unsafe { c.pattern::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?.DocumentRange().ok()?.GetText(-1).ok()? };
    Some(whole.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Accessibility::TreeScope_Children;

    #[test]
    fn a_title_for_signing_in() {
        assert!(["Entrar", "Kundenlogin", "Benutzeranmeldung", "Connexion - Any shop"].into_iter().all(names_a_sign_in));
        assert!(!["Centrar texto", "accediendo", "Déconnexion", "Orders"].into_iter().any(names_a_sign_in));
    }

    #[test]
    fn what_is_in_no_page_has_no_address() {
        let uia = uia().ok().unwrap();
        let desktop = unsafe { uia.api.GetRootElementBuildCache(&uia.one) }.unwrap();
        let first = unsafe { desktop.FindFirstBuildCache(TreeScope_Children, &uia.api.ControlViewCondition().unwrap(), &uia.one) }.unwrap();
        for e in [desktop, first] {
            assert!(addresses(&Control::new(e, 0)).unwrap().is_empty());
        }
    }
}
