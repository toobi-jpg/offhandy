//! The hand of the logo. It sits on the window in which the agent works, and its fingers do what the agent does: they type, click, or drum on the
//! window while a step waits. The cursor is the same hand from above. scripts/hand.mjs writes the outlines and the joints.

use crate::view::art::{round, Image, Mask, CREAM, INK};
use std::f64::consts::PI;
use std::sync::LazyLock;

type Point = (f64, f64);

/// Time and finger of each key, over and over. Finger 0 is the forefinger.
const KEYS: [(f64, usize); 16] = [
    (0.1, 1),
    (0.26, 0),
    (0.4, 2),
    (0.56, 0),
    (0.7, 3),
    (0.82, 1),
    (1.12, 0),
    (1.26, 2),
    (1.38, 1),
    (1.54, 0),
    (1.78, 3),
    (1.9, 2),
    (2.04, 1),
    (2.18, 0),
    (2.46, 1),
    (2.6, 0),
];
const KEYS_LAST: f64 = 2.9;
const DRUM: [(f64, usize); 4] = [(0.2, 3), (0.31, 2), (0.42, 1), (0.54, 0)];
const DRUM_LASTS: f64 = 1.5;

const WRIST: Point = (360.0, 740.0);
const DESK: f64 = 850.0; // where the fingertips rest
const TIPS: [f64; 4] = [1165.0, 1010.0, 890.0, 775.0];
const LIFTS: [f64; 4] = [98.0, 90.0, 60.0, 66.0];
const LEFT: f64 = 170.0;
const TOP: f64 = 330.0;
const RIGHT: f64 = 1270.0;

/// The size of the picture on a screen with 100 %, and how far below its top the fingertips are.
pub const WIDTH: f64 = 122.0;
const SCALE: f64 = WIDTH / (RIGHT - LEFT);
pub const SEAT: f64 = (DESK - TOP) * SCALE;
const EDGE: f64 = 2.3;

struct Part {
    finger: usize, // 4: none, 5: the sleeve
    white: bool,   // the hand, or a cut in it
    points: Vec<(Point, Point)>,
}

struct Model {
    bones: Vec<[Point; 3]>,
    parts: Vec<Part>,
}

fn numbers(data: &[u8]) -> impl Iterator<Item = f64> + '_ {
    data.as_chunks().0.iter().map(|&two| i16::from_le_bytes(two) as f64)
}

static MODEL: LazyLock<Model> = LazyLock::new(|| {
    let mut data = numbers(include_bytes!("hand.bin"));
    let two = |data: &mut dyn Iterator<Item = f64>| (data.next().unwrap_or(0.0), data.next().unwrap_or(0.0));
    let bones = (0..4).map(|_| [two(&mut data), two(&mut data), two(&mut data)]).collect();
    let mut parts = Vec::new();
    while let Some(finger) = data.next() {
        let (white, count) = two(&mut data);
        let points = (0..count as usize).map(|_| (two(&mut data), two(&mut data))).map(|(at, (a, b))| (at, (a / 1000.0, b / 1000.0)));
        parts.push(Part { finger: finger as usize, white: white == 1.0, points: points.collect() });
    }
    Model { bones, parts }
});

fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (6.0 * x - 15.0) + 10.0)
}

fn turn((x, y): Point, middle: Point, by: f64) -> Point {
    let ((sin, cos), (x, y)) = (by.sin_cos(), (x - middle.0, y - middle.1));
    (middle.0 + x * cos - y * sin, middle.1 + x * sin + y * cos)
}

fn wrap(angle: f64) -> f64 {
    angle.sin().atan2(angle.cos())
}

/// What the fingers do: how strongly they type and drum, from 0 to 1, and when the last click was.
#[derive(Clone, Copy)]
pub struct Work {
    pub now: f64,
    pub types: f64,
    pub drums: f64,
    pub click: f64,
}

impl Work {
    /// The fingers that go down around now: the time since then, the finger, and how high it was.
    fn presses(self) -> impl Iterator<Item = (f64, usize, f64)> {
        let loops = move |keys: &'static [(f64, usize)], length: f64, strength: f64| {
            keys.iter().map(move |&(at, finger)| ((self.now - at + 0.3).rem_euclid(length) - 0.3, finger, strength))
        };
        let click = [(self.now - self.click - 0.02, 0, 1.5)];
        loops(&KEYS, KEYS_LAST, self.types).chain(loops(&DRUM, DRUM_LASTS, 0.8 * self.drums)).chain(click)
    }
}

/// All parts of the hand at this moment, in the units of the drawing.
fn posed(work: Work) -> Vec<(bool, Vec<Point>)> {
    let (mut lean, mut down) = (25f64, -58f64);
    let mut tips = TIPS.map(|x| (x, DESK));
    for (since, finger, strength) in work.presses() {
        // a finger goes up shortly before it comes down
        let up = strength
            * if !(-0.17..=0.0).contains(&since) {
                0.0
            } else if since < -0.07 {
                ease((since + 0.17) / 0.1)
            } else {
                1.0 - ease((since + 0.07) / 0.07)
            };
        let hit = strength * (1.0 - (since - 0.02).abs() / 0.1).max(0.0);
        tips[finger].0 += 10.0 * up;
        tips[finger].1 -= LIFTS[finger] * up;
        down += 7.0 * hit;
        lean += 0.7 * hit;
    }
    // it breathes a little, so that it never looks frozen
    down += 3.0 * (work.now * 2.1).sin();
    let lean = lean * PI / 180.0;

    let bends: Vec<(f64, f64)> = MODEL
        .bones
        .iter()
        .zip(tips)
        .map(|(&[knuckle, joint, tip], goal)| {
            let goal = turn((goal.0, goal.1 - down), WRIST, -lean);
            let (vx, vy) = (goal.0 - knuckle.0, goal.1 - knuckle.1);
            let (ax, ay, bx, by) = (joint.0 - knuckle.0, joint.1 - knuckle.1, tip.0 - joint.0, tip.1 - joint.1);
            let (a, b) = (ax.hypot(ay), bx.hypot(by));
            let far = vx.hypot(vy).clamp((a - b).abs() + 2.0, a + b - 2.0);
            let way = vy.atan2(vx);
            let first = way - ((a * a + far * far - b * b) / 2.0 / a / far).acos();
            let second = (far * way.sin() - a * first.sin()).atan2(far * way.cos() - a * first.cos());
            let one = wrap(first - ay.atan2(ax));
            (one, wrap(second - by.atan2(bx) - one))
        })
        .collect();

    let place = |part: &Part, &(at, (first, second)): &(Point, Point)| {
        let mut p = at;
        if let (Some(&(one, two)), Some(bone)) = (bends.get(part.finger), MODEL.bones.get(part.finger)) {
            p = turn(p, bone[1], two * second);
            p = turn(p, bone[0], one * first);
        }
        let p = turn(p, WRIST, lean);
        (p.0, p.1 + down)
    };
    MODEL.parts.iter().map(|part| (part.white, part.points.iter().map(|point| place(part, point)).collect())).collect()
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

/// The hand that sits on the window, ink with an edge of cream.
pub fn picture(s: f64, work: Work) -> Image {
    let (width, height) = (round(WIDTH * s), round((SEAT + 6.0) * s));
    let shapes: Vec<(bool, Vec<Point>)> = posed(work)
        .into_iter()
        .map(|(white, points)| (white, points.into_iter().map(|(x, y)| ((x - LEFT) * SCALE * s, (y - TOP) * SCALE * s)).collect()))
        .collect();
    let edge = shapes.iter().filter(|shape| shape.0).map(|(_, points)| (true, grown(points, EDGE * s)));
    let mut image = Image::new(width, height);
    image.paint(&filled(width, height, edge), 0, 0, CREAM, 1.0);
    image.paint(&filled(width, height, shapes), 0, 0, INK, 1.0);
    image
}

/// The cursor, and where its fingertip is.
pub fn pointer(s: f64) -> (Image, i32) {
    const UNIT: f64 = 48.0 / 900.0;
    let tip = round(5.0 * s);
    let mut data = numbers(include_bytes!("pointer.bin"));
    let (mut ground, mut hand) = (Vec::new(), Vec::new());
    while let (Some(kind), Some(count)) = (data.next(), data.next()) {
        let place = |v: f64| tip as f64 + v * UNIT * s;
        let points = (0..count as usize).filter_map(|_| Some((place(data.next()?), place(data.next()?)))).collect();
        if kind == 2.0 {
            ground.push((true, points))
        } else {
            hand.push((kind == 1.0, points))
        }
    }
    let (width, height) = (round(48.0 * s), round(54.0 * s));
    let mut image = Image::new(width, height);
    image.paint(&filled(width, height, ground), 0, 0, CREAM, 1.0);
    image.paint(&filled(width, height, hand), 0, 0, INK, 1.0);
    (image, tip)
}
