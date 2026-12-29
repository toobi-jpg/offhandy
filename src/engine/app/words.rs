//! The text in the picture of a window, read by the text recognition of Windows. It is for programs that draw their windows themselves and name
//! no controls. It can hold mistakes, so the output always says where such a text comes from.

use super::context::is_menu_of;
use super::desk::{answers, is_chrome, is_chromium, minimized, pid_of};
use super::picture::{enlarged, scale};
use super::place::{is_wpf, middle, takes_click};
use super::rows::LISTS;
use super::steps::{in_use, Usable};
use super::uia::{all, found, uia, Control};
use super::{fail, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{awaited, norm, nth, printed, quote, unprinted};
use crate::engine::wait::ANYTHING;
use crate::engine::win;
use crate::settings;
use std::time::{Duration, Instant};
use windows::core::h;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::UI::Accessibility::{IUIAutomationElement, TreeScope_Subtree, UIA_IsPasswordPropertyId};

/// What the output says after such a text.
pub const MARK: &str = " (read from the picture)";
/// The controls with a name of their own from which on a window counts as one that names its controls.
const ENOUGH: usize = 8;

/// So many times larger is the second picture. Windows leaves out short words in small letters, above all on buttons, and at two times it still
/// missed some.
const LARGER: i32 = 3;
/// Up to so many pixels a window gets it: a larger one would take more than a second for each look.
const MOST: i32 = 4_000_000;

/// A text that a step uses in place of a control.
pub struct Text {
    pub window: isize,
    pub spot: [i32; 2],
    label: String,
}

/// A line of text: its words and their places, left, top, right, bottom.
struct Line(Vec<(String, [i32; 4])>);

impl Line {
    fn text(&self) -> String {
        self.0.iter().map(|(word, _)| word.as_str()).collect::<Vec<_>>().join(" ")
    }

    /// The place of these words.
    fn place(words: &[(String, [i32; 4])]) -> [i32; 4] {
        let join = |a: [i32; 4], b: &[i32; 4]| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
        words.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |place, (_, word)| join(place, word))
    }

    /// The places where whole words of the line are this name. Each with whether the capitals are the same, and whether it is all of the line.
    fn hits(&self, name: &str) -> Vec<([i32; 4], [bool; 2])> {
        let (wanted, n) = (norm(name), self.0.len());
        let runs = (0..n).flat_map(|from| (from + 1..=n).map(move |to| (from, to)));
        let hit = |(from, to): (usize, usize)| {
            let (words, text) = (&self.0[from..to], Line(self.0[from..to].to_vec()).text());
            (!wanted.is_empty() && norm(&text) == wanted).then(|| (Line::place(words), [text == name.trim(), to - from == n]))
        };
        runs.filter_map(hit).collect()
    }
}

/// The engine for the languages of the user, and the English one when that is another: the first one can read "FILE" as "HLE".
fn engines() -> Vec<OcrEngine> {
    let tag = |engine: &OcrEngine| engine.RecognizerLanguage().and_then(|language| language.LanguageTag()).ok();
    let mut engines: Vec<_> = OcrEngine::TryCreateFromUserProfileLanguages().into_iter().collect();
    let english = Language::CreateLanguage(h!("en-US")).and_then(|language| OcrEngine::TryCreateFromLanguage(&language)).ok();
    engines.extend(english.filter(|english| !engines.iter().any(|own| tag(own) == tag(english))));
    engines
}

fn recognize(engine: &OcrEngine, picture: &SoftwareBitmap) -> windows::core::Result<Vec<Line>> {
    let found = engine.RecognizeAsync(picture)?.get()?;
    // Windows turns a picture around its middle until its lines look level to it, sometimes by a degree too much, and gives the places in that one
    let turned = found.TextAngle().and_then(|angle| angle.Value()).unwrap_or(0.0).to_radians() as f32;
    let (sin, cos, mid_x, mid_y) = (turned.sin(), turned.cos(), picture.PixelWidth()? as f32 / 2.0, picture.PixelHeight()? as f32 / 2.0);
    let mut lines = Vec::new();
    for line in found.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            let (x, y) = (r.X + r.Width / 2.0 - mid_x, r.Y + r.Height / 2.0 - mid_y);
            let (x, y) = (mid_x + x * cos - y * sin, mid_y + x * sin + y * cos);
            let place = [x - r.Width / 2.0, y - r.Height / 2.0, x + r.Width / 2.0, y + r.Height / 2.0];
            words.push((word.Text()?.to_string(), place.map(|n| n as i32)));
        }
        lines.push(Line(words));
    }
    Ok(lines)
}

fn bitmap(bits: &[u8], w: i32, h: i32) -> windows::core::Result<SoftwareBitmap> {
    let data = DataWriter::new()?;
    data.WriteBytes(bits)?;
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&data.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h, BitmapAlphaMode::Ignore)
}

/// Whether the window names only a few controls, so that it can show texts that none of them has. A look at the first ones tells it.
fn names_few(window: isize) -> windows::core::Result<bool> {
    let uia = uia().map_err(|_| windows::core::Error::empty())?;
    let walker = unsafe { uia.api.ControlViewWalker()? };
    let inner = |e: &IUIAutomationElement| found(unsafe { walker.GetFirstChildElementBuildCache(e, &uia.one) });
    let (mut open, mut names) = (Vec::from_iter(inner(&uia.window(window)?)?), 0);
    for _ in 0..200 {
        let Some(e) = open.pop() else { return Ok(true) };
        open.extend(found(unsafe { walker.GetNextSiblingElementBuildCache(&e, &uia.one) })?);
        open.extend(inner(&e)?);
        let c = Control::new(e, window);
        names += usize::from(c.named && !c.of_frame() && !is_window(&c));
        if names == ENOUGH {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Whether it is only a window or a part of one, whose name is no text on it.
pub fn is_window(c: &Control) -> bool {
    matches!(c.kind, "Window" | "Pane" | "TitleBar")
}

/// What a --wait or a --gone sees in the pictures.
pub struct Seen {
    /// The time of the next look, None when the controls have such a text.
    next: Option<Instant>,
    lines: Vec<String>,
}

impl Seen {
    /// `gone`: a text that is to go counts as gone only when the picture does not have it either.
    pub fn new(gone: bool) -> Seen {
        Seen { next: Some(Instant::now() + seconds(if gone { 0.0 } else { ANYTHING })), lines: Vec::new() }
    }
}

/// The time for the next look after one that began then: a slow one must not keep the program busy.
fn next_look(began: Instant) -> Instant {
    Instant::now() + (began.elapsed() * 2).max(Duration::from_millis(300))
}

impl App<'_, '_> {
    /// The windows of the run from the front to the back. An open menu that a program draws itself can be a window without a title and an owner.
    pub fn drawn_windows(&mut self) -> Result<Vec<isize>, Stop> {
        let own = self.windows()?;
        let menu = |w: &isize| own.iter().any(|own| pid_of(*own) == pid_of(*w) && is_menu_of(*w, *own));
        let mut every = self.run.all_windows();
        every.retain(|w| own.contains(w) || menu(w) && self.refused(*w).is_none());
        Ok(every)
    }

    /// The places of the password fields in a window. `every`: a complete look, when there is one.
    pub fn secrets(&self, window: isize, every: Option<&[Control]>) -> Option<Vec<[i32; 4]>> {
        if let Some(every) = every {
            return Some(every.iter().filter(|c| c.read_as_secret()).filter_map(Control::rect).collect());
        }
        let uia = uia().ok()?;
        let secret = uia.is(UIA_IsPasswordPropertyId, true).ok()?;
        let found = unsafe { uia.window(window).ok()?.FindAllBuildCache(TreeScope_Subtree, &secret, &uia.one) }.ok()?;
        Some(all(&found).ok()?.into_iter().filter_map(|e| Control::new(e, window).rect()).collect())
    }

    /// The lines in the picture of a window, with their places on the screen and without what stands in a password field. The English engine reads
    /// it only when the first one finds no line that `fits`, and both read a larger picture only when none fits then. None without an answer from
    /// the window or from Windows. `every`: a complete look, when there is one.
    fn drawn_lines(&self, window: isize, fits: &dyn Fn(&Line) -> bool, every: Option<&[Control]>) -> Option<Vec<Line>> {
        if minimized(window) || is_chrome(window) {
            return None; // a page has names for its texts, and the tabs around it can contain any text
        }
        let (r, bits) = self.whole_picture(window).ok()?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let secrets = self.secrets(window, every)?;
        let hidden =
            |[left, top, right, bottom]: [i32; 4]| secrets.iter().any(|s| left < s[2] && s[0] < right && top < s[3] && s[1] < bottom);
        let (engines, mut lines) = (engines(), None);
        for times in if w * h > MOST { vec![1] } else { vec![1, LARGER] } {
            let picture = if times == 1 {
                bitmap(&bits, w, h)
            } else {
                enlarged(&bits, w, h, times).and_then(|bits| bitmap(&bits, w * times, h * times))
            };
            let Ok(picture) = picture else { break };
            for engine in &engines {
                let Ok(mut found) = recognize(engine, &picture) else { continue };
                for Line(words) in &mut found {
                    let on_screen = |[left, top, right, bottom]: [i32; 4]| {
                        [left / times + r.left, top / times + r.top, right / times + r.left, bottom / times + r.top]
                    };
                    words.iter_mut().for_each(|(_, place)| *place = on_screen(*place));
                    words.retain(|(_, place)| !hidden(*place));
                }
                let done = found.iter().any(fits);
                lines = Some(found);
                if done {
                    return lines;
                }
            }
        }
        lines
    }

    /// The control for a step with the mouse. None when only a remembered place or a text in the picture has this name: then `picture_place` gives
    /// its place. When nothing has it, the answer has the picture too, so that the next call can click there.
    pub fn find_or_text(&mut self, name: &str, usable: Usable, order: &[&str]) -> Result<Option<Control>, Stop> {
        self.s.text_at = Some(Instant::now() + seconds(ANYTHING));
        let found = self.find(name, usable, order, 5.0);
        self.s.text_at = None;
        if self.s.text.is_some() {
            return Ok(None);
        }
        match found {
            Err(Stop::Fail(why)) if why.starts_with("FAILED: no usable control") && self.pictures_miss(name) => {
                let next = match (settings::learning(), name.trim()) {
                    (Ok(()), name) => format!("take \"{name}=X,Y\" as the name: the step goes there, and later \"{name}\" is enough"),
                    _ => "take its place \"X,Y\" as the name".into(),
                };
                fail(format!("{why}. If the picture shows it, {next}"))
            }
            found => found.map(Some),
        }
    }

    /// Gives the caller a picture when nothing in an app has the name, not even a control that is out of use.
    fn pictures_miss(&mut self, name: &str) -> bool {
        let browser = self.windows().is_ok_and(|windows| windows.iter().any(|window| is_chrome(*window)));
        let has_it = |every: Vec<Control>| every.iter().any(|c| !is_window(c));
        !browser && !self.called(&[name.trim(), unprinted(name)], false, true, true).map_or(true, has_it) && self.look().is_ok()
    }

    /// Takes the one button with this name that the app lets nobody press by UI Automation: it is clicked at the place that the app gives it.
    /// Some apps name all that they have in each of their windows. Then the button belongs to the first window that shows its place.
    pub fn takes_mute(&mut self, said: &str, every: &[Control]) -> Result<bool, Stop> {
        // WPF asks Windows where the mouse is, and that is the one of the user
        let fits =
            |c: &&Control| norm(&c.name) == norm(said) && c.is_mute() && !c.offscreen() && !is_chromium(c.window) && !is_wpf(c.window);
        let (None, Some(_)) = (&self.s.text, self.s.text_at) else { return Ok(false) };
        let same: Vec<&Control> = every.iter().filter(fits).collect();
        if same.iter().any(|c| c.kind != same[0].kind || c.rect() != same[0].rect()) {
            return Ok(false);
        }
        let shows = |c: &&&Control| c.rect().is_some_and(|rect| takes_click(c.window, middle(rect), said));
        let front = if same.len() > 1 { self.drawn_windows()? } else { Vec::new() };
        let place = |c: &&&Control| front.iter().position(|window| *window == c.window).unwrap_or(usize::MAX);
        let Some(c) = same.iter().filter(shows).min_by_key(place) else { return Ok(false) };
        let c = &c.whole()?; // the look can be from before a change, and the place counts
        if !fits(&c) {
            return Ok(false);
        }
        let Some(spot) = c.rect().map(middle).filter(|spot| takes_click(c.window, *spot, said)).filter(|_| in_use(c.window)) else {
            return Ok(false);
        };
        self.may_use(c)?;
        self.take_control(c, spot);
        Ok(true)
    }

    /// The step goes on with the place of this control.
    pub fn take_control(&mut self, c: &Control, spot: [i32; 2]) {
        self.take_text(c.window, spot, format!("{} {} at {}", c.kind, c.quoted(), in_picture(c.window, spot)));
        self.uses(c); // and not the text, for the steps that are kept
    }

    /// Looks for the name in the pictures of the windows, when it is time for that. A control that has the name wins, also one that is out of use.
    /// `every`: a complete look that has found no control for the step. Then the time has come, except where a list can have the row out of sight.
    pub fn sees_text(&mut self, said: &str, every: Option<&[Control]>) -> Result<bool, Stop> {
        let now = self.s.text_at.is_some_and(|at| every.is_some() || Instant::now() >= at);
        if !now {
            return Ok(false);
        }
        let began = Instant::now();
        for window in self.drawn_windows()? {
            let waits = |every: &[Control]| {
                is_chromium(window) || every.iter().any(|c| c.window == window && (c.is_row() || LISTS.contains(&c.kind)))
            };
            // WPF asks Windows where the mouse is, and that is the one of the user
            if is_wpf(window) || !in_use(window) || every.is_some_and(waits) {
                continue;
            }
            if self.text_on(window, said, every)? {
                return Ok(true);
            }
        }
        if every.is_none() {
            self.s.text_at = Some(next_look(began));
        }
        Ok(false)
    }

    /// The same for one window. `every`: the controls in it, when they were read just now.
    fn text_on(&mut self, window: isize, said: &str, every: Option<&[Control]>) -> Result<bool, Stop> {
        if printed(said).is_some_and(|(kind, _)| !kind.is_empty()) {
            return Ok(false);
        }
        let mut names = vec![(unprinted(said), None)];
        names.extend(nth(said).map(|(name, n)| (unprinted(name), Some(n))));
        let fits = |line: &Line| names.iter().any(|(name, _)| !line.hits(name).is_empty());
        let lines = self.drawn_lines(window, &fits, every).unwrap_or_default();
        for (name, n) in &names {
            let mut hits: Vec<_> = lines.iter().flat_map(|line| line.hits(name)).map(|(place, same)| (middle(place), same)).collect();
            hits.retain(|(spot, _)| takes_click(window, *spot, name));
            if hits.is_empty() {
                continue;
            }
            let has_it = |controls: &[Control]| controls.iter().any(|c| norm(&c.name) == norm(name) && !is_window(c) && !c.is_mute());
            if match every {
                Some(every) => has_it(every),
                None => has_it(&self.called(&[name], false, true, false)?),
            } {
                continue;
            }
            // "VIEW" in a row of menus, and not the hint "View" that the program shows under them
            let best = hits.iter().map(|(_, same)| *same).max();
            let mut like_it = hits.iter().filter(|(_, same)| Some(*same) == best);
            let hit = match (n, like_it.next(), like_it.next()) {
                (Some(n), ..) => n.checked_sub(1).and_then(|n| hits.get(n)),
                (None, one, None) => one,
                _ => {
                    let line = |(i, (spot, _)): (usize, &([i32; 2], [bool; 2]))| {
                        format!("\n  \"{name}#{}\" at {}", i + 1, in_picture(window, *spot))
                    };
                    let lines: String = hits.iter().enumerate().take(30).map(line).collect();
                    return fail(format!(
                        "FAILED: no control is called {0}, and the window shows this text {1} times; take one with its number as the name, for example \"{name}#1\":{lines}",
                        quote(name, 90),
                        hits.len()
                    ));
                }
            };
            if let Some((spot, _)) = hit {
                self.take_text(window, *spot, format!("the text {} at {}{MARK}", quote(name, 90), in_picture(window, *spot)));
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn take_text(&mut self, window: isize, spot: [i32; 2], label: String) {
        self.s.text = Some(Text { window, spot, label });
        self.run.uses("Text", "");
        self.show_rect([spot[0] - 6, spot[1] - 6, spot[0] + 6, spot[1] + 6], false);
    }

    /// What the output calls the place of a step.
    pub fn place_name(&self, name: &str) -> String {
        self.s.text.as_ref().map_or_else(|| name.trim().into(), |text| text.label.clone())
    }

    /// The lines in the pictures of the windows that name few controls. None when there is no such window.
    pub fn drawn_names(&mut self, texts: &[&str]) -> Option<Vec<String>> {
        let mut windows = self.drawn_windows().ok()?;
        windows.retain(|window| answers(*window) && names_few(*window).unwrap_or(false));
        let fits = |line: &Line| texts.iter().any(|text| awaited(text, &line.text()));
        let lines = windows.iter().filter_map(|window| self.drawn_lines(*window, &fits, None)).flatten().map(|line| line.text());
        (!windows.is_empty()).then(|| lines.collect())
    }

    /// Adds these lines to what a --wait sees, unless the controls have such a text. Returns whether it did.
    pub fn add_drawn(&mut self, names: &mut Vec<String>, texts: &[&str], seen: &mut Seen) -> bool {
        if !names.is_empty() {
            *seen = Seen { next: None, lines: Vec::new() };
        }
        if seen.next.is_some_and(|next| Instant::now() >= next) {
            let began = Instant::now();
            let lines = self.drawn_names(texts);
            // a window that names its controls is not asked again so soon: another one can come
            seen.next = Some(if lines.is_some() { next_look(began) } else { began + seconds(3.0) });
            seen.lines = lines.unwrap_or_default();
        }
        names.extend_from_slice(&seen.lines);
        !seen.lines.is_empty()
    }

    /// For --read: the lines in the pictures of all windows.
    pub fn drawn_text(&mut self, start: &str) -> Result<String, Stop> {
        let fits = |line: &Line| norm(&line.text()).contains(&norm(start));
        let windows = self.drawn_windows()?;
        Ok(windows.iter().filter_map(|window| self.drawn_lines(*window, &fits, None)).flatten().map(|line| line.text() + "\n").collect())
    }

    /// For --list: the lines in the pictures that have this text, each with its place.
    pub fn list_drawn(&mut self, text: &str) -> Result<(), Stop> {
        let fits = |line: &Line| norm(&line.text()).contains(&norm(unprinted(text)));
        let mut out = String::new();
        for window in self.drawn_windows()? {
            for line in self.drawn_lines(window, &fits, None).unwrap_or_default().iter().filter(|line| !line.0.is_empty() && fits(line)) {
                out += &format!("\n  {} at {}", quote(&line.text(), 120), in_picture(window, middle(Line::place(&line.0))));
            }
        }
        if !out.is_empty() {
            self.run.say(&format!("read from the picture, so it can have mistakes:{out}"));
        }
        Ok(())
    }
}

/// A place of the screen as "X,Y" in the picture that --look makes of this window.
pub fn in_picture(window: isize, [x, y]: [i32; 2]) -> String {
    let r = win::rect(window);
    let scale = scale(r.right - r.left, r.bottom - r.top);
    let at = |n: i32, start: i32| ((n - start) as f64 * scale).round();
    format!("{},{}", at(x, r.left), at(y, r.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_run_of_whole_words() {
        let words = ["Save", "All", "Files", "Save", "all"].iter().enumerate();
        let line = Line(words.map(|(i, word)| (word.to_string(), [i as i32 * 50, 10, i as i32 * 50 + 40, 20])).collect());
        assert_eq!(line.hits("save  ALL"), [([0, 10, 90, 20], [false; 2]), ([150, 10, 240, 20], [false; 2])]);
        assert_eq!(line.hits("Save all files save all"), [([0, 10, 240, 20], [false, true])]);
        assert_eq!(line.hits("Save all"), [([0, 10, 90, 20], [false; 2]), ([150, 10, 240, 20], [true, false])]);
        for name in ["Sav", "Files all", "all file", ""] {
            assert!(line.hits(name).is_empty(), "{name}");
        }
    }
}
