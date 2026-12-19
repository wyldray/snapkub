//! Glass, computed pixel by pixel. Light bends through a rounded bezel the way it does in real
//! glass (Snell's law, n = 1.5), then gets blur, tint, a lit rim and a shadow.
//!
//! Works on plain pixel buffers, so it can be tested without a window.

use std::borrow::Cow;

use domain::{
    geometry::{PxPoint, PxRect, PxSize, Scale},
    rows::each_row,
};

use crate::theme::{Colour, SNAP, Skin, WHITE};

/// The shape and the optics of one pane, in design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub radius: f32,
    /// How wide the curved rim is.
    pub bezel: f32,
    /// How thick the glass is, so how far the rim shifts what is behind it.
    pub depth: f32,
    pub blur: f32,
    /// How much stronger colours look through it. 1 leaves them as they are.
    pub vivid: f32,
    /// Where the readable middle begins, and how softly.
    pub inset: f32,
    pub soft: f32,
}

impl Glass {
    pub const PANEL: Self = Self {
        radius: crate::theme::corner::WINDOW,
        bezel: 18.0,
        depth: 64.0,
        blur: 8.0,
        vivid: 1.5,
        inset: 9.0,
        soft: 3.5,
    };

    /// Around a pinned picture: clear, so it takes nothing away from it. The design blurs it by one
    /// pixel, which nobody can see on a rim this thin and which costs more than all the rest.
    pub const FRAME: Self = Self {
        bezel: 14.0,
        depth: 40.0,
        blur: 0.0,
        ..Self::PANEL
    };

    /// A pane for buttons on the app's own paper.
    pub const CLEAR: Self = Self {
        blur: 2.5,
        ..Self::PANEL
    };

    /// A small pane with a thinner rim.
    pub const STRIP: Self = Self {
        radius: crate::theme::corner::BUTTON,
        bezel: 12.0,
        ..Self::PANEL
    };

    pub const KEY: Self = Self {
        radius: crate::theme::corner::BUTTON,
        depth: 60.0,
        blur: 1.0,
        inset: 7.0,
        soft: 3.0,
        ..Self::PANEL
    };

    pub const LENS: Self = Self {
        radius: crate::theme::corner::LENS,
        bezel: 26.0,
        depth: 70.0,
        blur: 0.0,
        // People pick colours with it, so they have to be true.
        vivid: 1.0,
        ..Self::PANEL
    };
}

/// Room around a pane for its shadow, in design units.
#[derive(Clone, Copy, Debug)]
struct Margin {
    side: f32,
    top: f32,
    bottom: f32,
}

const MARGIN: Margin = Margin {
    side: 44.0,
    top: 28.0,
    bottom: 60.0,
};

const REFRACTION: f32 = 1.5;
/// The bend at the very edge, used to bring the strongest shift to 1.
const STRONGEST_BEND: f32 = 1.118;
/// Finer than any display shows.
const STEPS_PER_PX: f32 = 4.0;
const RIM_WIDTH: f32 = 1.5;
const EDGE_WIDTH: f32 = 0.75;
/// The darker line at the foot of the main button.
const SHINE_FOOT: Colour = Colour::rgb(0x962D00).alpha(0.35);

/// One pane at one size and scale, ready to be poured again and again.
pub struct Pane {
    skin: Skin,
    scale: f32,
    size: PxSize,
    margin: PxRect,
    shape: Shape,
    blur: f32,
    vivid: f32,
    reach: f32,
    /// By distance from the edge: how far to look inward, and how much of each tint.
    layers: Vec<Layer>,
    top_glow: Vec<f32>,
    far: Shade,
    near: Shade,
}

#[derive(Clone, Copy, Default)]
struct Layer {
    shift: f32,
    fill: f32,
    glow: f32,
    rim: f32,
}

#[derive(Clone, Copy)]
struct Shape {
    w: f32,
    h: f32,
    r: f32,
}

/// A soft shadow of a box, as two strips that multiply.
struct Shade {
    colour: Colour,
    across: Vec<f32>,
    down: Vec<f32>,
}

impl Shape {
    /// Distance to the edge, positive inside, and the direction that points out.
    fn edge(self, x: f32, y: f32) -> (f32, f32, f32) {
        let (px, py) = (x - self.w / 2.0, y - self.h / 2.0);
        let qx = px.abs() - (self.w / 2.0 - self.r);
        let qy = py.abs() - (self.h / 2.0 - self.r);
        if qx > 0.0 && qy > 0.0 {
            let l = qx.hypot(qy).max(1e-3);
            (self.r - l, px.signum() * qx / l, py.signum() * qy / l)
        } else if qx > qy {
            (self.r - qx, px.signum(), 0.0)
        } else {
            (self.r - qy, 0.0, py.signum())
        }
    }
}

impl Pane {
    pub fn new(glass: Glass, skin: Skin, scale: Scale, size: PxSize) -> Self {
        let s = scale.factor();
        let (w, h) = (size.w as f32, size.h as f32);
        let smallest = w.min(h) / 2.0;
        let shape = Shape {
            w,
            h,
            r: (glass.radius * s).min(smallest),
        };
        let bezel = (glass.bezel * s).min(smallest);
        let margin = PxRect::new(
            -scale.px(MARGIN.side),
            -scale.px(MARGIN.top),
            size.w + 2 * scale.px(MARGIN.side),
            size.h + scale.px(MARGIN.top) + scale.px(MARGIN.bottom),
        );
        // The widest band any layer needs, after which only the middle is left.
        let reach = bezel.max(3.0 * 8.0 * s).min(smallest.max(1.0));
        let layer = |i: usize| {
            let d = i as f32 / STEPS_PER_PX;
            Layer {
                shift: bend((d / bezel).clamp(0.002, 1.0)) * glass.depth * s / 2.0,
                fill: if d >= glass.inset * s {
                    1.0
                } else {
                    below((d - (glass.inset - 5.0) * s) / (glass.soft * s))
                },
                glow: 1.0 - below(d / (8.0 * s)),
                rim: (RIM_WIDTH * s - d + 0.5).clamp(0.0, 1.0),
            }
        };
        let top_glow = (0..size.h.min(scale.px(24.0)))
            .map(|y| 1.0 - below((y as f32 + 2.0 * s) / (8.0 * s)))
            .collect();
        let shade = |colour, lower: f32, sigma: f32| Shade {
            colour,
            across: strip(margin.x, margin.w, 0.0, w, sigma * s),
            down: strip(margin.y, margin.h, lower * s, h, sigma * s),
        };
        Self {
            skin,
            scale: s,
            size,
            margin,
            shape,
            blur: glass.blur * s,
            vivid: glass.vivid,
            reach,
            layers: (0..=(reach * STEPS_PER_PX) as usize + 1)
                .map(layer)
                .collect(),
            top_glow,
            far: shade(skin.far_shadow, 16.0, 20.0),
            near: shade(skin.near_shadow, 1.0, 1.5),
        }
    }

    /// The pane and its shadow, seen from the pane's top left corner.
    pub fn outer(&self) -> PxRect {
        self.margin
    }

    /// Writes the shadow and clears the rest. `out` covers `outer()`.
    pub fn cast(&self, out: &mut [u32]) {
        let w = self.margin.w as usize;
        for (y, row) in out.chunks_exact_mut(w).enumerate() {
            for (x, p) in row.iter_mut().enumerate() {
                // The middle is about to be covered by the pane itself.
                let covered = self.depth_at(x, y) > 1.0;
                *p = if covered { 0 } else { pack(self.under(x, y)) };
            }
        }
    }

    /// Fills the pane itself. `behind` is what it covers, `size` pixels; `out` covers `outer()`
    /// and has had its shadow cast.
    pub fn pour(&self, behind: &[u32], out: &mut [u32]) {
        self.pour_into(behind, out, self.margin, true, PxRect::default());
    }

    /// Fills the pane alone, for a window whose shadow is another window. `out` covers the pane.
    /// What will lie under something else, `covered`, stays as it is.
    pub fn pour_bare(&self, behind: &[u32], out: &mut [u32], covered: PxRect) {
        let bare = PxRect::new(0, 0, self.size.w, self.size.h);
        self.pour_into(
            behind,
            out,
            bare,
            false,
            covered.intersect(bare).unwrap_or_default(),
        );
    }

    /// `frame` is what `out` covers, seen from the pane's top left corner.
    fn pour_into(
        &self,
        behind: &[u32],
        out: &mut [u32],
        frame: PxRect,
        on_shadow: bool,
        covered: PxRect,
    ) {
        let (w, h) = (self.size.w as usize, self.size.h as usize);
        if behind.len() != w * h {
            return;
        }
        let view = View::new(behind, w, h, self.blur);
        let stride = frame.w as usize;
        let (left, top) = ((-frame.x) as usize, (-frame.y) as usize);
        let Some(rows) = out.get_mut(top * stride..(top + h) * stride) else {
            return;
        };
        each_row(rows, stride, |y, row| {
            if let Some(row) = row.get_mut(left..left + w) {
                let all = 0..w;
                if (covered.y..covered.bottom()).contains(&(y as i32)) {
                    let (from, to) = (covered.x as usize, covered.right() as usize);
                    self.pour_row(&view, y, row, (0..from).chain(to..w), on_shadow);
                } else {
                    self.pour_row(&view, y, row, all, on_shadow);
                }
            }
        });
    }

    fn pour_row(
        &self,
        view: &View,
        y: usize,
        row: &mut [u32],
        columns: impl Iterator<Item = usize>,
        on_shadow: bool,
    ) {
        let (w, h) = (self.size.w as usize, self.size.h as usize);
        // Further in than this nothing bends or glows.
        let rim = self.reach.max(self.shape.r).ceil() as usize + 1;
        let flat = y >= rim.max(self.top_glow.len()) && y + rim < h;
        for x in columns {
            let Some(p) = row.get_mut(x) else {
                return;
            };
            if flat && x >= rim && x + rim < w {
                *p = self.middle(view, x, y);
                continue;
            }
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let (d, nx, ny) = self.shape.edge(fx, fy);
            let cover = (d + 0.5).clamp(0.0, 1.0);
            if cover == 0.0 {
                continue;
            }
            let [r, g, b] = self.glass_at(view, fx, fy, d.max(0.0), nx, ny);
            *p = if cover == 1.0 {
                pack([r, g, b, 1.0])
            } else {
                let under = if on_shadow {
                    let margin = self.margin;
                    self.under(x + (-margin.x) as usize, y + (-margin.y) as usize)
                } else {
                    [0.0; 4]
                };
                let mix = |g: f32, u: f32| g * cover + u * (1.0 - cover);
                pack([
                    mix(r, under[0]),
                    mix(g, under[1]),
                    mix(b, under[2]),
                    mix(1.0, under[3]),
                ])
            };
        }
    }

    /// The pane away from its rim, where only the tint is left.
    fn middle(&self, view: &View, x: usize, y: usize) -> u32 {
        let clear = self.vivid == 1.0 && self.skin.veil.a == 0.0 && self.skin.fill.a == 0.0;
        if clear && view.shrink == 1.0 {
            return view.pixels.get(y * view.w + x).copied().unwrap_or(0) | 0xff00_0000;
        }
        let mut c = enliven(view.sample(x as f32 + 0.5, y as f32 + 0.5), self.vivid);
        lay(&mut c, self.skin.veil, 1.0);
        lay(&mut c, self.skin.fill, 1.0);
        pack([c[0], c[1], c[2], 1.0])
    }

    fn glass_at(&self, view: &View, x: f32, y: f32, d: f32, nx: f32, ny: f32) -> [f32; 3] {
        let layer = if d < self.reach {
            self.layers
                .get((d * STEPS_PER_PX) as usize)
                .copied()
                .unwrap_or_default()
        } else {
            Layer {
                fill: 1.0,
                ..Layer::default()
            }
        };
        let seen = view.sample(x - nx * layer.shift, y - ny * layer.shift);
        let mut c = enliven(seen, self.vivid);
        lay(&mut c, self.skin.veil, 1.0);
        if layer.rim > 0.0 {
            lay(&mut c, self.skin.rim, layer.rim * self.rim_light(x, y));
        }
        lay(&mut c, self.skin.fill, layer.fill);
        if layer.glow > 0.004 {
            lay(&mut c, self.skin.glow, layer.glow);
        }
        if let Some(glow) = self.top_glow.get(y as usize) {
            lay(&mut c, self.skin.glow, *glow);
        }
        c
    }

    /// Light falls from the top left and leaves at the bottom right.
    fn rim_light(&self, x: f32, y: f32) -> f32 {
        let t = (x + y) / (self.shape.w + self.shape.h);
        (1.0 - t / 0.34).max((t - 0.64) / 0.36).clamp(0.0, 1.0)
    }

    /// Distance to the pane's edge from a spot of `outer()`, positive inside.
    fn depth_at(&self, x: usize, y: usize) -> f32 {
        let (fx, fy) = (
            x as f32 + self.margin.x as f32 + 0.5,
            y as f32 + self.margin.y as f32 + 0.5,
        );
        self.shape.edge(fx, fy).0
    }

    /// Shadow and outline at a spot of `outer()`, colour already multiplied by alpha.
    fn under(&self, x: usize, y: usize) -> [f32; 4] {
        let mut c = [0.0; 4];
        for shade in [&self.far, &self.near] {
            let a = shade.across.get(x).unwrap_or(&0.0) * shade.down.get(y).unwrap_or(&0.0);
            over(&mut c, shade.colour, a);
        }
        let outside = -self.depth_at(x, y);
        let width = EDGE_WIDTH * self.scale;
        over(
            &mut c,
            self.skin.edge,
            (width - outside + 0.5).clamp(0.0, 1.0),
        );
        c
    }
}

/// A blurred box: the shadow of something that lies on a panel.
pub struct Blur {
    margin: PxRect,
    shade: Shade,
}

impl Blur {
    /// `down` and `blur` as in CSS, where the blur is twice the width of the bell curve.
    pub fn new(size: PxSize, scale: Scale, down: f32, blur: f32) -> Self {
        let s = scale.factor();
        let margin = PxRect::new(0, 0, size.w, size.h).grow(scale.px(down + 1.5 * blur));
        let sigma = blur / 2.0 * s;
        Self {
            margin,
            shade: Shade {
                // The colour comes with `render`.
                colour: WHITE,
                across: strip(margin.x, margin.w, 0.0, size.w as f32, sigma),
                down: strip(margin.y, margin.h, down * s, size.h as f32, sigma),
            },
        }
    }

    /// The shadow, seen from the box's top left corner.
    pub fn outer(&self) -> PxRect {
        self.margin
    }

    pub fn render(&self, colour: Colour) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.margin.size().area().unwrap_or(0));
        for down in &self.shade.down {
            out.extend(self.shade.across.iter().map(|across| {
                let mut c = [0.0; 4];
                over(&mut c, colour, across * down);
                pack(c)
            }));
        }
        out
    }
}

/// The main button: solid colour under a thin shine, with a glow in its own colour around it.
pub struct Gloss {
    scale: f32,
    size: PxSize,
    margin: PxRect,
    shape: Shape,
    glow: Shade,
}

impl Gloss {
    pub fn new(radius: f32, scale: Scale, size: PxSize) -> Self {
        let s = scale.factor();
        let (w, h) = (size.w as f32, size.h as f32);
        let room = scale.px(22.0);
        let margin = PxRect::new(0, 0, size.w, size.h).grow(room);
        Self {
            scale: s,
            size,
            margin,
            shape: Shape {
                w,
                h,
                r: (radius * s).min(w.min(h) / 2.0),
            },
            glow: Shade {
                colour: SNAP.alpha(0.34),
                across: strip(margin.x, margin.w, 0.0, w, 7.0 * s),
                down: strip(margin.y, margin.h, 4.0 * s, h, 7.0 * s),
            },
        }
    }

    /// The button and its glow, seen from the button's top left corner.
    pub fn outer(&self) -> PxRect {
        self.margin
    }

    pub fn render(&self) -> Vec<u32> {
        let s = self.scale;
        let inner = PxRect::new(0, 0, self.size.w, self.size.h);
        let mut out = Vec::with_capacity(self.margin.size().area().unwrap_or(0));
        for (j, down) in self.glow.down.iter().enumerate() {
            for (i, across) in self.glow.across.iter().enumerate() {
                let (x, y) = (i as i32 + self.margin.x, j as i32 + self.margin.y);
                let mut c = [0.0; 4];
                over(&mut c, self.glow.colour, across * down);
                if inner.contains(PxPoint::new(x, y)) {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let d = self.shape.edge(fx, fy).0;
                    let cover = (d + 0.5).clamp(0.0, 1.0);
                    let near = |d: f32, sigma: f32| 1.0 - below(d / (sigma * s));
                    over(&mut c, SNAP, cover);
                    let lower = self.shape.edge(fx, fy + s).0;
                    over(&mut c, SHINE_FOOT, near(lower, 0.5) * cover);
                    over(&mut c, WHITE.alpha(0.28), near(d, 5.0) * cover);
                    let upper = self.shape.edge(fx, fy - s).0;
                    over(&mut c, WHITE.alpha(0.75), near(upper, 0.5) * cover);
                }
                out.push(pack(c));
            }
        }
        out
    }
}

/// How far light moves sideways through the bezel, 1 at the very edge and 0 where it is flat.
fn bend(t: f32) -> f32 {
    let u = 1.0 - t;
    let slope = (u / (1.0 - u * u).max(1e-6).sqrt()).atan();
    (slope - (slope.sin() / REFRACTION).asin()).tan() / STRONGEST_BEND
}

/// Share of a bell curve that lies below `z` widths.
fn below(z: f32) -> f32 {
    // Close enough to the real integral that no eye can tell: at most 0.0002 off.
    1.0 / (1.0 + (-0.07056 * z * z * z - 1.5976 * z).exp())
}

/// One side of a blurred box, as a strip of pixels that starts at `from`.
fn strip(from: i32, n: i32, start: f32, length: f32, sigma: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let at = (from + i) as f32 + 0.5 - start;
            below(at / sigma) * below((length - at) / sigma)
        })
        .collect()
}

fn lay(c: &mut [f32; 3], colour: Colour, share: f32) {
    let a = colour.a * share;
    for (to, from) in c.iter_mut().zip([colour.r, colour.g, colour.b]) {
        *to += (from - *to) * a;
    }
}

fn over(c: &mut [f32; 4], colour: Colour, share: f32) {
    let a = colour.a * share;
    for (to, from) in c.iter_mut().zip([colour.r, colour.g, colour.b, 1.0]) {
        *to = from * a + *to * (1.0 - a);
    }
}

fn enliven(c: [f32; 3], vivid: f32) -> [f32; 3] {
    let grey = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
    c.map(|v| (grey + (v - grey) * vivid).clamp(0.0, 1.0))
}

fn pack(c: [f32; 4]) -> u32 {
    let [r, g, b, a] = c.map(|v| (v * 255.0 + 0.5) as u8);
    u32::from_le_bytes([b, g, r, a])
}

/// What is behind the glass, blurred, with the edges repeated outward.
struct View<'a> {
    pixels: Cow<'a, [u32]>,
    w: usize,
    h: usize,
    shrink: f32,
}

impl<'a> View<'a> {
    fn new(source: &'a [u32], w: usize, h: usize, sigma: f32) -> Self {
        // A wide blur hides the lost detail, and a quarter of the pixels is a quarter of the work.
        let halve = sigma >= 5.0 && w >= 8 && h >= 8;
        let (mut pixels, w, h, shrink) = if halve {
            let (hw, hh) = (w / 2, h / 2);
            (Cow::Owned(shrink_by_two(source, w, hw, hh)), hw, hh, 2.0)
        } else {
            (Cow::Borrowed(source), w, h, 1.0)
        };
        let sigma = sigma / shrink;
        if sigma > 0.0 {
            let radius = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0)
                .round()
                .max(1.0) as usize;
            let mut turned = vec![0; pixels.len()];
            let pixels = pixels.to_mut();
            for _ in 0..3 {
                blur_and_turn(pixels, w, h, radius, &mut turned);
                blur_and_turn(&turned, h, w, radius, pixels);
            }
        }
        Self {
            pixels,
            w,
            h,
            shrink,
        }
    }

    /// Smoothly between the four nearest pixels.
    fn sample(&self, x: f32, y: f32) -> [f32; 3] {
        let x = (x / self.shrink - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = (y / self.shrink - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let mut c = [0.0; 3];
        for (px, py, share) in [
            (x0, y0, (1.0 - fx) * (1.0 - fy)),
            (x1, y0, fx * (1.0 - fy)),
            (x0, y1, (1.0 - fx) * fy),
            (x1, y1, fx * fy),
        ] {
            let [b, g, r, _] = self
                .pixels
                .get(py * self.w + px)
                .copied()
                .unwrap_or(0)
                .to_le_bytes();
            for (to, v) in c.iter_mut().zip([r, g, b]) {
                *to += f32::from(v) * share / 255.0;
            }
        }
        c
    }
}

fn shrink_by_two(source: &[u32], w: usize, hw: usize, hh: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(hw * hh);
    for rows in source.chunks_exact(w * 2).take(hh) {
        let (a, b) = rows.split_at(w);
        out.extend(
            a.chunks_exact(2)
                .zip(b.chunks_exact(2))
                .take(hw)
                .map(|(p, q)| average([p[0], p[1], q[0], q[1]])),
        );
    }
    out
}

fn average(four: [u32; 4]) -> u32 {
    let (mut even, mut odd) = (0x0002_0002, 0x0002_0002);
    for p in four {
        even += p & 0x00ff_00ff;
        odd += (p >> 8) & 0x00ff_00ff;
    }
    (even >> 2) & 0x00ff_00ff | ((odd >> 2) & 0x00ff_00ff) << 8
}

/// Averages along every row and writes the result as columns, so running it twice is a full pass.
fn blur_and_turn(source: &[u32], w: usize, h: usize, radius: usize, out: &mut [u32]) {
    let width = (2 * radius + 1) as u32;
    // Division by multiplying: exact enough for sums of 8-bit values.
    let share = (1u64 << 32) / u64::from(width) + 1;
    let channels = |p: u32| [p & 0xff, (p >> 8) & 0xff, (p >> 16) & 0xff];
    for (y, row) in source.chunks_exact(w).enumerate() {
        let at = |i: usize| channels(row[i.min(w - 1)]);
        let mut sum = at(0).map(|v| v * (radius as u32 + 1));
        for i in 1..=radius {
            for (s, v) in sum.iter_mut().zip(at(i)) {
                *s += v;
            }
        }
        for x in 0..w {
            let [b, g, r] = sum.map(|s| ((u64::from(s) * share) >> 32) as u32);
            out[x * h + y] = 0xff00_0000 | r << 16 | g << 8 | b;
            let (come, go) = (at(x + radius + 1), at(x.saturating_sub(radius)));
            for ((s, c), g) in sum.iter_mut().zip(come).zip(go) {
                *s = *s + c - g;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{LENS_SKIN, Theme};

    const SIZE: PxSize = PxSize::new(120, 60);

    fn poured(glass: Glass, skin: Skin, behind: impl Fn(i32, i32) -> u32) -> (Pane, Vec<u32>) {
        let pane = Pane::new(glass, skin, Scale::ONE, SIZE);
        let back: Vec<u32> = (0..SIZE.h)
            .flat_map(|y| (0..SIZE.w).map(move |x| (x, y)))
            .map(|(x, y)| behind(x, y))
            .collect();
        let mut out = vec![0; pane.outer().size().area().unwrap()];
        pane.cast(&mut out);
        pane.pour(&back, &mut out);
        (pane, out)
    }

    fn at(pane: &Pane, out: &[u32], x: i32, y: i32) -> [u8; 4] {
        let o = pane.outer();
        out[((y - o.y) * o.w + x - o.x) as usize].to_le_bytes()
    }

    #[test]
    fn light_bends_most_at_the_edge_and_not_at_all_in_the_flat_part() {
        assert!((0.85..1.0).contains(&bend(0.002)), "{}", bend(0.002));
        assert!(bend(1.0).abs() < 1e-3);
        assert!(bend(0.2) > bend(0.5) && bend(0.5) > bend(0.8));
    }

    #[test]
    fn the_bell_curve_is_close() {
        for (z, real) in [(0.0, 0.5), (1.0, 0.8413), (-1.0, 0.1587), (2.0, 0.9772)] {
            assert!((below(z) - real).abs() < 0.0005, "{z}: {}", below(z));
        }
    }

    #[test]
    fn the_rim_shows_what_is_further_in() {
        // A dark block in the middle of white, seen through clear glass.
        let dark = |x: i32, _| {
            if (15..105).contains(&x) {
                0xff00_0000
            } else {
                0xffff_ffff
            }
        };
        let clear = Skin {
            rim: LENS_SKIN.veil,
            glow: LENS_SKIN.veil,
            ..LENS_SKIN
        };
        let (pane, out) = poured(Glass::LENS, clear, dark);
        assert_eq!(at(&pane, &out, 60, 30)[0], 0);
        // Without bending, x = 2 would show white.
        assert!(at(&pane, &out, 2, 30)[0] < 40);
    }

    #[test]
    fn the_pane_is_opaque_and_fades_to_nothing_around_it() {
        let (pane, out) = poured(Glass::PANEL, Theme::LIGHT.panel, |_, _| 0xff33_6699);
        assert_eq!(at(&pane, &out, 60, 30)[3], 255);
        assert_eq!(at(&pane, &out, 0, 30)[3], 255);
        let shadow = at(&pane, &out, 60, SIZE.h + 10)[3];
        assert!((20..80).contains(&shadow), "{shadow}");
        let o = pane.outer();
        assert!(at(&pane, &out, o.x, o.y)[3] <= 2);
        assert!(at(&pane, &out, 60, o.bottom() - 1)[3] <= 5);
    }

    #[test]
    fn blur_keeps_flat_colour_flat() {
        let flat = vec![0xff12_3456; 40 * 30];
        for sigma in [0.0, 1.0, 12.0] {
            let v = View::new(&flat, 40, 30, sigma);
            assert!(v.pixels.iter().all(|p| *p == 0xff12_3456), "{sigma}");
        }
    }

    #[test]
    fn every_size_and_a_wrong_backdrop_are_safe() {
        for (w, h) in [(1, 1), (3, 200), (200, 3), (9, 9)] {
            let size = PxSize::new(w, h);
            let pane = Pane::new(Glass::PANEL, Theme::DARK.panel, Scale::from_dpi(168), size);
            let mut out = vec![0; pane.outer().size().area().unwrap()];
            pane.cast(&mut out);
            pane.pour(&vec![0xff00_ff00; (w * h) as usize], &mut out);
            pane.pour(&[], &mut out);
        }
    }
}
