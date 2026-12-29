//! Clicks and the patterns of UI Automation behind them.

use super::find::{said, CHOICES, CLICK_ORDER};
use crate::engine::app::browsers::browser;
use crate::engine::app::desk::{answers, exists, is_busy, is_chrome, is_chromium};
use crate::engine::app::input::{self, QUIET};
use crate::engine::app::menu::program_windows;
use crate::engine::app::uia::{found, uia, Control};
use crate::engine::app::{fail, seconds, App};
use crate::engine::page::Press;
use crate::engine::run::Stop;
use crate::engine::text::{cut, norm, quote};
use crate::engine::wait::ANYTHING;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::Instant;
use windows::core::Interface;
use windows::Win32::UI::Accessibility::*;

/// UIA_E_INVALIDOPERATION: the control cannot do that now.
const UNREADY: i32 = 0x80131509u32 as i32;

impl App<'_, '_> {
    /// Shows the user the control that the step uses. The page is not scrolled for that: a list that builds its rows while it
    /// scrolls would replace the row, and the click would hit nothing.
    pub fn reveal(&mut self, c: &Control) {
        self.s.shown = Some(c.clone());
        if let Some(r) = c.rect() {
            self.show_rect(r, false);
        }
    }

    /// `quiet`: it works also while the user types in this program. A list or a field of a page that has just opened can answer that it is not
    /// ready. It has done nothing then, so it is asked again for a moment, but not after a change in the window or of itself. A button or a menu is
    /// not: the code behind it gives the same answer when it has failed half way.
    pub fn use_pattern<T: Interface + 'static>(
        &mut self,
        c: &Control,
        pattern: UIA_PATTERN_ID,
        quiet: bool,
        action: impl Fn(T) -> windows::core::Result<()> + Clone + 'static,
    ) -> Result<(), Stop> {
        let p = c.pattern::<T>(pattern)?;
        let (end, sent) = (Instant::now() + seconds(1.0), self.s.sent);
        let presses =
            [UIA_InvokePatternId, UIA_TogglePatternId].contains(&pattern) || matches!(c.kind, "Button" | "SplitButton" | "MenuItem");
        loop {
            if !quiet {
                self.free(c.window)?;
            }
            let unready = Arc::new(AtomicBool::new(false));
            let (p, action, seen) = (p.clone(), action.clone(), unready.clone());
            let result = self.act(c, move || action(p).inspect_err(|e| seen.store(!presses && e.code().0 == UNREADY, Ordering::Relaxed)));
            if !unready.load(Ordering::Relaxed) || result.is_ok() || Instant::now() > end {
                return result;
            }
            sleep(seconds(0.05)); // a change is reported a moment later, and WPF does not report that an entry is chosen
            let same = c.fresh().is_ok_and(|now| (now.state(), now.open_state()) == (c.state(), c.open_state()));
            if !same || !self.unchanged() {
                return result;
            }
            self.s.sent = sent;
        }
    }

    pub(super) fn invoke(&mut self, c: &Control) -> Result<(), Stop> {
        self.without_mouse(c)?;
        let own = c.clone();
        self.use_pattern(c, UIA_InvokePatternId, false, move |p| input::invoke(&own, &p))
    }

    pub(super) fn toggle(&mut self, c: &Control) -> Result<(), Stop> {
        if is_busy(c.window) && self.quiet_click(c)? {
            return Ok(());
        }
        self.without_mouse(c)?;
        let quiet = c.kind == "CheckBox" && self.classic(c)?.is_none();
        self.use_pattern(c, UIA_TogglePatternId, quiet, |p: IUIAutomationTogglePattern| unsafe { p.Toggle() })
    }

    pub fn select(&mut self, c: &Control) -> Result<(), Stop> {
        if c.drawn_row() {
            return self.choose_drawn(c, 2); // SELFLAG_TAKESELECTION
        }
        self.use_pattern(c, UIA_SelectionItemPatternId, CHOICES.contains(&c.kind), |p: IUIAutomationSelectionItemPattern| unsafe {
            p.Select()
        })
    }

    /// Opens or closes a menu, a drop-down or a branch of a tree. An open list takes the focus of its program.
    pub fn expand(&mut self, c: &Control, open: bool) -> Result<(), Stop> {
        self.without_mouse(c)?;
        self.use_pattern(c, UIA_ExpandCollapsePatternId, false, move |p: IUIAutomationExpandCollapsePattern| unsafe {
            if open {
                p.Expand()
            } else {
                p.Collapse()
            }
        })
    }

    /// Reads the control until the test is true. Returns the last reading and the answer.
    pub fn read_until(&mut self, c: &Control, limit: f64, test: &dyn Fn(&Control) -> bool) -> Result<(Control, bool), Stop> {
        let mut last = c.fresh()?;
        let done = self.until(limit, 0.015, |_| {
            last = last.fresh()?;
            Ok(test(&last))
        })?;
        Ok((last, done))
    }

    /// Whether the click has selected the entry. None when it has left the window: the click closed or replaced it.
    fn selected(&mut self, c: &Control, limit: f64) -> Option<bool> {
        let there = !c.offscreen();
        match self.read_until(c, limit, &|n| n.selected() || n.offscreen() && there) {
            Ok((last, done)) => {
                if done && !last.selected() {
                    None
                } else {
                    Some(done)
                }
            }
            Err(_) => None,
        }
    }

    /// `mouse`: --tap sends the messages of the mouse at once where a window takes them. What is no control
    /// needs them too, and it must have the whole name: a heading can contain the one of a button that still loads.
    pub fn click(&mut self, name: &str, mouse: bool) -> Result<(), Stop> {
        if let Some((window, spot)) = self.picture_place(name)? {
            let name = &self.place_name(name);
            self.close_context();
            self.run.session.app.context = None;
            if !is_chromium(window) {
                return self.click_place(name, window, spot, false);
            }
            self.press_mouse(window, spot, Press::Left)?;
            self.run.say(&format!("clicked at {name}"));
            return Ok(());
        }
        if self.in_context(name)? {
            return Ok(());
        }
        self.close_context();
        self.run.session.app.context = None;
        if self.menu(name)? {
            return Ok(());
        }
        let (start, number, whole) = (Instant::now(), name.trim().starts_with('@'), said(name).map(norm));
        let waited = |c: &Control| start.elapsed() > seconds(ANYTHING) && whole.contains(&norm(&c.name));
        let any = |c: &Control| (mouse || number || waited(c)) && is_chromium(c.window) && c.enabled() && c.rect().is_some();
        let Some(c) = self.find_or_text(name, &|c| c.can_click() || any(c), CLICK_ORDER)? else { return self.click(name, mouse) };
        self.stays_here(&c)?;
        if c.kind == "MenuItem" && !is_chromium(c.window) {
            let path = cut(&c.name, 300);
            return self.use_menu(c, path, &[]);
        }
        self.may_use(&c)?;
        if is_chromium(c.window) && (mouse || !c.can_click()) {
            self.tap(&c)?;
            self.run.say(&format!("clicked {}", c.line(120)));
            return Ok(());
        }
        let choice = c.selectable() && CHOICES.contains(&c.kind) || c.drawn_row();
        if !choice && !(c.kind == "CheckBox" && c.toggles()) {
            self.free(c.window)?;
        }
        self.reveal(&c);
        // A link in such a window mostly opens the browser of the user in front, so none of them gets a click.
        if !choice && c.kind != "Hyperlink" && self.without_mouse(&c).is_err() {
            if let Some(spot) = self.ready_for_mouse(&c)? {
                self.take_control(&c, spot);
                return self.click(name, mouse);
            }
        }
        let (web, here) = (is_chromium(c.window), is_busy(c.window));
        if web && !here {
            // before the click: a menu that opens in a sleeping page closes again when the page wakes up
            self.activate(c.window)?;
        }
        if choice {
            // a page also reports changes that have nothing to do with the click, so only what it shows is a proof
            let before = if web && !c.selected() { self.lines()? } else { Vec::new() };
            self.mark(QUIET);
            if !self.classic_select(&c, &c.name)? {
                self.select(&c)?;
            }
            let mut chosen = self.selected(&c, if web { 0.3 } else { 2.0 });
            if web && chosen == Some(false) && !self.changed() {
                // a slow page can still take it, and a second click would come on top
                chosen = self.selected(&c, 0.7);
            }
            match chosen {
                None if exists(c.window) && !answers(c.window) => {
                    self.run.say("note: the window does not answer after the click, so its effect is not checked")
                }
                Some(false) if !web => return fail(format!("FAILED: {} {} is not selected after the click", c.kind, c.quoted())),
                Some(false) if self.unchanged() && here => {
                    return fail(format!(
                    "FAILED: {} {} is not selected after the click. It may need the mouse, and that has to wait while the user works there",
                    c.kind,
                    c.quoted()
                ))
                }
                Some(false) if self.unchanged() => {
                    // many lists in pages react only to a real mouse
                    self.tap(&c)?;
                    if self.selected(&c, 0.5) == Some(false) && self.lines()? == before {
                        return fail(format!("FAILED: {} {} was clicked, also with the mouse, but it is not selected and nothing has changed; look before you repeat it", c.kind, c.quoted()));
                    }
                }
                Some(false) if !self.until(1.0, 0.05, |app| Ok(app.lines()? != before))? => {
                    return fail(format!(
                        "FAILED: {} {} was clicked, but it is not selected and nothing has changed; look before you repeat it",
                        c.kind,
                        c.quoted()
                    ));
                }
                Some(true) => {
                    // WPF and others report no change for it, but it is seen
                    self.settle()?;
                    self.run.say(&format!("clicked {}", c.fresh().unwrap_or(c).line(120)));
                    return Ok(());
                }
                _ => {} // gone with its list; what is new in the window comes at the end of the run
            }
        } else if c.kind == "CheckBox" && c.toggles() {
            self.toggle(&c)?;
        } else if c.expands() && c.kind != "TreeItem" && !self.s.lists.iter().any(|(list, _)| list.runtime_id() == c.runtime_id()) {
            self.s.lists.push((c.clone(), program_windows(c.window)));
            self.press_control(&c)?;
        } else {
            self.press_control(&c)?;
        }
        self.run.say(&format!("clicked {}", c.line(120)));
        Ok(())
    }

    fn press_control(&mut self, c: &Control) -> Result<(), Stop> {
        if !self.opened_by_mouse(c)? && !self.forms_click(c)? {
            if c.invokable() {
                self.invoke(c)?;
            } else if c.toggles() {
                self.toggle(c)?;
            } else if c.selectable() {
                self.select(c)?;
            } else {
                self.expand(c, c.open_state() == 0)?;
            }
        }
        Ok(())
    }

    /// Refuses a link to a mail address, a phone number and the like: another program would open for it, in front. Apps have links with schemes of
    /// their own, so there only the known ones count.
    pub fn stays_here(&self, c: &Control) -> Result<(), Stop> {
        if !is_chromium(c.window) {
            return Ok(());
        }
        let (uia, mut at) = (uia()?, Some(c.clone()));
        for _ in 0..4 {
            let Some(c) = at.filter(|c| !c.invokable() || c.kind == "Hyperlink") else { break };
            if c.kind == "Hyperlink" {
                let address = self.text_of(&c)?; // its state leaves out what the name says already
                let scheme = address.split_once(':').map_or(String::new(), |(scheme, _)| scheme.to_lowercase());
                let here = ["", "http", "https", "javascript", "blob", "data", "about", "file", "chrome-extension"];
                let leaves = if is_chrome(c.window) {
                    !here.contains(&scheme.as_str()) && browser(&scheme).is_none()
                } else {
                    ["mailto", "tel", "sms"].contains(&scheme.as_str())
                };
                if leaves {
                    return fail(format!(
                        "REFUSED: this link opens another program of the user, so nothing was clicked. Its address is {}",
                        quote(&address, 300)
                    ));
                }
                break;
            }
            // a text or an image can be a part of a link
            at = found(unsafe { uia.api.ControlViewWalker()?.GetParentElementBuildCache(&c.e, &uia.one) })?
                .map(|e| Control::new(e, c.window));
        }
        Ok(())
    }

    /// Many menus need the mouse. A click by name after it would close a menu that is only slow, so it is one or the other.
    fn opened_by_mouse(&mut self, c: &Control) -> Result<bool, Stop> {
        if !is_chromium(c.window) || !c.expands() || c.open_state() > 1 {
            return Ok(false);
        }
        match self.tap(c) {
            Err(_) if !self.s.sent => Ok(false), // for example, something covers it
            result => result.map(|()| true),
        }
    }

    /// The place "X,Y" in the picture of the last --look, as a window and a point of the screen. Or that of the text that the step has found.
    /// "NAME=X,Y" also gives the place a name, for later steps.
    pub fn picture_place(&mut self, name: &str) -> Result<Option<(isize, [i32; 2])>, Stop> {
        if let Some(text) = &self.s.text {
            return Ok(Some((text.window, text.spot)));
        }
        let named = name.rsplit_once('=').filter(|(label, _)| self.s.names && !label.trim().is_empty());
        let (label, place) = named.map_or((None, name), |(label, place)| (Some(label.trim()), place));
        let Some((x, y)) = place.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<u32>().ok()?, y.trim().parse::<u32>().ok()?)))
        else {
            return Ok(None);
        };
        self.settle()?;
        if (label.is_some() || self.run.session.app.picture.is_none()) && !self.called(&[name.trim()], false, true, true)?.is_empty() {
            return Ok(None); // a button can be called "1,000"
        }
        let place = self.spot_in_picture(x, y)?;
        self.s.named = label.map(|label| (label.into(), self.line_of_place(label, place.0, place.1)));
        self.show_rect([place.1[0] - 6, place.1[1] - 6, place.1[0] + 6, place.1[1] + 6], false);
        Ok(Some(place))
    }
}
