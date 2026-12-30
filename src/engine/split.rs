//! A window of a job stands beside the windows of the user and not over them: these make room on that screen, and get it back when no window of a
//! job stands there any more. Nothing here activates a window, and `SPLITS` is never locked while a window is asked or moved.

use crate::engine::app::browsers;
use crate::engine::app::desk::{
    self, answers, can_be_sized, cloaked, has_bar, is_desktop, is_main, is_shown, maximized, minimized, normal_place, placement,
    points_in_sight, shares_front, stand_at, topmost, windows,
};
use crate::engine::args::Where;
use crate::engine::watch;
use crate::engine::win::{self, process_of, Screen, Spot};
use crate::hands::apps::has_more_rights;
use std::mem::take;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED};

/// Left, top, right, bottom.
type Area = [i32; 4];

/// Windows that stand side by side overlap by so many pixels at most: each has a frame that nobody sees, also over the edge of the screen when it
/// is maximized.
const FRAMES: i32 = 40;
/// With fewer of its 49 points in sight, only a rest of a window looks out from behind the others.
const IN_SIGHT: usize = 5;
/// So many pixels of a page without scaling. In a smaller window many sites change to their layout for a tablet.
const PAGE: f64 = 1024.0;

// ---------------------------------------------------------------- where everything stands

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Its size can change.
    Sizes,
    /// It can only move.
    Fixed,
    /// It fills the whole screen, as a film or a game does.
    Fills,
}

fn area(r: RECT) -> Area {
    [r.left, r.top, r.right, r.bottom]
}

fn rect([left, top, right, bottom]: Area) -> RECT {
    RECT { left, top, right, bottom }
}

/// The width and the height that both have in common.
fn common(a: Area, b: Area) -> [i32; 2] {
    [a[2].min(b[2]) - a[0].max(b[0]), a[3].min(b[3]) - a[1].max(b[1])].map(|side| side.max(0))
}

fn size(a: Area) -> [i32; 2] {
    common(a, a)
}

fn covers(a: Area, b: Area) -> bool {
    common(a, b).iter().all(|side| *side > FRAMES)
}

/// Whether the most of the window stands in this part, or fills the most of it.
fn stands_in(window: Area, part: Area) -> bool {
    let pixels = |[w, h]: [i32; 2]| i64::from(w) * i64::from(h);
    2 * pixels(common(window, part)) >= pixels(size(window)).min(pixels(size(part)))
}

/// The place of a job when nobody has to make room: 2/3 of the width, and not down to the bottom, so that something of the other windows stays in
/// sight there.
fn usual([left, top, right, bottom]: Area) -> Area {
    let (w, h) = ((right - left) * 2 / 3, (bottom - top) * 17 / 20);
    [right - w - 16, top + 16, right - 16, top + 16 + h]
}

/// Splits a screen: the right part is for the job, and the windows of the user, from the front to the back, get these places in the left part. None
/// for one that stays where it is, and for all when one of them cannot share the screen.
fn share([left, top, right, bottom]: Area, scale: f64, windows: &[(Area, Kind)]) -> Option<(Area, Vec<Option<Area>>)> {
    if windows.iter().any(|(_, kind)| *kind == Kind::Fills) {
        return None;
    }
    let width = right - left;
    let edge = right - ((PAGE * scale) as i32).max(width / 2).min(width * 2 / 3);
    let part = [edge, top, right, bottom];
    let fits = |(place, kind): (Area, Kind)| {
        let [w, h] = size(place);
        kind == Kind::Sizes || w <= edge - left && h <= bottom - top
    };
    let mut places = vec![None; windows.len()];
    let mut some: Vec<usize> = (0..windows.len()).filter(|i| fits(windows[*i])).collect();
    // one that comes to the left would cover those that stand there, so they share it with it
    some.sort_by_key(|i| !covers(windows[*i].0, part));
    some.truncate(3);
    if some.first().is_some_and(|i| covers(windows[*i].0, part)) {
        let high = (bottom - top) / some.len() as i32;
        for (n, i) in some.into_iter().enumerate() {
            let ((place, kind), y) = (windows[i], top + n as i32 * high);
            places[i] = Some(if kind == Kind::Sizes {
                [left, y, edge, y + high]
            } else {
                let ([w, h], y) = (size(place), y.min(bottom - size(place)[1]));
                [left, y, left + w, y + h]
            });
        }
    }
    Some((part, places))
}

// ---------------------------------------------------------------- the windows of the user

/// Whether the user sees this window fill the whole screen, and it is not only maximized.
fn fills(window: isize, screen: &Screen) -> bool {
    let whole = area(screen.whole);
    common(area(win::rect(window)), whole) == size(whole)
        && !(maximized(window) && has_bar(window))
        && !is_desktop(window)
        && is_main(window)
        && !cloaked(window)
        && points_in_sight(window) >= IN_SIGHT
}

/// None for a window that is none of the user, and for one that a job cannot cover or that is no usual one.
fn kind(window: isize, screen: &Screen) -> Option<Kind> {
    if fills(window, screen) {
        return Some(Kind::Fills);
    }
    let counts = has_bar(window) && is_main(window) && !topmost(window) && !cloaked(window);
    let of_user = counts && !watch::is_of_job(window) && !is_shown(window) && !is_brought(window);
    of_user.then(|| if can_be_sized(window) { Kind::Sizes } else { Kind::Fixed })
}

/// Whether --front has put this window into the part for jobs, and it stands only there. When the user makes it larger, it is one of theirs again.
fn is_brought(window: isize) -> bool {
    let (one, place) = ((window, process_of(window)), area(win::rect(window)));
    let only_there = |split: &Split| {
        let [left, top, _, bottom] = split.work;
        covers(place, split.part) && !covers(place, [left, top, split.part[0], bottom])
    };
    SPLITS.lock().unwrap().iter().any(|split| split.brought.contains(&one) && only_there(split))
}

/// What the user sees on this screen, from the front to the back, without `but`.
fn in_sight(screen: &Screen, but: isize) -> (Vec<isize>, Vec<(Area, Kind)>) {
    let all = windows(&[]).into_iter().filter(|w| *w != but).map(|w| (w, area(win::rect(w))));
    let here = all.filter(|(_, place)| stands_in(*place, area(screen.work)));
    let known = here.filter_map(|(w, place)| Some((w, (place, kind(w, screen)?))));
    known.filter(|(w, _)| points_in_sight(*w) >= IN_SIGHT).unzip()
}

/// Whether nothing may move this window now: the user holds a button of the mouse there, a job acts in it, it hangs, or Windows does not allow it.
fn is_held(window: isize) -> bool {
    watch::clicks() && shares_front(window) || watch::is_in_use(window) || has_more_rights(window) || !answers(window)
}

/// A window of the user that has made room.
#[derive(Clone, Copy)]
struct Moved {
    window: isize,
    pid: u32,
    was: (WINDOWPLACEMENT, RECT),
    /// Where it stands now. Somewhere else it is because the user wants it so.
    place: Area,
}

impl Moved {
    /// Also while a job has taken it to its own part.
    fn stands(&self) -> bool {
        let (window, now) = (self.window, area(win::rect(self.window)));
        let there = !minimized(window) && !maximized(window) && now.iter().zip(self.place).all(|(now, put)| (now - put).abs() < 50);
        process_of(window) == self.pid && (there || is_shown(window))
    }

    /// False when it cannot go back now.
    fn go_back(&self) -> bool {
        !is_shown(self.window) && !is_held(self.window) && {
            desk::move_back(self.window, self.was.0, self.was.1);
            true
        }
    }
}

// ---------------------------------------------------------------- the split

/// A screen that is split now.
struct Split {
    /// The whole screen without the taskbar.
    work: Area,
    /// The part for the windows of jobs.
    part: Area,
    scale: f64,
    moved: Vec<Moved>,
    /// The windows that --front has put into that part, with their processes. The other ones there are known by their jobs.
    brought: Vec<(isize, u32)>,
    /// Each `Room` has one too.
    comes: Arc<()>,
    /// `tidy` finds out whether it is over.
    ends: bool,
}

static SPLITS: Mutex<Vec<Split>> = Mutex::new(Vec::new());

/// The place for a window of a job. As long as somebody has this, the window is on its way, and the split stays.
pub struct Room {
    pub spot: Spot,
    _comes: Arc<()>,
}

impl From<Spot> for Room {
    fn from(spot: Spot) -> Room {
        Room { spot, _comes: Arc::default() }
    }
}

impl Split {
    fn room(&self) -> Room {
        Room { spot: spot_in(self.part, self.scale), _comes: self.comes.clone() }
    }
}

fn spot_in(place: Area, scale: f64) -> Spot {
    let ([x, y, ..], [w, h]) = (place, size(place));
    Spot { x, y, w, h, scale }
}

/// Where the run that began last puts its windows: a page can open one by itself, and then nobody knows its run.
pub static LAST: Mutex<Where> = Mutex::new(Where::Auto);

/// The screen on which the user watches a job, or None when it stays behind their windows.
fn screen_for(place: Where) -> Option<Screen> {
    match place {
        Where::Auto => Screen::side(),
        Where::Background => None,
        Where::Front => Screen::side().or_else(Screen::first),
    }
}

/// Where the user can watch the window of a job. None when there is no such place, or while something fills a whole screen. Nothing moves.
pub fn spot(place: Where) -> Option<Spot> {
    let screen = screen_for(place)?;
    if windows(&[]).into_iter().any(|w| fills(w, &screen)) {
        return None;
    }
    let work = area(screen.work);
    let part = SPLITS.lock().unwrap().iter().find(|split| split.work == work).map(|split| split.part);
    Some(spot_in(part.unwrap_or_else(|| usual(work)), screen.scale))
}

/// The same for a window that goes there now, 0 for one that is not open yet: the windows of the user that it would cover make room.
pub fn make_room(window: isize, place: Where) -> Option<Room> {
    let screen = screen_for(place)?;
    let (work, there) = (area(screen.work), split_of(&screen));
    let (seen, kinds) = in_sight(&screen, window);
    let (part, places) = share(work, screen.scale, &kinds)?;
    if there.is_some() {
        return there;
    }
    if !kinds.iter().any(|(place, _)| covers(*place, usual(work))) {
        return Some(spot_in(usual(work), screen.scale).into());
    }
    Some(begin(&screen, part, seen.into_iter().zip(places)))
}

/// For --front: `window` would cover the one that the user has in `front`, so the two share that screen.
pub fn for_front(window: isize, front: isize) {
    if window == front {
        return;
    }
    let screen = Screen::at(win::rect(front));
    let there = split_of(&screen); // before the look at the window in front, because it can be going back just now
    let place = area(win::rect(front));
    if !covers(comes_to(window), place) || has_more_rights(window) || !answers(window) {
        return;
    }
    let room = || {
        let Some(room) = there else {
            let (part, places) = share(area(screen.work), screen.scale, &[(place, kind(front, &screen)?)])?;
            return Some(begin(&screen, part, [front].into_iter().zip(places)));
        };
        // the one in front can have come after the split
        let (seen, kinds) = in_sight(&screen, window);
        let (_, places) = share(area(screen.work), screen.scale, &kinds)?;
        give_way(area(screen.work), seen.into_iter().zip(places));
        Some(room)
    };
    let Some(Room { mut spot, _comes }) = room() else { return };
    if !can_be_sized(window) {
        let [w, h] = size(comes_to(window));
        spot = Spot { x: spot.x + spot.w - w, w, h, ..spot };
    }
    for split in SPLITS.lock().unwrap().iter_mut().filter(|split| split.work == area(screen.work)) {
        split.brought.push((window, process_of(window)));
    }
    let _ = browsers::of_job(window, || {
        stand_at(window, spot);
        Ok(String::new())
    });
}

/// Where the window stands, or will when it comes up from minimized.
fn comes_to(window: isize) -> Area {
    if !minimized(window) {
        return area(win::rect(window));
    }
    let place = normal_place(window);
    let whole = placement(window).flags & WPF_RESTORETOMAXIMIZED != 0;
    area(if whole { Screen::at(place).work } else { place })
}

/// The room in a screen that is split already.
fn split_of(screen: &Screen) -> Option<Room> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let splits = SPLITS.lock().unwrap();
        let split = splits.iter().find(|split| split.work == area(screen.work))?;
        if !split.ends || Instant::now() > end {
            return Some(split.room());
        }
        drop(splits);
        sleep(Duration::from_millis(5)); // the windows of the user are just going back
    }
}

fn begin(screen: &Screen, part: Area, places: impl Iterator<Item = (isize, Option<Area>)>) -> Room {
    let work = area(screen.work);
    let mut splits = SPLITS.lock().unwrap();
    if let Some(split) = splits.iter().find(|split| split.work == work) {
        return split.room(); // another session was faster
    }
    let split = Split { work, part, scale: screen.scale, moved: Vec::new(), brought: Vec::new(), comes: Arc::default(), ends: false };
    let room = split.room();
    splits.push(split);
    drop(splits);
    give_way(work, places);
    room
}

/// These windows of the user go to their places in the left part of a screen that is split.
fn give_way(work: Area, places: impl Iterator<Item = (isize, Option<Area>)>) {
    let note = |moved: Moved| {
        for split in SPLITS.lock().unwrap().iter_mut().filter(|split| split.work == work) {
            split.moved.retain(|other| other.window != moved.window);
            split.moved.push(moved);
        }
    };
    for (window, place) in places.filter_map(|(window, place)| Some((window, place?))) {
        if is_held(window) {
            continue;
        }
        let splits = SPLITS.lock().unwrap();
        let before =
            splits.iter().filter(|split| split.work == work).flat_map(|split| &split.moved).find(|one| one.window == window).copied();
        drop(splits);
        // one that has made room already goes back to where it was before that
        let was = before.filter(Moved::stands).map_or_else(|| (placement(window), win::rect(window)), |one| one.was);
        let moved = Moved { window, pid: process_of(window), was, place };
        note(moved); // before it moves: one that begins to hang now can do it later
        if desk::move_to(window, rect(place)) {
            note(Moved { place: area(win::rect(window)), ..moved }); // its program can set a least width
        }
    }
}

/// Gives the room back where no window of a job stands in its part any more, and forgets the windows that the user has changed. One that cannot go
/// back now gets its turn in a later call.
pub fn tidy() {
    let free = |split: &&mut Split| !split.ends && Arc::strong_count(&split.comes) == 1;
    let look = |split: &mut Split| {
        split.ends = true;
        (split.work, split.part, split.moved.clone(), split.brought.clone())
    };
    let all: Vec<_> = SPLITS.lock().unwrap().iter_mut().filter(free).map(look).collect();
    for (work, part, mut moved, brought) in all {
        let of_job = |w: isize| brought.contains(&(w, process_of(w))) || watch::is_of_job(w) || is_shown(w);
        let is_used = windows(&[]).into_iter().any(|w| !minimized(w) && stands_in(area(win::rect(w)), part) && of_job(w));
        moved.retain(|one| one.stands() && (is_used || !one.go_back()));
        SPLITS.lock().unwrap().retain_mut(|split| {
            if split.work != work {
                return true;
            }
            (split.ends, split.moved) = (false, take(&mut moved));
            is_used || !split.moved.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::Kind::{Fills, Fixed, Sizes};
    use super::*;

    const SCREEN: Area = [-1920, 0, 0, 1040];
    const LEFT: Area = [-1920, 0, -1024, 1040];
    const WHOLE: Area = [-1928, -8, 8, 1048];

    #[test]
    fn the_job_gets_a_page_or_half_but_not_more_than_two_thirds() {
        for (width, scale, wide) in [(1920, 1.0, 1024), (2560, 1.0, 1280), (3840, 2.0, 2048), (1280, 1.0, 853), (1920, 1.5, 1280)] {
            let (part, _) = share([0, 0, width, 1000], scale, &[]).unwrap();
            assert_eq!(part, [width - wide, 0, width, 1000], "{width} {scale}");
        }
    }

    #[test]
    fn up_to_three_windows_share_the_left_part() {
        let places = |windows: &[(Area, Kind)]| share(SCREEN, 1.0, windows).unwrap().1;
        let row = |from, to| Some([-1920, from, -1024, to]);
        assert_eq!(places(&[(WHOLE, Sizes)]), [Some(LEFT)]);
        assert_eq!(places(&[(WHOLE, Sizes); 2]), [row(0, 520), row(520, 1040)]);
        assert_eq!(places(&[(WHOLE, Sizes); 4]), [row(0, 346), row(346, 692), row(692, 1038), None]);
    }

    #[test]
    fn one_that_stands_on_the_left_is_not_covered_either() {
        let (left, right) = ([-1927, 0, -953, 1047], [-967, 0, 7, 1047]);
        let places = |windows: &[Area]| share(SCREEN, 1.0, &windows.iter().map(|r| (*r, Sizes)).collect::<Vec<_>>()).unwrap().1;
        assert_eq!(places(&[LEFT, right]), [Some([-1920, 520, -1024, 1040]), Some([-1920, 0, -1024, 520])]);
        assert_eq!(places(&[LEFT, LEFT]), [None, None]);
        assert_eq!(places(&[left]), [Some(LEFT)]);
        // the covered ones go first
        assert_eq!(places(&[LEFT, right, right, right])[0], None);
    }

    #[test]
    fn a_fixed_size_stays_as_it_is() {
        let place = |r: Area| share(SCREEN, 1.0, &[(r, Fixed)]).unwrap().1[0];
        assert_eq!(place([-900, 100, -300, 600]), Some([-1920, 0, -1320, 500]));
        assert_eq!(place([-1000, 100, -50, 600]), None);
        let two = share(SCREEN, 1.0, &[(WHOLE, Sizes), ([-900, 100, -300, 900], Fixed)]).unwrap().1;
        assert_eq!(two[1], Some([-1920, 240, -1320, 1040]), "it does not go over the edge");
    }

    #[test]
    fn nobody_shares_with_a_film() {
        assert!(share(SCREEN, 1.0, &[(WHOLE, Sizes), ([-1920, 0, 0, 1080], Fills)]).is_none());
    }

    #[test]
    fn frames_that_nobody_sees_cover_nothing() {
        assert!(!covers([-8, -8, 1928, 1048], SCREEN), "maximized on the next screen");
        assert!(!covers([-1927, 0, -1017, 1047], [-1024, 0, 0, 1040]) && covers(WHOLE, usual(SCREEN)));
        assert!(!covers([-1900, 700, -1300, 1000], usual(SCREEN)));
    }

    #[test]
    fn a_window_stands_in_the_part_until_the_most_of_it_has_left() {
        let part = [-1024, 0, 0, 1040];
        for (window, there) in [(part, true), (WHOLE, true), ([-984, 40, -400, 500], true), ([-1700, 0, -676, 1040], false), (LEFT, false)]
        {
            assert_eq!(stands_in(window, part), there, "{window:?}");
        }
    }
}
