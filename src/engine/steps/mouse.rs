//! The steps with the mouse of the page: click, right, double, hover, drag and scroll.

use super::fields::silent;
use super::find::{Order, Usable, CLICK_ORDER, SCROLL_ORDER};
use super::{seconds, ASKS};
use crate::engine::app::desk;
use crate::engine::cdp::Fault;
use crate::engine::page::{Aim, Control, Press, QUIET};
use crate::engine::run::{fail, Run, Stop};
use crate::engine::tabs::{Picture, View};
use crate::engine::text::{norm, quote};
use crate::engine::win;
use serde_json::{json, Value};
use std::slice;
use std::thread::sleep;
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};

/// Closes the menu that Chrome opens over the windows of the user when the page has kept its right click from everybody else. A new window with a
/// page is none: another session can open one at this moment.
fn close_new(pid: u32, before: &[isize], of: Option<isize>) {
    let its = |w: &isize| of.is_none_or(|main| desk::owner(*w) == main);
    let is_menu = |w: &isize| win::process_of(*w) == pid && !before.contains(w) && !win::is_window_of(*w, pid) && its(w);
    let (end, mut seen) = (Instant::now() + seconds(1.0), false);
    while Instant::now() < end {
        match desk::windows(&[]).into_iter().find(is_menu) {
            Some(menu) => unsafe {
                PostMessageW(menu as HWND, WM_KEYDOWN, 27, 0x01 << 16 | 1);
                PostMessageW(menu as HWND, WM_KEYUP, 27, 0x01 << 16 | 0xC0000001);
                seen = true;
            },
            None if seen => return,
            None => {}
        }
        sleep(seconds(0.01));
    }
}

/// "640,200" as a place in a picture.
fn coordinates(name: &str) -> Option<[f64; 2]> {
    let (x, y) = name.split_once(',')?;
    Some([x.trim().parse::<u32>().ok()? as f64, y.trim().parse::<u32>().ok()? as f64])
}

impl Run<'_> {
    /// Finds the control and the place where the mouse hits it. Until then nothing is sent, so it can be tried again: a page
    /// can replace a control at any moment, and a cover can be on its way out.
    fn reach(&mut self, name: &str, usable: Usable, order: Order, other: bool, may_scroll: bool) -> Result<(Control, Aim), Stop> {
        let start = Instant::now();
        loop {
            let c = self.find(name, usable, order, other, 5.0)?;
            if c.plain_list || c.list.is_some() {
                return Ok((c, Aim::default()));
            }
            match self.aim(&c, may_scroll) {
                Ok(aim) => {
                    self.show_rect(aim.rect);
                    return Ok((c, aim));
                }
                Err(Stop::Lost(_)) if start.elapsed() < seconds(5.0) => sleep(seconds(0.02)),
                Err(Stop::Covered(_)) if start.elapsed() < seconds(1.0) => sleep(seconds(0.05)),
                Err(stop) => return Err(stop),
            }
        }
    }

    /// One click on a control, or on a text or an image when no control has the name. A plain drop-down stays closed: Chrome would
    /// draw its list over the windows of the user.
    fn hit(&mut self, name: &str) -> Result<(), Stop> {
        let (c, aim) = self.reach(name, &Control::can_click, CLICK_ORDER, true, true)?;
        if let Some(page) = self.session.pages.last_mut() {
            page.opened_list = c.plain_list.then(|| c.key());
        }
        if let Some(list) = c.list {
            let list = Control { node: list, ..c.clone() };
            let entry = json!({"objectId": self.object(&c)?});
            self.mark(QUIET);
            let answer = self.change(&list, "choose", slice::from_ref(&entry))?;
            self.kept(&list, &answer["shows"])?;
        } else if c.plain_list {
            self.ask(&c, "focus", &[])?;
            self.mark(QUIET);
        } else {
            self.press_on(&aim)?;
        }
        self.say(&format!("clicked {}", c.line(120)));
        Ok(())
    }

    /// Whether a plain drop-down still shows the entry when the page has reacted: a page can take it back.
    pub(super) fn kept(&mut self, list: &Control, entry: &Value) -> Result<(), Stop> {
        self.settle()?;
        match self.ask(list, "facts", &[]) {
            Ok(facts) if facts["text"] != *entry => fail(format!(
                "FAILED: the entry was chosen, but the page shows {} now; look before you repeat it",
                quote(facts["text"].as_str().unwrap_or(""), 90)
            )),
            Ok(_) | Err(Fault::Lost(_)) => Ok(()), // the page went on without the list
            Err(fault) => Err(silent(fault)),
        }
    }

    pub fn click(&mut self, name: &str) -> Result<(), Stop> {
        self.settle()?;
        if self.answer_dialog(name)? || self.give_files(name)? {
            return Ok(());
        }
        if let Some(aim) = self.picture_place(name)? {
            self.press_on(&aim)?;
            self.say(&format!("clicked at {name}"));
            return Ok(());
        }
        match self.hit(name) {
            Err(Stop::Dialog) if self.answer_dialog(name)? => Ok(()), // it came while the step looked for a button
            result => result,
        }
    }

    /// The document of the page, how far it is scrolled, and its size: places in a picture are right only while all stay the same.
    pub(super) fn view(&self) -> Result<View, Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let document =
            chrome.state().links.get(&*sid).and_then(|link| link.frames.iter().find(|f| f.id == link.target).map(|f| f.document.clone()));
        let place = self.ask_main(&sid, "[scrollX, scrollY, innerWidth, innerHeight]")?;
        Ok((document, [0, 1, 2, 3].map(|i| place[i].as_f64().unwrap_or(0.0))))
    }

    /// The place "X,Y" in the picture of the last --look, in the page's own pixels.
    fn picture_place(&mut self, name: &str) -> Result<Option<Aim>, Stop> {
        let Some([x, y]) = coordinates(name) else { return Ok(None) };
        self.settle()?;
        let now = self.view()?;
        let is_name = self.tree()?.iter().any(|c| norm(&c.name) == norm(name)); // a button can be called "1,000"
        let moved = "FAILED: the page has scrolled or changed since the last --look, so the place is not right any more; use --look again";
        let (scale, at) = match self.page().and_then(|p| p.picture.as_ref()) {
            Some(Picture { size: [w, h], scale, of, at }) if x < *w && y < *h && *of == now => (*scale, at.clone()),
            _ if is_name => return Ok(None),
            None => return fail("FAILED: a place needs a --look first"),
            Some(picture) if picture.of != now => return fail(moved),
            Some(_) => return fail("FAILED: that place is not in the picture of the last --look"),
        };
        if is_name {
            return fail(format!("FAILED: {name} is a place in the last picture and the name of a control: --list it and take its number, or a place beside this one"));
        }
        let (x, y) = (x * scale, y * scale);
        let hit = self.element_at(x, y)?;
        if hit.as_ref().map(|hit| self.ask(hit, "rests", &[at])).transpose()?.is_some_and(|rests| rests == false) {
            return fail(moved);
        }
        self.show_rect([x - 6.0, y - 6.0, x + 6.0, y + 6.0]);
        Ok(Some(Aim { x, y, hit, ..Aim::default() }))
    }

    /// A control or a place in the last picture, as a text and as a point.
    fn place(&mut self, name: &str, may_scroll: bool) -> Result<(String, Aim), Stop> {
        if let Some(aim) = self.picture_place(name)? {
            return Ok((name.to_string(), aim));
        }
        let (c, aim) = self.reach(name, &|c| !c.plain_list && c.list.is_none(), CLICK_ORDER, false, may_scroll)?;
        Ok((c.line(120), aim))
    }

    /// A right click, for a menu of the page itself. The one of Chrome would open over the windows of the user.
    pub fn right(&mut self, name: &str) -> Result<(), Stop> {
        let (what, aim) = self.place(name, true)?;
        let (chrome, before) = (self.chrome()?, self.lines_now());
        let windows = desk::windows(&[]);
        self.press_as(&aim, Press::Right)?;
        if let Some(Ok(own)) = aim.hit.as_ref().map(|hit| self.ask(hit, "own_menu", &[])) {
            if own.is_null() {
                let of = self.tab().map(|tab| tab.window).filter(|_| chrome.is_theirs()); // the user can have opened a menu in another window
                close_new(chrome.pid, &windows, of);
            }
            if own != true {
                self.settle()?;
                if self.lines_now() == before {
                    return fail(format!("FAILED: {what} was right-clicked, but the page has no menu of its own there, and nothing has changed. The menu of Chrome does not open"));
                }
                self.say(&format!(
                    "right-clicked {what}. It seems that the page has no menu of its own there; the menu of Chrome does not open"
                ));
                return Ok(());
            }
        }
        self.say(&format!("right-clicked {what}"));
        Ok(())
    }

    pub fn double(&mut self, name: &str) -> Result<(), Stop> {
        let (what, aim) = self.place(name, true)?;
        self.press_as(&aim, Press::Double)?;
        self.say(&format!("double-clicked {what}"));
        Ok(())
    }

    pub fn hover(&mut self, name: &str) -> Result<(), Stop> {
        let (what, aim) = self.place(name, true)?;
        self.mark(QUIET);
        self.bring_mouse(&aim, Press::Left)?;
        self.mouse("mouseMoved", aim.x + 1.0, aim.y, false)?;
        let last = self.mouse("mouseMoved", aim.x, aim.y, false)?;
        self.input_done(last, 0, "the mouse event")?;
        self.say(&format!("the mouse rests on {what}"));
        Ok(())
    }

    pub fn drag(&mut self, from: &str, to: &str) -> Result<(), Stop> {
        let may_scroll = coordinates(from).is_none() && coordinates(to).is_none(); // else the place in the picture would move away
        let (to_text, _) = self.place(to, may_scroll)?;
        let (from_text, start) = self.place(from, may_scroll)?;
        // again, because the way to the first one can have scrolled the page
        let (_, end) = match self.place(to, false) {
            Err(Stop::Covered(_)) => return fail("FAILED: the two places are not in the window at the same time, so nothing was dragged"),
            end => end?,
        };
        self.bring_mouse(&end, Press::Left)?; // its frame has to be drawn too, or the page around it gets the drop
        let (_, under) = self.bring_mouse(&start, Press::Left)?;
        let end = [end.x, end.y];
        self.mark(QUIET);
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        if let Some(link) = chrome.state().links.get_mut(&*sid) {
            link.drag = None; // of a drag that failed and came later
        }
        // Without the interception Windows itself would start to drag, with the user's mouse.
        chrome.call(&sid, "Input.setInterceptDrags", json!({"enabled": true}), 5.0)?;
        let came = self.came(&under)?;
        let result = self.pull([start.x, start.y], end);
        let released = self
            .mouse("mouseReleased", end[0], end[1], false)
            .and_then(|last| Ok(chrome.answer(&sid, last, Instant::now() + seconds(5.0))?));
        if result.is_err() {
            let nothing = json!({"items": [], "dragOperationsMask": 0});
            chrome.post(&sid, "Input.dispatchDragEvent", json!({"type": "dragCancel", "x": end[0], "y": end[1], "data": nothing}));
        }
        // Until then a late drag is still kept from Windows.
        if released.is_ok() {
            chrome.post(&sid, "Input.setInterceptDrags", json!({"enabled": false}));
        }
        result?;
        if let Err(stop @ Stop::Fail(_)) = released {
            return Err(stop);
        }
        self.arrived(&under, came + 1, "the mouse button")?;
        self.say(&format!("dragged {from_text} to {to_text}"));
        Ok(())
    }

    fn pull(&self, start: [f64; 2], end: [f64; 2]) -> Result<(), Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let done = |call: u64| chrome.answer(&sid, call, Instant::now() + seconds(5.0));
        self.mouse("mouseMoved", start[0], start[1], false)?;
        done(self.mouse("mousePressed", start[0], start[1], true)?)?;
        for i in 1..=10 {
            let [x, y] = [0, 1].map(|n| start[n] + (end[n] - start[n]) * i as f64 / 10.0);
            done(self.mouse("mouseMoved", x, y, true)?)?;
            sleep(seconds(0.016)); // a page moves things once per picture
            let held = chrome.state().links.get_mut(&*sid).and_then(|link| link.drag.take());
            if let Some(data) = held {
                for kind in ["dragEnter", "dragOver", "drop"] {
                    done(chrome.input(&sid, "Input.dispatchDragEvent", json!({"type": kind, "x": end[0], "y": end[1], "data": data}))?)?;
                }
                break;
            }
        }
        Ok(())
    }

    /// --scroll [NAME] WAY: the page, or the list or panel that has this name or holds the control with it. At the lower end it waits for more,
    /// because many pages ask for that only then.
    pub fn scroll(&mut self, values: &[String]) -> Result<(), Stop> {
        let (name, way) = if let [name, way] = values { (name.as_str(), norm(way)) } else { ("page", norm(&values[0])) };
        if !matches!(&*way, "down" | "up" | "top" | "bottom") {
            return fail(format!("FAILED: --scroll takes down, up, top or bottom, not {}", quote(&way, 90)));
        }
        self.settle()?;
        let c = if name == "page" { None } else { Some(self.find(name, &|c| c.list.is_none(), SCROLL_ORDER, false, 5.0)?) };
        self.mark(QUIET);
        let went = match &c {
            Some(c) => self.change(c, "scroll", &[json!(way)])?,
            None => self.ask_main(&self.sid()?, &format!("offhandy.scroll(null, {})", json!(way)))?,
        };
        let what = c.as_ref().map_or("the page".into(), Control::title);
        if went == "frame" {
            return fail(format!("FAILED: {what} is a frame, and nothing was scrolled; use the name of something in it"));
        }
        if went.is_null() {
            return fail(format!("FAILED: nothing scrolls in {what} or around it: all of it is there already"));
        }
        let moved = if went["moved"] == true {
            format!("scrolled {what} {}{way}", if matches!(&*way, "top" | "bottom") { "to the " } else { "" })
        } else {
            format!("{what} did not move")
        };
        let end = match &*way {
            _ if went["end"] != true => "",
            "up" | "top" => "; this is its beginning",
            _ => match self.grows(c.as_ref())? {
                100.. => "; it has become longer",
                1.. => "", // a new line, or only a sign that it loads
                _ => "; this is its end",
            },
        };
        self.say(&format!("{moved}{end}"));
        Ok(())
    }

    /// By how many pixels what has just been scrolled to its end gets longer. It waits for 100.
    fn grows(&mut self, c: Option<&Control>) -> Result<i64, Stop> {
        let (start, mut by) = (Instant::now(), 0);
        while start.elapsed() < seconds(if self.loads()? { ASKS } else { 1.5 }) {
            let look = Instant::now();
            let grew = match c {
                Some(c) => self.ask(c, "grew", &[])?,
                None => self.ask_main(&self.sid()?, "offhandy.grew()")?,
            };
            by = grew.as_i64().unwrap_or(0);
            if by >= 100 {
                self.mark(QUIET);
                break;
            }
            self.pause(look)?;
        }
        Ok(by)
    }

    pub(super) fn show_control(&self, c: &Control) {
        if self.view {
            if let Ok(aim) = self.aim(c, true) {
                self.show_rect(aim.rect);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_in_a_picture() {
        assert_eq!((coordinates("640, 200"), coordinates("-1,2"), coordinates("Save, then close")), (Some([640.0, 200.0]), None, None));
    }
}
