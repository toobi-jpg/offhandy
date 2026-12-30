//! The pictures. s is the scale of the monitor. A shape is a function that gives the distance of a point to its edge,
//! which is negative inside; its mask is smooth because the edge pixels are covered in part.

use crate::view::text::Type;
use std::f64::consts::TAU;
use std::rc::Rc;
use windows::core::Result;

pub type Color = [u8; 3];
/// Two colours, as in a linocut: all drawings and words are ink on cream paper. Red is only for a step that failed.
pub const INK: Color = [30, 28, 32];
pub const CREAM: Color = [242, 237, 213];
pub const DIM: Color = [104, 99, 92];
pub const RED: Color = [176, 42, 32];

pub const RIPPLES: i32 = 20;
/// The width of the edge around the card.
pub const EDGE: f64 = 3.0;

/// Half goes to the even number.
pub fn round(v: f64) -> i32 {
    v.round_ties_even() as i32
}

pub struct Grid<T> {
    pub width: i32,
    pub height: i32,
    pub data: Vec<T>,
}

pub type Mask = Grid<f32>;
/// BGRA with the colours already multiplied by the alpha, as Windows wants it.
pub type Image = Grid<[u8; 4]>;

impl<T: Copy + Default> Grid<T> {
    pub fn new(width: i32, height: i32) -> Self {
        Self::from(width, height, |_, _| T::default())
    }

    fn from(width: i32, height: i32, value: impl Fn(i32, i32) -> T) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let data = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| value(x, y)).collect();
        Grid { width, height, data }
    }

    fn at(&self, x: i32, y: i32) -> T {
        self.data[(y * self.width + x) as usize]
    }

    /// A box of any size from a small one: the corners keep their form, and the middle row and column are repeated.
    pub fn stretched(&self, width: i32, height: i32) -> Self {
        self.part((width, height), (0, 0, width, height))
    }

    /// The part from x, y to x2, y2 of this tile stretched to a whole size.
    pub fn part(&self, whole: (i32, i32), (x, y, x2, y2): (i32, i32, i32, i32)) -> Self {
        let from = |at: i32, whole: i32, tile: i32| {
            let first = (tile / 2).min(whole / 2);
            let last = (tile / 2).min(whole - first);
            let place = if at < first {
                at
            } else if at < whole - last {
                first
            } else {
                tile - (whole - at)
            };
            place.clamp(0, tile - 1)
        };
        let columns: Vec<i32> = (x..x2.max(x + 1)).map(|at| from(at, whole.0, self.width)).collect();
        Self::from(x2 - x, y2 - y, |to, down| self.at(columns[to as usize], from(y + down, whole.1, self.height)))
    }
}

impl Mask {
    fn shape(width: i32, height: i32, distance: impl Fn(f64, f64) -> f64) -> Self {
        Self::from(width, height, |x, y| cover(distance(x as f64 + 0.5, y as f64 + 0.5)))
    }

    /// A box cut out with a knife: every corner has two cuts, and no corner is like another. `grown` makes it larger on every side.
    pub fn cut_out(width: i32, height: i32, [l, t, r, b]: [f64; 4], corner: f64, grown: f64) -> Self {
        let at = |x: f64, y: f64, right: f64, down: f64| (x + right * corner, y + down * corner);
        let points = [
            [at(l, t, 0.0, 0.9), at(l, t, 0.28, 0.22), at(l, t, 1.0, 0.0)],
            [at(r, t, -0.8, 0.0), at(r, t, -0.2, 0.3), at(r, t, 0.0, 1.0)],
            [at(r, b, 0.0, -0.75), at(r, b, -0.3, -0.18), at(r, b, -1.0, 0.0)],
            [at(l, b, 0.95, 0.0), at(l, b, 0.2, -0.26), at(l, b, 0.0, -0.8)],
        ]
        .concat();
        Self::around(width, height, &points, grown)
    }

    /// The inside of an outline. `grown` makes it larger on every side.
    pub fn around(width: i32, height: i32, points: &[(f64, f64)], grown: f64) -> Self {
        Self::shape(width, height, |x, y| polygon((x, y), points) - grown)
    }

    fn mixed(&self, other: &Mask, mix: impl Fn(f32, f32) -> f32) -> Self {
        let data = self.data.iter().zip(&other.data).map(|(&a, &b)| mix(a, b)).collect();
        Grid { data, ..*self }
    }

    /// The text ends in a fade where it is too wide.
    pub fn cut(&self, width: i32, s: f64) -> Self {
        let soft = if self.width > width { round(26.0 * s) as f32 } else { f32::MIN_POSITIVE };
        let width = width.min(self.width);
        Self::from(width, self.height, |x, y| self.at(x, y) * (((width - x) as f32 - 0.5) / soft).min(1.0))
    }
}

impl Image {
    /// Lays a colour on the image where the mask is.
    pub fn paint(&mut self, mask: &Mask, x: i32, y: i32, color: Color, alpha: f64) {
        let [r, g, b] = color.map(|v| v as f32);
        self.blend(mask, x, y, |under, cover| {
            let a = cover * alpha as f32;
            let over = [b * a, g * a, r * a, 255.0 * a];
            std::array::from_fn(|i| (under[i] as f32 * (1.0 - a) + over[i] + 0.5) as u8)
        });
    }

    pub fn lay(&mut self, image: &Image, x: i32, y: i32) {
        self.blend(image, x, y, |under, over| {
            let rest = 255 - over[3] as u32;
            std::array::from_fn(|i| (over[i] as u32 + (under[i] as u32 * rest + 127) / 255).min(255) as u8)
        });
    }

    /// Keeps only what is under the mask.
    pub fn clip(&mut self, mask: &Mask) {
        self.blend(mask, 0, 0, |under, cover| under.map(|v| (v as f32 * cover + 0.5) as u8));
    }

    fn blend<T: Copy>(&mut self, top: &Grid<T>, x: i32, y: i32, mix: impl Fn([u8; 4], T) -> [u8; 4]) {
        for row in 0.max(-y)..top.height.min(self.height - y) {
            for column in 0.max(-x)..top.width.min(self.width - x) {
                let under = &mut self.data[((row + y) * self.width + column + x) as usize];
                *under = mix(*under, top.data[(row * top.width + column) as usize]);
            }
        }
    }
}

fn cover(distance: f64) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0) as f32
}

type Point = (f64, f64);

/// Much faster than hypot, which also takes care of numbers near the limits.
fn length(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// The distance to a line with straight ends.
fn line((x, y): Point, a: Point, b: Point, width: f64) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = length(dx, dy);
    let (px, py) = (x - a.0, y - a.1);
    let (along, across) = ((px * dx + py * dy) / length, (px * dy - py * dx) / length);
    (across.abs() - width / 2.0).max((along - length / 2.0).abs() - length / 2.0)
}

fn dot((x, y): Point, middle: Point, width: f64) -> f64 {
    length(x - middle.0, y - middle.1) - width / 2.0
}

fn polygon((x, y): Point, points: &[Point]) -> f64 {
    let (mut near, mut inside) = (f64::MAX, false);
    for (i, &(ax, ay)) in points.iter().enumerate() {
        let (bx, by) = points[(i + 1) % points.len()];
        let (dx, dy) = (bx - ax, by - ay);
        let along = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        near = near.min(length(x - ax - along * dx, y - ay - along * dy));
        inside ^= (ay > y) != (by > y) && x < ax + (y - ay) / dy * dx;
    }
    if inside {
        -near
    } else {
        near
    }
}

/// The sign of the step that runs, 16 units wide.
pub fn now(s: f64) -> Mask {
    let side = round(16.0 * s);
    Mask::shape(side, side, |x, y| s * polygon((x / s, y / s), &[(4.6, 3.4), (12.8, 8.2), (5.2, 12.8)]))
}

/// A check or a cross, 16 units wide.
pub fn sign(ok: bool, s: f64) -> Mask {
    let side = round(16.0 * s);
    Mask::shape(side, side, |x, y| {
        let p = (x / s, y / s);
        s * if ok {
            let bend = (6.7, 11.4);
            line(p, (3.6, 8.4), bend, 1.6).min(line(p, bend, (12.4, 4.9), 1.6)).min(dot(p, bend, 1.6))
        } else {
            line(p, (4.4, 4.4), (11.6, 11.6), 1.7).min(line(p, (11.6, 4.4), (4.4, 11.6), 1.7))
        }
    })
}

/// Short cuts that fly out from a click, ink with a cream edge.
pub fn ripple(s: f64, frame: i32) -> Image {
    let (side, p) = (round(64.0 * s), (frame + 1) as f64 / RIPPLES as f64);
    let out = 1.0 - (1.0 - p).powi(3);
    let (from, to) = ((11.0 + 15.0 * out) * s, (18.0 + 11.0 * out) * s);
    let middle = side as f64 / 2.0;
    let cuts: [[Point; 3]; 8] = std::array::from_fn(|i| {
        let at = |turn: f64, far: f64| {
            let (sin, cos) = (TAU * turn).sin_cos();
            (middle + far * cos, middle + far * sin)
        };
        let (turn, far) = ((i as f64 + 0.3) / 8.0, if i % 2 == 0 { to } else { from + 0.7 * (to - from) });
        [at(turn, from), at(turn - 0.016, far), at(turn + 0.016, far)]
    });
    let cut = |grown: f64| Mask::shape(side, side, |x, y| cuts.iter().map(|cut| polygon((x, y), cut)).fold(f64::MAX, f64::min) - grown);
    let (alpha, mut image) = (1.0 - p.powi(3), Image::new(side, side));
    image.paint(&cut(1.6 * s), 0, 0, CREAM, 1.0);
    image.paint(&cut(0.2 * s), 0, 0, INK, 1.0);
    image.data.iter_mut().flatten().for_each(|v| *v = (*v as f64 * alpha) as u8);
    image
}

/// The paper of the card with its edge of ink and of cream, and the form of the paper.
fn card(s: f64) -> (Image, Mask) {
    let (corner, edge) = (round(9.0 * s), round(EDGE * s));
    let side = 2 * corner + 9;
    let whole = side + 2 * edge;
    let paper = |width: i32, at: i32, grown: f64| {
        let [from, to] = [at, at + side].map(f64::from);
        Mask::cut_out(width, width, [from, from, to, to], corner as f64, grown)
    };
    let mut image = Image::new(whole, whole);
    image.paint(&paper(whole, edge, 2.6 * s), 0, 0, CREAM, 1.0);
    image.paint(&paper(whole, edge, 1.5 * s), 0, 0, INK, 1.0);
    image.paint(&paper(whole, edge, 0.0), 0, 0, CREAM, 1.0);
    (image, paper(side, 0, 0.0))
}

/// A line of ink with an edge of cream around a box. The box itself stays clear.
pub struct Frame {
    pub tile: Image,
    pub pad: i32,
    pub corner: i32,
}

fn frame(s: f64, corner: f64, line: f64) -> Frame {
    let (corner, line) = (round(corner * s), (line * s).max(1.0));
    let pad = (2.0 * line).ceil() as i32 + 1;
    let side = 2 * (pad + corner) + 9;
    let grown = |by: f64| {
        let [from, to] = [pad, side - pad].map(f64::from);
        Mask::cut_out(side, side, [from, from, to, to], corner as f64, by)
    };
    let (inner, middle, outer) = (grown(0.0), grown(line), grown(2.0 * line));
    let ring = |outer: &Mask, inner: &Mask| outer.mixed(inner, |outer, inner| (outer - inner).max(0.0));
    let mut tile = Image::new(side, side);
    tile.paint(&ring(&outer, &inner), 0, 0, CREAM, 1.0);
    tile.paint(&ring(&middle, &inner), 0, 0, INK, 1.0);
    Frame { tile, pad, corner }
}

/// The pictures that stay the same at one scale.
pub struct Look {
    pub s: f64,
    pub card: (Image, Mask),
    pub frame: Frame,
    pub around: Frame,
}

pub struct Art {
    pub types: Type,
    looks: Vec<Rc<Look>>,
}

impl Art {
    pub fn new() -> Result<Self> {
        Ok(Art { types: Type::new()?, looks: Vec::new() })
    }

    pub fn look(&mut self, s: f64) -> Rc<Look> {
        if let Some(look) = self.looks.iter().find(|look| look.s == s) {
            return look.clone();
        }
        self.looks.push(Rc::new(Look { s, card: card(s), frame: frame(s, 8.0, 2.0), around: frame(s, 5.0, 1.8) }));
        self.looks[self.looks.len() - 1].clone()
    }
}
