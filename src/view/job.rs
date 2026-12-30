//! What the engine does in one window, and how the live view shows it.

use crate::view::art::{self, round, Art, Image, Look, DIM, INK, RED, RIPPLES};
use crate::view::hand::{self, Work};
use crate::view::text::Type;
use crate::view::window::{self, Layer, Monitor, Rect, BOX, CARD, CURSOR, HAND, LAYERS, RIPPLE};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::HWND;

const OLDER: usize = 3; // earlier steps in the open card
const KEPT: usize = 12; // steps of a job
const CALM: f64 = 5.0; // seconds: a longer wait is no work, so frame and cursor go away
const LEFT: f64 = 31.0; // where the words of the card begin
const NEVER: f64 = f64::NEG_INFINITY;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Run,
    Ok,
    Bad,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Outcome {
    Idle,
    Done,
    Stopped,
    Later,
}

impl Outcome {
    pub fn from(name: &str) -> Self {
        match name {
            "done" => Outcome::Done,
            "stopped" => Outcome::Stopped,
            "later" => Outcome::Later,
            _ => Outcome::Idle,
        }
    }
}

pub struct Step {
    id: u64, // n is only unique in one engine
    pub n: Value,
    kind: String,
    verb: String,
    text: String,
    start: f64,
    pub state: State,
    away: bool, // its control is outside the visible part
}

impl Step {
    pub fn new(n: Value, kind: &str, verb: &str, text: &str, now: f64) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let id = COUNT.fetch_add(1, Ordering::Relaxed);
        let (verb, text) = (clean(verb), clean(text));
        Step { id, n, kind: kind.to_string(), verb, text, start: now, state: State::Run, away: false }
    }

    pub fn say(&mut self, verb: &str, text: &str) {
        (self.verb, self.text) = (clean(verb), clean(text));
    }

    fn verb(&self) -> String {
        if self.verb.is_empty() {
            String::new()
        } else {
            format!("{} ", self.verb)
        }
    }

    /// The words of the step: its verb is quiet, the name of the control is bright. light goes from 0 to 1.
    fn write(&self, image: &mut Image, (x, y): (i32, i32), room: i32, s: f64, light: f64, types: &Type) {
        let size = round(12.5 * s);
        let (verb, text) = (types.ink(&self.verb(), size, false), types.ink(&self.text, size, true));
        let y = y + verb.top(round(20.0 * s) as f64 / 2.0 - size as f64 * 0.04);
        let bad = self.state == State::Bad;
        let mut left = 0;
        if !self.verb.is_empty() {
            image.paint(&verb.mask.cut(room, s), x, y, if bad { RED } else { DIM }, light);
            left = verb.mask.width;
        }
        if (room - left) as f64 > 12.0 * s {
            image.paint(&text.mask.cut(room - left, s), x + left, y, if bad { RED } else { INK }, light);
        }
    }
}

/// Without emoji, which Segoe UI does not have.
fn clean(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(300).filter(|&c| c < '\u{10000}').collect()
}

fn clock(seconds: f64) -> String {
    format!("{}:{:02}", seconds as i64 / 60, seconds as i64 % 60)
}

/// A number that glides to its goal.
struct Glide {
    now: f64,
    goal: f64,
    pace: f64,
}

impl Glide {
    fn new(pace: f64) -> Self {
        Glide { now: 0.0, goal: 0.0, pace }
    }

    /// Returns whether it still moves.
    fn go(&mut self, seconds: f64) -> bool {
        if self.now == self.goal {
            return false;
        }
        self.now += (self.goal - self.now) * (1.0 - (-seconds / self.pace).exp());
        if (self.goal - self.now).abs() < 0.004 {
            self.now = self.goal;
        }
        true
    }
}

type Point = (f64, f64);

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The way of the cursor to the control of a step. Places are relative to the window, which can move.
struct Way {
    step: u64,
    from: Point,
    to: Point,
    start: f64,
    length: f64,
    bend: f64,
    there: bool,
    home: bool, // back into the hand
    size: f64,  // of the cursor at its beginning
}

/// All that a picture of the card depends on besides the words of its older steps.
type Drawn = ([i32; 3], u32, String, Option<Outcome>, f64, Option<(State, String)>);

pub struct Job {
    pub window: HWND,
    pub parts: Vec<i64>, // the window and its menus and dialogs, as the engine names them; the last one is in use
    pub steps: VecDeque<Step>,
    pub listed: bool, // the user wants to see the steps on a card
    pub awake: bool,
    count: u32,
    layers: [Option<Layer>; LAYERS.len()],
    rested: Option<(f64, Outcome)>,
    note: Step,
    thinking: Step,
    done: Step,
    since: f64,
    worked: f64,

    frame: Option<Rect>, // of the window, when it is on a monitor
    monitor: Monitor,
    origin: (i32, i32),
    docked: bool,
    poll: f64,
    ticked: f64,
    pulse: f64,

    targets: VecDeque<(u64, Rect)>, // the controls that the cursor still has to visit
    way: Option<Way>,
    spot: Option<Point>,
    around: Option<Rect>,
    around_until: f64,
    drawn_around: Option<(Rect, f64)>,
    ripple: Option<(f64, Point)>,
    holds: bool,          // the hand has the cursor
    opened: f64,          // the hand, from 0 to 1
    perch: Option<Point>, // of the tip of the cursor in the hand, when the hand is there
    size: f64,            // of the cursor
    drawn_cursor: Option<(f64, f64)>,
    drawn_hand: Option<(f64, Work)>,
    drawn_frame: Option<(i32, i32, f64)>,

    light: Glide,
    cursor: Glide,
    boxed: Glide,
    card: Glide,
    slide: Glide,
    wide: Glide,
    open: Glide,
    seat: Glide, // 1: the hand sits on the window, 0: it is up and away
    drawn: Option<Drawn>,
    picture: Option<Image>,
    redraw: bool,
}

impl Job {
    pub fn new(now: f64) -> Self {
        let line = |text| Step::new(Value::Null, "note", "", text, now);
        Job {
            window: HWND::default(),
            parts: Vec::new(),
            steps: VecDeque::new(),
            listed: false,
            awake: false,
            count: 0,
            layers: Default::default(),
            rested: None,
            note: line(""),
            thinking: line("Thinking"),
            done: line("Done"),
            since: now,
            worked: 0.0,
            frame: None,
            monitor: window::leftmost(),
            origin: (0, 0),
            docked: false,
            poll: now,
            ticked: now - 0.016,
            pulse: NEVER,
            targets: VecDeque::new(),
            way: None,
            spot: None,
            around: None,
            around_until: 0.0,
            drawn_around: None,
            ripple: None,
            holds: true,
            opened: 0.0,
            perch: None,
            size: 1.0,
            drawn_cursor: None,
            drawn_hand: None,
            drawn_frame: None,
            light: Glide::new(0.16),
            cursor: Glide::new(0.09),
            boxed: Glide::new(0.06),
            card: Glide::new(0.08),
            slide: Glide::new(0.055),
            wide: Glide::new(0.06),
            open: Glide::new(0.07),
            seat: Glide::new(0.09),
            drawn: None,
            picture: None,
            redraw: false,
        }
    }

    fn layer(&mut self, index: usize) -> &mut Layer {
        self.layers[index].get_or_insert_with(|| Layer::new(LAYERS[index]))
    }

    fn hide(&mut self, indexes: impl IntoIterator<Item = usize>) {
        for index in indexes {
            if let Some(layer) = &mut self.layers[index] {
                layer.hide();
            }
        }
    }

    fn step(&self, id: u64) -> Option<&Step> {
        self.steps.iter().find(|step| step.id == id)
    }

    // ---------------------------------------------------------------- what the engine tells

    pub fn wake(&mut self, now: f64) {
        if !self.awake {
            (self.awake, self.worked, self.since) = (true, 0.0, now);
        } else if self.rested.is_some() {
            self.since = now;
        }
        self.rested = None;
    }

    pub fn add(&mut self, step: Step) {
        if self.steps.len() == KEPT {
            self.steps.pop_front();
        }
        self.steps.push_back(step);
    }

    pub fn begin(&mut self, step: Step, now: f64) {
        if !self.steps.is_empty() {
            self.slide.now = (self.slide.now + 1.0).min(2.0);
        }
        if matches!(step.kind.as_str(), "open" | "wait") {
            self.around_until = self.around_until.min(now + 0.25); // the page is changing
        }
        self.add(step);
        (self.count, self.pulse) = (self.count + 1, now);
    }

    pub fn rest(&mut self, outcome: Outcome, text: &str, now: f64) {
        if !self.awake {
            return;
        }
        if self.rested.is_none() {
            self.worked += now - self.since;
        }
        self.rested = Some((now, outcome));
        self.note = Step::new(Value::Null, "note", "", text, now);
        for step in self.steps.iter_mut().filter(|step| step.state == State::Run) {
            step.state = State::Ok;
        }
    }

    /// Puts the control of a step in the queue of the cursor.
    pub fn target(&mut self, at: usize, rect: [i32; 4], scrolled: bool) {
        let Some(window) = self.frame else { return };
        // a menu can be larger than its main window
        let part = self.parts.last().and_then(|&part| window::find(window::handle(part)));
        let window = part.map_or(window, |(frame, _)| frame);
        let (mut r, s, step) = (Rect::from(rect), self.monitor.scale, &mut self.steps[at]);
        if r.right.saturating_sub(r.left) > 2 && r.bottom.saturating_sub(r.top) > 2 {
            step.away = r.bottom <= window.top || r.top >= window.bottom || r.right <= window.left || r.left >= window.right;
            if step.away {
                // further up or down the page: the cursor goes to that edge, without a box
                let (x, y) = r.middle();
                let x = x.max(window.left as f64 + 30.0 * s).min(window.right as f64 - 40.0 * s) as i32;
                let y = y.max(window.top as f64 + 130.0 * s).min(window.bottom as f64 - 40.0 * s) as i32;
                r = [x - 2, y - 2, x + 2, y + 2].into();
            }
            // only the part of the control that the window shows
            r.left = r.left.max(window.left);
            r.top = r.top.max(window.top);
            r.right = r.right.min(window.right);
            r.bottom = r.bottom.min(window.bottom);
        }
        if r.right.saturating_sub(r.left) < 3 || r.bottom.saturating_sub(r.top) < 3 {
            return;
        }
        if scrolled {
            // the places from before are wrong now, so the cursor goes on from where it is
            self.targets.clear();
            (self.around, self.boxed.now) = (None, 0.0);
            if let (Some(way), Some(spot)) = (&mut self.way, self.spot) {
                (way.length, way.to) = (0.001, spot);
            }
        }
        let id = step.id;
        self.targets.retain(|target| target.0 != id);
        let r = r.moved(-self.origin.0, -self.origin.1);
        match (&mut self.way, &mut self.around) {
            (Some(way), Some(around)) if way.step == id => {
                // the page has moved it a little
                way.to.0 += (r.left - around.left) as f64;
                way.to.1 += (r.top - around.top) as f64;
                *around = r;
            }
            _ => self.targets.push_back((id, r)),
        }
    }

    // ---------------------------------------------------------------- where the window is

    /// Finds the window: its visible frame, its monitor and scale, and whether the user sees its title bar.
    pub fn locate(&mut self, now: f64) {
        let found = window::find(self.window);
        let frame = found.map(|(frame, _)| frame);
        self.poll = now + if frame != self.frame { 0.03 } else { 0.12 };
        self.frame = frame;
        self.monitor = found.map_or_else(window::leftmost, |(_, monitor)| monitor);
        self.docked = false;
        if let Some(frame) = frame {
            self.origin = (frame.left, frame.top);
            self.docked = window::title_in_sight(self.window, frame, self.monitor.scale);
            self.stack();
        }
    }

    fn stack(&self) {
        let shown = self.layers.iter().enumerate().filter_map(|(index, layer)| Some((index, layer.as_ref()?)));
        let mine: Vec<HWND> = shown
            .filter(|(index, layer)| layer.shown && (!matches!(*index, CARD | HAND) || self.docked))
            .map(|(_, layer)| layer.hwnd)
            .collect();
        window::stack(self.window, &mine);
    }

    // ---------------------------------------------------------------- frame, box and cursor

    fn draw_frame(&mut self, look: &Look, alpha: u8) {
        let Some(window) = self.frame.filter(|_| alpha > 0) else { return self.hide(0..4) };
        let (tile, pad, thick) = (&look.frame.tile, look.frame.pad, look.frame.pad + look.frame.corner);
        let (width, height) = (window.right - window.left + 2 * pad, window.bottom - window.top + 2 * pad);
        let fresh = self.drawn_frame != Some((width, height, look.s));
        self.drawn_frame = Some((width, height, look.s));
        let edges = [
            (0, 0, width, thick),
            (0, height - thick, width, height),
            (0, thick, thick, height - thick),
            (width - thick, thick, width, height - thick),
        ];
        for (index, edge) in edges.into_iter().enumerate() {
            let at = (window.left - pad + edge.0, window.top - pad + edge.1);
            let layer = self.layer(index);
            if fresh {
                layer.draw(&tile.part((width, height), edge), at, alpha);
            }
            layer.place(at, alpha);
            layer.show();
        }
    }

    fn next_way(&mut self, now: f64) {
        while self.targets.len() > 4 {
            self.targets.pop_front();
        }
        let Some((id, r)) = self.targets.pop_front() else { return };
        let (s, more) = (self.monitor.scale, !self.targets.is_empty());
        let away = self.step(id).is_some_and(|step| step.away);
        let mut to = r.middle();
        if !away && self.step(id).is_some_and(|step| step.kind == "type") {
            // under the start of the text, so that the user can read it
            to = (to.0.min(r.left as f64 + 26.0 * s), (r.bottom as f64 - 3.0 * s).min(to.1 + 5.0 * s));
        }
        let from = self.spot.or(self.perch).unwrap_or((to.0 + 90.0 * s, to.1 + 70.0 * s));
        if self.holds {
            // the hand lets it go
            (self.holds, self.size) = (false, if self.perch.is_some() { 1.0 } else { hand::FREE });
            self.cursor.now = if self.perch.is_some() { 1.0 } else { 0.0 };
        }
        let far = distance(from, to);
        self.way = Some(Way {
            step: id,
            from,
            to,
            start: now,
            length: if more { 0.08 } else { (0.14 + far / 4500.0).min(0.3) },
            bend: if more { 0.0 } else { (0.12 * far).min(40.0 * s) },
            there: false,
            home: false,
            size: self.size,
        });
        (self.around, self.around_until) = ((!away).then_some(r), f64::INFINITY);
    }

    /// The cursor goes back into the hand.
    fn go_home(&mut self, now: f64) {
        let (Some(from), Some(to)) = (self.spot, self.perch) else { return };
        let far = distance(from, to);
        let bend = (0.12 * far).min(40.0 * self.monitor.scale);
        let length = (0.2 + far / 3500.0).min(0.45);
        self.around_until = self.around_until.min(now + 0.35);
        self.way = Some(Way { step: u64::MAX, from, to, start: now, length, bend, there: false, home: true, size: self.size });
    }

    /// The hand has the cursor again, or it is gone.
    fn hold(&mut self) {
        (self.holds, self.way, self.spot) = (true, None, None);
        (self.cursor.now, self.cursor.goal) = (0.0, 0.0);
        self.hide([CURSOR]);
    }

    /// Moves the cursor on its way, which can end with a click. Returns whether it still moves.
    fn fly(&mut self, now: f64) -> bool {
        let Some(way) = &mut self.way else { return !self.targets.is_empty() };
        let p = ((now - way.start) / way.length).min(1.0);
        let ease = 1.0 - (1.0 - p).powi(3);
        let ((x1, y1), (x2, y2)) = (way.from, way.to);
        let bend = (PI * ease).sin() * way.bend / distance(way.from, way.to).max(f64::MIN_POSITIVE);
        let spot = (x1 + (x2 - x1) * ease + (y1 - y2) * bend, y1 + (y2 - y1) * ease + (x2 - x1) * bend);
        let arrived = p >= 1.0 && !way.there;
        way.there |= arrived;
        let (there, to, id) = (way.there, way.to, way.step);
        let size = if way.home { 1.0 } else { hand::FREE };
        self.size = way.size + (size - way.size) * ease;
        self.spot = Some(spot);
        if way.home && there {
            self.hold();
            return true;
        }
        let moving = !self.targets.is_empty() || p < 1.0;
        let step = self.steps.iter().find(|step| step.id == id);
        if arrived && step.is_some_and(|step| step.kind == "click" && !step.away) {
            self.ripple = Some((now, to));
        }
        // The box goes when its step is over, so that it never marks a place on the next page.
        if there && step.is_none_or(|step| step.state != State::Run) && self.around_until == f64::INFINITY {
            self.around_until = now + 0.35;
        }
        moving
    }

    /// Moves the cursor, the box around the control and the ripple. `free`: the cursor has nothing more to do. Returns whether something still moves.
    fn animate(&mut self, now: f64, calm: bool, free: bool, look: &Look) -> bool {
        let (s, (ox, oy)) = (look.s, self.origin);
        if self.frame.is_none() {
            // the window is minimized or away
            self.hide([BOX, RIPPLE, CURSOR]);
            self.targets.clear();
            (self.around, self.ripple) = (None, None);
            self.hold();
            return false;
        }
        // The hand opens before the cursor goes. Where there is no room for a hand, the cursor just comes.
        let ready = if self.perch.is_some() { self.opened >= hand::LETS_GO } else { self.card.now > 0.5 || self.card.goal == 0.0 };
        if !self.targets.is_empty() {
            if (!self.holds || ready) && self.way.as_ref().is_none_or(|way| way.home || now >= way.start + way.length) {
                self.next_way(now);
            }
        } else if free && !self.holds {
            match (&self.way, self.perch) {
                (Some(way), Some(_)) if !way.home && now >= way.start + way.length => self.go_home(now),
                (_, None) if self.cursor.now == 0.0 => self.hold(),
                _ => {}
            }
        }
        if let (Some(way), Some(perch)) = (self.way.as_mut().filter(|way| way.home), self.perch) {
            way.to = perch;
        }
        let mut moving = self.fly(now);
        let bounded = self.around.is_some() && now < self.around_until;
        self.boxed.goal = if bounded && !calm { 1.0 } else { 0.0 };
        moving |= bounded && self.around_until != f64::INFINITY;

        if self.boxed.now != 0.0 || self.boxed.goal != 0.0 {
            let alpha = round(255.0 * self.boxed.now) as u8;
            let by = look.around.pad + round(2.0 * s);
            let fresh = self.around.map(|r| (r, s)).filter(|&now| self.drawn_around != Some(now));
            self.drawn_around = fresh.or(self.drawn_around);
            if let Some((r, _)) = self.drawn_around {
                let at = (r.left - by + ox, r.top - by + oy);
                let layer = self.layer(BOX);
                if fresh.is_some() {
                    let (width, height) = (r.right - r.left + 2 * by, r.bottom - r.top + 2 * by);
                    layer.draw(&look.around.tile.stretched(width, height), at, alpha);
                }
                layer.place(at, alpha);
                layer.show();
            }
        } else {
            self.hide([BOX]);
        }

        if let Some((start, (x, y))) = self.ripple {
            let frame = ((now - start) / 0.45 * RIPPLES as f64) as i32;
            if frame < RIPPLES {
                let image = art::ripple(s, frame);
                let half = image.width as f64 / 2.0;
                let at = (round(x + ox as f64 - half), round(y + oy as f64 - half));
                let layer = self.layer(RIPPLE);
                layer.draw(&image, at, 255);
                layer.show();
                moving = true;
            } else {
                self.ripple = None;
                self.hide([RIPPLE]);
            }
        }

        if let (Some(spot), true) = (self.spot, self.cursor.now != 0.0) {
            let (image, tip) = hand::pointer(s, self.size);
            let at = (round(spot.0 + ox as f64) - tip, round(spot.1 + oy as f64) - tip);
            let alpha = round(255.0 * self.cursor.now) as u8;
            let drawn = Some((s, self.size));
            let fresh = std::mem::replace(&mut self.drawn_cursor, drawn) != drawn;
            let layer = self.layer(CURSOR);
            if fresh || layer.size == (0, 0) {
                layer.draw(&image, at, alpha);
            }
            layer.place(at, alpha);
            layer.show();
        } else {
            self.hide([CURSOR]);
        }
        moving
    }

    // ---------------------------------------------------------------- the card

    /// The step for the first line, and the time at its end.
    fn headline(&self, now: f64) -> (Option<&Step>, String) {
        let last = self.steps.back();
        match self.rested {
            None => {
                let waits = last.filter(|step| step.kind == "wait" && step.state == State::Run);
                (last, waits.map_or(String::new(), |step| clock(now - step.start)))
            }
            Some((_, Outcome::Later)) => (Some(&self.note), String::new()),
            Some((_, Outcome::Done)) => (Some(&self.done), if self.worked >= 1.0 { clock(self.worked) } else { String::new() }),
            Some((_, Outcome::Stopped)) => (last, String::new()),
            Some((_, Outcome::Idle)) => (Some(&self.thinking), String::new()),
        }
    }

    fn draw_card(&self, look: &Look, types: &Type, now: f64) -> Image {
        let (s, (tile, paper)) = (look.s, &look.card);
        let (head, row, left, end) = (round(30.0 * s), round(20.0 * s), round(LEFT * s), round(13.0 * s));
        let (first, time_text) = self.headline(now);
        let time = types.ink(&time_text, round(11.5 * s), false);
        let time_room = if time_text.is_empty() { 0 } else { round(time.width + 12.0 * s) };
        let (width, height) = (round(self.wide.now), round(head as f64 + self.open.now));
        let mut sheet = Image::new(width, height);

        let older = self.steps.iter().rev().filter(|step| first.is_none_or(|first| first.id != step.id));
        let top = (head - row) as f64 / 2.0;
        for (i, step) in first.into_iter().chain(older.take(OLDER + 1)).enumerate() {
            // A new step fades in on the first line while the others move down from there and get darker.
            let down = i as f64 - self.slide.now;
            let y = top + top * down.clamp(0.0, 1.0) + down.max(0.0) * row as f64;
            let depth = (y - top) / row as f64;
            let mut light = if depth < 1.0 { 1.0 - 0.38 * depth } else { (0.8 - 0.18 * depth).max(0.0) };
            if down < 0.0 {
                // it comes in, or goes out under a newer one
                light *= if i == 0 { 1.0 - 0.75 * (-down).min(1.0) } else { (1.6 + down).min(1.0) };
            }
            if y >= height as f64 || (i > 0 && self.open.now < 2.0) || light <= 0.0 {
                break;
            }
            let fade = if i > 0 { ((height as f64 - y) / row as f64).min(1.0) } else { 1.0 };
            if i > 0 && step.state != State::Run {
                let ok = step.state == State::Ok;
                let at = (left - round(22.0 * s), round(y + 2.0 * s).max(0));
                sheet.paint(&art::sign(ok, s), at.0, at.1, if ok { DIM } else { RED }, light * fade * 0.8);
            }
            let room = width - left - end - if i == 0 { time_room } else { 0 };
            step.write(&mut sheet, (left, round(y).max(0)), room, s, light * fade, types);
        }
        // The first line stands still: the mark and the time are not part of the list that slides under it.
        let (mark, color) = match self.rested {
            Some((_, Outcome::Done)) => (art::sign(true, s), INK),
            Some((_, Outcome::Stopped)) => (art::sign(false, s), RED),
            _ => (art::now(s), INK),
        };
        sheet.paint(&mark, left - round(6.0 * s) - mark.width, (head - mark.height) / 2, color, 1.0);
        let y = time.top(head as f64 / 2.0 - 0.5 * s);
        sheet.paint(&time.mask, width - end - time.width as i32, y, DIM, 1.0);
        sheet.clip(&paper.stretched(width, height));

        let pad = round(art::EDGE * s);
        let mut image = tile.stretched(width + 2 * pad, height + 2 * pad);
        image.lay(&sheet, pad, pad);
        image
    }

    /// Sets the goals for the size of the card.
    fn size_card(&mut self, now: f64, opened: bool, types: &Type) {
        let s = self.monitor.scale;
        let mut full = 344.0 * s;
        if let Some(window) = self.frame.filter(|_| self.docked) {
            full = full.min((170.0 * s).max((window.right - window.left) as f64 - 190.0 * s));
        }
        let (first, time_text) = self.headline(now);
        let size = round(12.5 * s);
        let mut slim = (LEFT + 17.0) * s;
        if let Some(step) = first {
            slim += types.ink(&step.verb(), size, false).width + types.ink(&step.text, size, true).width;
        }
        if !time_text.is_empty() {
            slim += types.ink(&time_text, round(11.5 * s), false).width + 12.0 * s;
        }
        let older = self.steps.iter().filter(|step| first.is_none_or(|first| first.id != step.id)).count().min(OLDER);
        let tall = older as f64 * 20.0 * s + 7.0 * s;
        // on the control that the agent uses, only the line of this moment would not hide what happens there
        let hides = self.frame.zip(self.way.as_ref()).is_some_and(|(window, way)| {
            let right = (window.right - window.left) as f64 - 150.0 * s;
            (right - full - 20.0 * s..right + 20.0 * s).contains(&way.to.0) && way.to.1 < tall + 56.0 * s
        });
        let opened = opened && older > 0 && !hides;
        self.wide.goal = round(if opened { full } else { full.min(slim) }) as f64;
        self.open.goal = if opened { round(tall) as f64 } else { 0.0 };
        if self.card.now == 0.0 {
            // it comes up in its size
            (self.wide.now, self.open.now) = (self.wide.goal, self.open.goal);
        }
    }

    /// Brings the job up to date. Returns when it wants to be called again.
    pub fn tick(&mut self, now: f64, art: &mut Art) -> f64 {
        if now >= self.poll {
            self.locate(now);
        }
        let look = art.look(self.monitor.scale);
        let seconds = (now - self.ticked).min(0.05);
        self.ticked = now;
        let last = self.steps.back();
        let began = last.map_or(NEVER, |step| step.start);
        let last_waits = self.rested.is_none() && last.is_some_and(|step| step.kind == "wait");
        let waits = last_waits && now - began > CALM;
        let outcome = self.rested.map(|(_, outcome)| outcome);
        let rest = self.rested.map_or(0.0, |(since, _)| now - since);
        let life = match outcome {
            Some(Outcome::Done) => 2.5,
            Some(Outcome::Stopped) => 8.0,
            Some(Outcome::Later) => 4.0,
            _ => 12.0,
        };
        let over = rest > life;
        let work = outcome.is_none() && !waits;
        let ending = matches!(outcome, Some(Outcome::Done | Outcome::Later));
        let pulse = (-(now - self.pulse) / 0.45).exp();
        self.light.goal = if over || waits || ending {
            0.0
        } else if work {
            0.5
        } else {
            0.3
        };
        // after a call it stays a moment where it is
        let free = over || waits || ending || !work && rest > 1.2;
        self.cursor.goal = if self.way.is_none() || self.perch.is_none() && (over || waits) { 0.0 } else { 1.0 };
        let show = !over && (self.docked || work && !window::filled(self.monitor.whole));
        self.card.goal = if show { 1.0 } else { 0.0 };
        let fresh = now - began < 2.5 || outcome == Some(Outcome::Stopped) || outcome.is_some() && rest < 2.0;
        self.size_card(now, self.docked && fresh && !ending, &art.types);
        // First all values, then the pictures that depend on them
        let mut moving = pulse > 0.02 && self.light.goal > 0.0;
        let slow = last_waits || outcome == Some(Outcome::Idle);
        let busy = !self.holds || self.opened > 0.0; // it waits for its cursor
        self.seat.goal = if show && (!waits && (work || slow || rest < 1.6) || busy) { 1.0 } else { 0.0 };
        let opens = !self.holds || !self.targets.is_empty() && self.frame.is_some() && self.seat.now > 0.6;
        let opened = (self.opened + if opens { seconds } else { -seconds } / 0.28).clamp(0.0, 1.0);
        moving |= std::mem::replace(&mut self.opened, opened) != opened;
        for value in [
            &mut self.seat,
            &mut self.light,
            &mut self.cursor,
            &mut self.boxed,
            &mut self.card,
            &mut self.slide,
            &mut self.wide,
            &mut self.open,
        ] {
            moving |= value.go(seconds);
        }
        moving |= self.animate(now, waits || over, free, &look);
        self.draw_frame(&look, round(255.0 * (self.light.now * (1.0 + pulse)).min(1.0)) as u8);

        if !self.listed {
            self.hide([CARD]);
        } else if self.card.now != 0.0 {
            let sizes = [round(self.wide.now), round(self.open.now), round(self.slide.now * 100.0)];
            let last = self.steps.back().map(|step| (step.state, step.text.clone()));
            let drawn = Some((sizes, self.count, self.headline(now).1, outcome, look.s, last));
            if self.drawn != drawn {
                self.picture = Some(self.draw_card(&look, &art.types, now));
                (self.drawn, self.redraw) = (drawn, true);
            }
        }
        if self.card.now == 0.0 {
            self.hide([CARD, HAND]);
            self.perch = None;
        }
        if over && [&self.card, &self.light, &self.cursor, &self.boxed].iter().all(|value| value.now == 0.0) {
            self.awake = false;
            return f64::INFINITY;
        }
        if moving {
            now + 0.016
        } else {
            self.poll
        }
    }
}

/// Puts every card in the title bar of its window, and those without one above each other in the corner. The hands go with them.
pub fn put_cards<'a>(jobs: impl Iterator<Item = &'a mut Job>) {
    let mut taken = HashMap::new();
    for job in jobs.filter(|job| job.card.now != 0.0) {
        let picture = if job.listed { job.picture.take() } else { None };
        let (s, alpha) = (job.monitor.scale, round(255.0 * job.card.now) as u8);
        let pad = round(art::EDGE * s);
        let (width, height) = picture.as_ref().map_or((0, 0), |picture| (picture.width - 2 * pad, picture.height - 2 * pad));
        let (wide, seat) = (round(hand::WIDTH * s), round(hand::SEAT * s));
        let docked = job.frame.filter(|_| job.docked);
        let (x, y) = if let Some(window) = docked {
            ((window.right - round(150.0 * s) - width).max(window.left + round(8.0 * s)), window.top + round(6.0 * s))
        } else {
            // the lower right corner of the screen where the window would be
            let corner = (job.monitor.work.right - round(14.0 * s), job.monitor.work.bottom - round(14.0 * s));
            let used = taken.entry(corner).or_insert(0);
            if job.listed {
                let at = (corner.0 - width, corner.1 - height - *used);
                *used += height + round((8.0 + hand::SEAT * job.seat.now) * s);
                at
            } else {
                // hands without cards stand beside each other on the taskbar
                *used += wide;
                (corner.0 - *used + wide, job.monitor.work.bottom)
            }
        };
        let (mut top, mut fresh) = (Vec::new(), false);
        if let Some(picture) = picture {
            let (at, redraw) = ((x - pad, y - pad), job.redraw);
            let card = job.layer(CARD);
            if redraw || card.size == (0, 0) {
                card.draw(&picture, at, alpha);
            }
            card.place(at, alpha);
            fresh = !card.shown;
            card.show();
            top.push(card.hwnd);
            (job.picture, job.redraw) = (Some(picture), false);
        }
        // The hand comes up out of the window above the card, or out of the card in the corner. A window at the top of the screen has no room above
        // it: there it is beside the card.
        let place = match docked {
            Some(window) if window.top - job.monitor.work.top >= seat => Some((x + width, window.top + round(1.5 * s))),
            Some(window) => Some((x - round(6.0 * s), job.monitor.work.top + seat)).filter(|place| place.0 - wide > window.left),
            None => Some((x + width - round(14.0 * s), y)),
        };
        if let Some((right, desk)) = place.filter(|_| job.seat.now != 0.0) {
            let work = Work { up: job.seat.now, open: job.opened, holds: job.holds };
            let at = (right - wide, desk - seat);
            let (x, y) = hand::tip(s, work.up);
            job.perch = Some((x + (at.0 - job.origin.0) as f64, y + (at.1 - job.origin.1) as f64));
            let alpha = round(255.0 * job.seat.now * job.card.now) as u8;
            let drawn = Some((s, work));
            let redraw = std::mem::replace(&mut job.drawn_hand, drawn) != drawn;
            let layer = job.layer(HAND);
            if redraw || layer.size == (0, 0) {
                layer.draw(&hand::picture(s, work), at, alpha);
            }
            layer.place(at, alpha);
            fresh |= !layer.shown;
            layer.show();
            top.push(layer.hwnd);
        } else {
            job.hide([HAND]);
            job.perch = None;
        }
        if docked.is_some() {
            if fresh {
                job.stack();
            }
        } else {
            for hwnd in top.into_iter().filter(|&hwnd| !window::is_topmost(hwnd)) {
                window::put_behind(hwnd, windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST);
            }
        }
    }
}
