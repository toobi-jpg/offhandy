//! A place in the picture of an app that a step has given a name, --click "Layers=306,41". places.md has it for each app: where it is, and how
//! light the parts around it are. A later --click Layers goes there without a picture, but only while the window looks the same at that place.

use super::desk::{is_chrome, minimized};
use super::place::{is_wpf, takes_click};
use super::steps::in_use;
use super::uia::Control;
use super::words::{in_picture, is_window};
use super::App;
use crate::engine::notes;
use crate::engine::run::Stop;
use crate::engine::store;
use crate::engine::text::{norm, one_line, quote, without_addresses};
use crate::settings;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::RECT;

const HEAD: &str = "# Places in apps, each with its name. Written by offhandy --click \"NAME=X,Y\".\n";
/// Bytes for one app, about 60 places.
const MOST: usize = 20_000;
/// The cells around a place, in each row and in each column, and the pixels on each side of one: too coarse to read a text in it, and fine enough
/// to tell the signs of a toolbar apart.
const CELLS: i32 = 12;
const CELL: i32 = 3;
/// With less contrast there is nothing to know a place by.
const FLAT: i32 = 16;

/// A place as it is stored: its name, its distance from the nearest corner, and its cells.
type Stored = (String, [i32; 2], Vec<u8>);

pub fn file(home: &Path) -> PathBuf {
    home.join("places.md")
}

fn stored(file: &Path, topic: &str) -> Vec<Stored> {
    let read = |line: &String| {
        let (name, rest) = line.strip_prefix("- ")?.rsplit_once(": ")?;
        let (at, cells) = rest.split_once(' ')?;
        let (x, y) = at.split_once(',')?;
        let hex = cells.split(' ').next()?;
        let cells: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
        let at = [x.parse::<i16>().ok()?.into(), y.parse::<i16>().ok()?.into()];
        Some((name.to_string(), at, cells.filter(|cells| cells.len() == (CELLS * CELLS) as usize)?))
    };
    let lines: Vec<String> = store::read(file).unwrap_or_default().lines().map(str::to_string).collect();
    store::part(&lines, &format!("## {}", one_line(topic)))
        .map_or(Vec::new(), |(from, to)| lines[from..to].iter().filter_map(read).collect())
}

/// The names of the places in an app.
pub fn names(file: &Path, topic: &str) -> Vec<String> {
    stored(file, topic).into_iter().map(|(name, ..)| name).collect()
}

/// Returns whether there was such a place.
pub fn forget(file: &Path, topic: &str, name: &str) -> bool {
    let known = names(file, topic).into_iter().filter(|known| norm(known) == norm(&quote(name.trim(), 200)));
    known.filter(|name| notes::put(file, HEAD, MOST, topic, name, "") == Ok(true)).count() > 0
}

/// A place counted from the nearest corner, below 0 from the right or the bottom: most of what a window draws stays there when its size changes.
fn from_corner(at: i32, size: i32) -> i32 {
    if at < size / 2 {
        at
    } else {
        at - size
    }
}

fn in_window(at: i32, size: i32) -> i32 {
    if at < 0 {
        at + size
    } else {
        at
    }
}

fn size_of(r: RECT) -> [i32; 2] {
    [r.right - r.left, r.bottom - r.top]
}

/// How light each cell around a place is.
fn cells(bits: &[u8], [w, h]: [i32; 2], [x, y]: [i32; 2]) -> Vec<u8> {
    let light = |x: i32, y: i32| {
        let at = (y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize * 4;
        bits[at..at + 3].iter().map(|part| i32::from(*part)).sum::<i32>() / 3
    };
    let (left, top, area) = (x - CELLS * CELL / 2, y - CELLS * CELL / 2, CELL * CELL);
    let cell = |i: i32| {
        let (x, y) = (left + i % CELLS * CELL, top + i / CELLS * CELL);
        ((0..area).map(|n| light(x + n % CELL, y + n / CELL)).sum::<i32>() / area) as u8
    };
    (0..CELLS * CELLS).map(cell).collect()
}

fn contrast(cells: &[u8]) -> i32 {
    i32::from(*cells.iter().max().unwrap_or(&0)) - i32::from(*cells.iter().min().unwrap_or(&0))
}

/// Whether the same thing is there. What lights up under the mouse changes a whole button by the same amount, and a text cursor that blinks only
/// a narrow strip.
fn alike(old: &[u8], new: &[u8]) -> bool {
    let differs: Vec<i32> = old.iter().zip(new).map(|(old, new)| i32::from(*new) - i32::from(*old)).collect();
    let column = |i: usize| i as i32 % CELLS;
    let inner = |i: &usize| [column(*i), *i as i32 / CELLS].iter().all(|n| (CELLS / 4..CELLS * 3 / 4).contains(n));
    let mut middle: Vec<i32> = (0..differs.len()).filter(inner).map(|i| differs[i]).collect();
    middle.sort_unstable();
    let lit = middle[middle.len() / 2].clamp(-40, 40);
    let most = (contrast(old) / 5).max(8);
    let other = || (0..differs.len()).filter(|i| differs[*i].abs() > most && (differs[*i] - lit).abs() > most).map(column);
    contrast(new) * 2 >= contrast(old) && other().max().unwrap_or(0) - other().min().unwrap_or(0) < 2
}

impl App<'_, '_> {
    /// The line for a place, as it looks before the step. An error says why it is not remembered.
    pub fn line_of_place(&self, name: &str, window: isize, [x, y]: [i32; 2]) -> Result<String, String> {
        settings::learning()?;
        if is_chrome(window) || is_wpf(window) {
            return Err("no later step finds one in this window".into());
        }
        if without_addresses(name) != one_line(name) {
            return Err("its name holds an address".into());
        }
        let half = CELLS * CELL / 2;
        let secrets = self.secrets(window, None).ok_or("the window does not answer")?;
        if secrets.iter().any(|s| s[0] < x + half && x - half < s[2] && s[1] < y + half && y - half < s[3]) {
            return Err("a password field is there".into());
        }
        let (r, bits) = self.whole_picture(window).map_err(|stop| stop.text())?;
        let ([w, h], at) = (size_of(r), [x - r.left, y - r.top]);
        let cells = cells(&bits, [w, h], at);
        if contrast(&cells) < FLAT {
            return Err("the window is empty there, so nothing would tell whether it is still the same".into());
        }
        let hex: String = cells.iter().map(|cell| format!("{cell:02x}")).collect();
        Ok(format!("{},{} {hex}", from_corner(at[0], w), from_corner(at[1], h)))
    }

    /// After a step that has worked at a place with a name.
    pub fn keep_place(&mut self, name: &str, line: Result<String, String>) {
        let changed = self.settle().unwrap_or(false);
        let (topic, name) = (one_line(&self.topic()), quote(name, 200));
        let line = line.and_then(|line| if changed { Ok(line) } else { Err("nothing has changed after the step".into()) });
        let kept = line.and_then(|line| notes::put(&file(&self.run.engine.home), HEAD, MOST, &topic, &name, &line));
        self.run.say(&match kept {
            Ok(_) => format!("remembered: from now on the name {name} alone means this place in {topic}"),
            Err(why) => format!("note: the place {name} is not remembered: {why}"),
        });
    }

    /// Takes the remembered place with this name, when the window still looks the same there. Any control that has the name wins, also one that is
    /// out of use or in a long list. `every`: a complete look.
    pub fn takes_place(&mut self, said: &str, every: &[Control]) -> Result<bool, Stop> {
        let has_it = |c: &Control| norm(&c.name) == norm(said) && !is_window(c) && !c.is_mute();
        if self.s.text_at.is_none() || every.iter().any(has_it) || settings::learning().is_err() {
            return Ok(false);
        }
        let (topic, name) = (self.topic(), norm(&quote(said.trim(), 200)));
        let last = stored(&file(&self.run.engine.home), &topic).into_iter().rev().find(|(known, ..)| norm(known) == name);
        let Some((_, at, old)) = last else { return Ok(false) };
        if self.known_row(said)?.is_some() {
            return Ok(false);
        }
        for window in self.drawn_windows()? {
            if is_chrome(window) || is_wpf(window) || minimized(window) || !in_use(window) {
                continue;
            }
            let Ok((r, bits)) = self.whole_picture(window) else { continue };
            let [w, h] = size_of(r);
            let at = [in_window(at[0], w), in_window(at[1], h)];
            let spot = [r.left + at[0], r.top + at[1]];
            if alike(&old, &cells(&bits, [w, h], at)) && takes_click(window, spot, said) {
                self.take_text(window, spot, format!("the remembered place {} at {}", quote(said, 90), in_picture(window, spot)));
                self.run.uses("Place", "");
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells in the middle of a window of 60 x 60 pixels, each as light as `light` says.
    fn drawn(light: impl Fn(i32, i32) -> u8) -> Vec<u8> {
        cells(&(0..3600).flat_map(|i| [light(i % 60, i / 60); 4]).collect::<Vec<_>>(), [60, 60], [30, 30])
    }

    #[test]
    fn a_place_is_known_by_what_is_around_it() {
        let ring = |x: i32, y: i32| (36..64).contains(&((x - 30) * (x - 30) + (y - 30) * (y - 30)));
        let cross = |x: i32, y: i32| (x - y).abs() < 2 && (22..38).contains(&x) || (x + y - 60).abs() < 2 && (22..38).contains(&x);
        let sign = |on: bool| if on { 30 } else { 220 };
        let old = drawn(|x, y| sign(ring(x, y)));
        assert!(contrast(&old) >= FLAT && alike(&old, &old));
        let button = |x: i32, y: i32| (18..42).contains(&x) && (18..42).contains(&y);
        assert!(alike(&old, &drawn(|x, y| sign(ring(x, y)) + if button(x, y) { 25 } else { 0 })), "it lights up");
        assert!(alike(&old, &drawn(|x, y| sign(ring(x, y)) - 6)), "slightly other colours");
        assert!(alike(&old, &drawn(|x, y| sign(ring(x, y) || (33..35).contains(&x) && (20..40).contains(&y)))), "a text cursor");
        assert!(!alike(&old, &drawn(|x, y| sign(cross(x, y)))), "another sign");
        assert!(!alike(&old, &drawn(|x, y| sign(ring(x - 6, y)))), "it has moved");
        assert!(!alike(&old, &drawn(|_, _| 220)) && contrast(&drawn(|_, _| 220)) < FLAT, "nothing");
    }

    #[test]
    fn a_place_keeps_its_distance_from_the_nearest_corner() {
        for (at, stored, later) in [(0, 0, 0), (306, 306, 306), (499, 499, 499), (500, -500, 300), (980, -20, 780), (999, -1, 799)] {
            assert_eq!((from_corner(at, 1000), in_window(stored, 1000), in_window(stored, 800)), (stored, at, later));
        }
    }

    #[test]
    fn a_name_has_one_place_in_an_app() {
        let folder = std::env::temp_dir().join(format!("offhandy-places-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, hex) = (file(&folder), "0a".repeat((CELLS * CELLS) as usize));
        for (name, line) in [("A", "1,2"), ("A: B", "3,-4"), ("A", "5,6"), ("C", "x,1"), ("D", "99999999999,1")] {
            notes::put(&file, HEAD, MOST, "paint", &quote(name, 200), &format!("{line} {hex}")).unwrap();
        }
        let there: Vec<_> = stored(&file, "paint").into_iter().map(|(name, at, cells)| (name, at, cells[0])).collect();
        assert_eq!(there, [("\"A: B\"".to_string(), [3, -4], 10), ("\"A\"".to_string(), [5, 6], 10)]);
        forget(&file, "paint", "a: b");
        assert!(names(&file, "paint") == ["\"A\""] && names(&file, "other").is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
