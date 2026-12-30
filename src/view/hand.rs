//! The hand of the logo. It comes up out of the window in which the agent works and holds the cursor. When there is something to do, it opens and lets
//! the cursor go, and it takes it back at the end. scripts/hand.mjs draws it: see there how the numbers are ordered.

use crate::view::art::{round, Image, Mask, CREAM, INK};
use std::sync::LazyLock;

type Point = (f64, f64);

const CURSOR: usize = 5;
const TIP: Point = (150.0, 36.0); // of the cursor in the hand
const LEFT: f64 = -8.0;
const TOP: f64 = 2.0;
const RIGHT: f64 = 448.0;
const WRIST: f64 = 500.0; // where it ends

/// The size of the picture on a screen with 100 %.
pub const SEAT: f64 = 72.0;
const SCALE: f64 = SEAT / (WRIST - TOP);
pub const WIDTH: f64 = (RIGHT - LEFT) * SCALE;
const EDGE: f64 = 1.8;
/// The size of the cursor at work. In the hand it is 1.
pub const FREE: f64 = 0.66;
/// From here on the cursor can go.
pub const LETS_GO: f64 = 0.8;

struct Part {
    who: usize, // 0 to 3: a finger, 4: the hand, 5: the cursor
    white: bool,
    when: usize, // 0: always, 1: while it is more closed than open, 2: while it is more open
    pictures: Vec<Vec<Point>>,
}

static MODEL: LazyLock<Vec<Part>> = LazyLock::new(|| {
    let mut data = include_bytes!("hand.bin").as_chunks().0.iter().map(|&two| i16::from_le_bytes(two));
    let mut parts = Vec::new();
    while let Some(who) = data.next() {
        let mut next = || data.next().unwrap_or(0);
        let (white, when, pictures, points) = (next() == 1, next() as usize, next(), next());
        let mut picture = |_| (0..points).map(|_| (next() as f64 / 10.0, next() as f64 / 10.0)).collect();
        parts.push(Part { who: who as usize, white, when, pictures: (0..pictures).map(&mut picture).collect() });
    }
    parts
});

impl Part {
    /// Its outline when it is open from 0 to 1. The first half of its pictures is for the closed hand and the second one for the open hand.
    fn at(&self, open: f64) -> Option<Vec<Point>> {
        let later = open >= 0.5;
        if self.when == 1 && later || self.when == 2 && !later {
            return None;
        }
        let half = if self.when == 0 { self.pictures.len() / 2 } else { self.pictures.len() };
        let place = (open * 2.0).fract() * half.saturating_sub(1) as f64;
        let place = if open >= 1.0 { half.saturating_sub(1) as f64 } else { place };
        let first = place as usize + if self.when == 0 && later { half } else { 0 };
        let last = self.pictures.len() - 1;
        let (a, b, k) = (&self.pictures[first.min(last)], &self.pictures[(first + 1).min(last)], place.fract());
        Some(a.iter().zip(b).map(|(a, b)| (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)).collect())
    }
}

/// What the hand does.
#[derive(Clone, Copy, PartialEq)]
pub struct Work {
    pub up: f64, // how far it has come out of the window, from 0 to 1
    pub open: f64,
    pub holds: bool, // the cursor
}

/// An outline that lies further out on every side.
fn grown(points: &[Point], by: f64) -> Vec<Point> {
    let count = points.len();
    let area: f64 = (0..count).map(|i| (points[i], points[(i + 1) % count])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
    let by = by * area.signum();
    let out = |i: usize| {
        let (a, p, b) = (points[(i + count - 1) % count], points[i], points[(i + 1) % count]);
        let unit = |x: f64, y: f64| (x / x.hypot(y).max(1e-9), y / x.hypot(y).max(1e-9));
        let (u, v) = (unit(p.0 - a.0, p.1 - a.1), unit(b.0 - p.0, b.1 - p.1));
        // a round corner has two points, and one that goes in has the point between them
        [(p.0 + u.1 * by, p.1 - u.0 * by), (p.0 + v.1 * by, p.1 - v.0 * by)]
    };
    (0..count).flat_map(out).collect()
}

/// Fills outlines one after the other: a white one is added to the picture, a cut is taken out of it.
fn filled(width: i32, height: i32, shapes: impl IntoIterator<Item = (bool, Vec<Point>)>) -> Mask {
    const LINES: i32 = 5; // in a row of pixels
    let mut mask = Mask::new(width, height);
    let (mut row, mut hits) = (vec![0f32; width as usize], Vec::new());
    for (white, points) in shapes {
        let (top, bottom) = points.iter().fold((f64::MAX, f64::MIN), |(top, bottom), p| (top.min(p.1), bottom.max(p.1)));
        for y in (top.floor() as i32).max(0)..(bottom.ceil() as i32).min(height) {
            row.fill(0.0);
            for line in 0..LINES {
                let at = y as f64 + (line as f64 + 0.5) / LINES as f64;
                hits.clear();
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay > at) != (by > at) {
                        hits.push((ax + (at - ay) / (by - ay) * (bx - ax), if by > ay { 1 } else { -1 }));
                    }
                }
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut depth = 0;
                for pair in hits.windows(2) {
                    depth += pair[0].1;
                    let (from, to) = (pair[0].0.max(0.0), pair[1].0.min(width as f64));
                    if depth != 0 && to > from {
                        for (x, cover) in row.iter_mut().enumerate().take(to.ceil() as usize).skip(from as usize) {
                            *cover += ((to.min(x as f64 + 1.0) - from.max(x as f64)) / LINES as f64) as f32;
                        }
                    }
                }
            }
            let start = (y * width) as usize;
            for (under, &cover) in mask.data[start..start + width as usize].iter_mut().zip(&row) {
                *under = if white { under.max(cover.min(1.0)) } else { under.min(1.0 - cover.min(1.0)) };
            }
        }
    }
    mask
}

/// Where the tip of the held cursor is in the picture.
pub fn tip(s: f64, up: f64) -> Point {
    ((TIP.0 - LEFT) * SCALE * s, ((TIP.1 - TOP) * SCALE + SEAT * (1.0 - up)) * s)
}

/// The hand, cream with an edge of ink. Its picture ends where the window begins.
pub fn picture(s: f64, work: Work) -> Image {
    let (width, height) = (round(WIDTH * s), round(SEAT * s));
    let place = |(x, y): Point| ((x - LEFT) * SCALE * s, ((y - TOP) * SCALE + SEAT * (1.0 - work.up)) * s);
    // one finger opens after the other
    let open: [f64; 5] = std::array::from_fn(|i| if i < 4 { (work.open * 1.15 - 0.05 * i as f64).clamp(0.0, 1.0) } else { work.open });
    let parts = MODEL.iter().filter(|part| part.who != CURSOR || work.holds);
    let shapes: Vec<(bool, Vec<Point>)> = parts
        .filter_map(|part| Some((part.white, part.at(*open.get(part.who).unwrap_or(&0.0))?.into_iter().map(place).collect())))
        .collect();
    let edge = shapes.iter().filter(|shape| shape.0).map(|(_, points)| (true, grown(points, EDGE * s)));
    let mut image = Image::new(width, height);
    image.paint(&filled(width, height, edge), 0, 0, INK, 1.0);
    image.paint(&filled(width, height, shapes), 0, 0, CREAM, 1.0);
    image
}

/// The cursor, and where its tip is. It is the one from the hand: ink with a line of cream, and an edge of ink.
pub fn pointer(s: f64, size: f64) -> (Image, i32) {
    let scale = SCALE * s * size;
    let (line, edge) = (19.0 * SCALE * s * size.max(0.8), 1.2 * s);
    let tip = round((line + edge).ceil() + 1.0);
    let form = MODEL.iter().find(|part| part.who == CURSOR && !part.white).and_then(|part| part.at(0.0)).unwrap_or_default();
    let points: Vec<Point> = form.into_iter().map(|(x, y)| (tip as f64 + (x - TIP.0) * scale, tip as f64 + (y - TIP.1) * scale)).collect();
    let far = |side: fn(&Point) -> f64| points.iter().map(side).fold(0.0, f64::max).ceil() as i32 + tip;
    let (width, height) = (far(|p| p.0), far(|p| p.1));
    let mut image = Image::new(width, height);
    for (grown, color) in [(line + edge, INK), (line, CREAM), (0.0, INK)] {
        image.paint(&Mask::around(width, height, &points, grown), 0, 0, color, 1.0);
    }
    (image, tip)
}
