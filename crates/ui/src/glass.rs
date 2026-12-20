//! Frosted glass, computed pixel by pixel: what is behind it gets blurred and tinted, and the pane has a
//! thin edge and a shadow.
//!
//! Works on plain pixel buffers, so it can be tested without a window.

use std::borrow::Cow;

use domain::{
    geometry::{PxRect, PxSize, Scale},
    rows::each_row,
};

use crate::theme::{Colour, SNAP, Skin, WHITE};

/// The shape of one pane and what it does to what is behind it, in design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub radius: f32,
    pub blur: f32,
    /// How much stronger colours look through it. 1 leaves them as they are.
    pub vivid: f32,
    /// How wide the line around it is.
    pub edge: f32,
}

impl Glass {
    pub const PANEL: Self = Self {
        radius: crate::theme::corner::WINDOW,
        blur: 16.0,
        vivid: 1.4,
        edge: 1.0,
    };

    /// A pane for buttons on the app's own paper. A wide blur would leave nothing of the paper's lines.
    pub const CLEAR: Self = Self {
        blur: 4.0,
        ..Self::PANEL
    };

    /// A small pane.
    pub const STRIP: Self = Self {
        radius: crate::theme::corner::BUTTON,
        ..Self::PANEL
    };

    pub const LENS: Self = Self {
        radius: crate::theme::corner::LENS,
        blur: 0.0,
        // People pick colours with it, so they have to be true.
        vivid: 1.0,
        edge: 2.5,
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

/// One pane at one size and scale, ready to be poured again and again.
pub struct Pane {
    skin: Skin,
    size: PxSize,
    margin: PxRect,
    shape: Shape,
    blur: f32,
    vivid: f32,
    edge: f32,
    far: Shade,
    near: Shade,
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
    /// Distance to the edge, positive inside.
    fn depth(self, x: f32, y: f32) -> f32 {
        let (px, py) = (x - self.w / 2.0, y - self.h / 2.0);
        let qx = px.abs() - (self.w / 2.0 - self.r);
        let qy = py.abs() - (self.h / 2.0 - self.r);
        if qx > 0.0 && qy > 0.0 {
            self.r - qx.hypot(qy)
        } else {
            self.r - qx.max(qy)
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
        let margin = PxRect::new(
            -scale.px(MARGIN.side),
            -scale.px(MARGIN.top),
            size.w + 2 * scale.px(MARGIN.side),
            size.h + scale.px(MARGIN.top) + scale.px(MARGIN.bottom),
        );
        let shade = |colour, lower: f32, sigma: f32| Shade {
            colour,
            across: strip(margin.x, margin.w, 0.0, w, sigma * s),
            down: strip(margin.y, margin.h, lower * s, h, sigma * s),
        };
        Self {
            skin,
            size,
            margin,
            shape,
            blur: glass.blur * s,
            vivid: glass.vivid,
            edge: glass.edge * s,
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
        // Only the corners are round.
        let round = self.shape.r.ceil() as usize;
        let is_straight = y >= round && y + round < h;
        for x in columns {
            let Some(p) = row.get_mut(x) else {
                return;
            };
            if is_straight || (x >= round && x + round < w) {
                *p = pack_solid(self.seen(view, x, y));
                continue;
            }
            let cover = (self.shape.depth(x as f32 + 0.5, y as f32 + 0.5) + 0.5).clamp(0.0, 1.0);
            if cover == 0.0 {
                continue;
            }
            let under = if on_shadow && cover < 1.0 {
                let margin = self.margin;
                self.under(x + (-margin.x) as usize, y + (-margin.y) as usize)
            } else {
                [0.0; 4]
            };
            let [r, g, b] = self.seen(view, x, y);
            let mix = |over: f32, under: f32| over * cover + under * (1.0 - cover);
            *p = pack([
                mix(r, under[0]),
                mix(g, under[1]),
                mix(b, under[2]),
                mix(1.0, under[3]),
            ]);
        }
    }

    /// What people see through the glass at one spot.
    fn seen(&self, view: &View, x: usize, y: usize) -> [f32; 3] {
        let mut c = view.sample(x, y);
        if self.vivid != 1.0 {
            c = enliven(c, self.vivid);
        }
        lay(&mut c, self.skin.fill);
        c
    }

    /// Distance to the pane's edge from a spot of `outer()`, positive inside.
    fn depth_at(&self, x: usize, y: usize) -> f32 {
        let (fx, fy) = (
            x as f32 + self.margin.x as f32 + 0.5,
            y as f32 + self.margin.y as f32 + 0.5,
        );
        self.shape.depth(fx, fy)
    }

    /// Shadow and outline at a spot of `outer()`, colour already multiplied by alpha.
    fn under(&self, x: usize, y: usize) -> [f32; 4] {
        let mut c = [0.0; 4];
        for shade in [&self.far, &self.near] {
            let a = shade.across.get(x).unwrap_or(&0.0) * shade.down.get(y).unwrap_or(&0.0);
            over(&mut c, shade.colour, a);
        }
        let outside = -self.depth_at(x, y);
        over(
            &mut c,
            self.skin.edge,
            (self.edge - outside + 0.5).clamp(0.0, 1.0),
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

/// The main button: one solid colour, with a little of that colour around it.
pub struct Plate {
    margin: PxRect,
    shape: Shape,
    glow: Shade,
}

impl Plate {
    pub fn new(radius: f32, scale: Scale, size: PxSize) -> Self {
        let s = scale.factor();
        let (w, h) = (size.w as f32, size.h as f32);
        let margin = PxRect::new(0, 0, size.w, size.h).grow(scale.px(18.0));
        Self {
            margin,
            shape: Shape {
                w,
                h,
                r: (radius * s).min(w.min(h) / 2.0),
            },
            glow: Shade {
                colour: SNAP.alpha(0.26),
                across: strip(margin.x, margin.w, 0.0, w, 5.0 * s),
                down: strip(margin.y, margin.h, 3.0 * s, h, 5.0 * s),
            },
        }
    }

    /// The button and its glow, seen from the button's top left corner.
    pub fn outer(&self) -> PxRect {
        self.margin
    }

    pub fn render(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.margin.size().area().unwrap_or(0));
        for (down, y) in self.glow.down.iter().zip(self.margin.y..) {
            for (across, x) in self.glow.across.iter().zip(self.margin.x..) {
                let mut c = [0.0; 4];
                over(&mut c, self.glow.colour, across * down);
                let depth = self.shape.depth(x as f32 + 0.5, y as f32 + 0.5);
                over(&mut c, SNAP, (depth + 0.5).clamp(0.0, 1.0));
                out.push(pack(c));
            }
        }
        out
    }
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

fn lay(c: &mut [f32; 3], colour: Colour) {
    for (to, from) in c.iter_mut().zip([colour.r, colour.g, colour.b]) {
        *to += (from - *to) * colour.a;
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

fn pack_solid([r, g, b]: [f32; 3]) -> u32 {
    pack([r, g, b, 1.0])
}

/// What is behind the glass, blurred, with the edges repeated outward.
struct View<'a> {
    pixels: Cow<'a, [u32]>,
    w: usize,
    h: usize,
    shrink: f32,
}

/// A blur this wide still hides what is lost when the picture is made half as large.
const HIDES_HALF: f32 = 8.0;

impl<'a> View<'a> {
    fn new(source: &'a [u32], w: usize, h: usize, sigma: f32) -> Self {
        let (mut pixels, mut w, mut h) = (Cow::Borrowed(source), w, h);
        let (mut sigma, mut shrink) = (sigma, 1.0);
        // A quarter of the pixels is a quarter of the work.
        while sigma >= HIDES_HALF && w >= 8 && h >= 8 {
            let (hw, hh) = (w / 2, h / 2);
            pixels = Cow::Owned(shrink_by_two(&pixels, w, hw, hh));
            (w, h) = (hw, hh);
            (sigma, shrink) = (sigma / 2.0, shrink * 2.0);
        }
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
    fn sample(&self, x: usize, y: usize) -> [f32; 3] {
        if self.shrink == 1.0 {
            return self.channels(x, y);
        }
        let inside = |v: usize, side: usize| {
            ((v as f32 + 0.5) / self.shrink - 0.5).clamp(0.0, (side - 1) as f32)
        };
        let (x, y) = (inside(x, self.w), inside(y, self.h));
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
            for (to, v) in c.iter_mut().zip(self.channels(px, py)) {
                *to += v * share;
            }
        }
        c
    }

    /// Red, green and blue of one pixel.
    fn channels(&self, x: usize, y: usize) -> [f32; 3] {
        let pixel = self.pixels.get(y * self.w + x).copied().unwrap_or(0);
        let [b, g, r, _] = pixel.to_le_bytes();
        [r, g, b].map(|v| f32::from(v) / 255.0)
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
    fn the_bell_curve_is_close() {
        for (z, real) in [(0.0, 0.5), (1.0, 0.8413), (-1.0, 0.1587), (2.0, 0.9772)] {
            assert!((below(z) - real).abs() < 0.0005, "{z}: {}", below(z));
        }
    }

    #[test]
    fn the_magnifier_shows_every_colour_as_it_is_up_to_its_edge() {
        let behind = |x: i32, y: i32| 0xff00_0000 | (x * 517 + y * 90_001) as u32;
        let (pane, out) = poured(Glass::LENS, LENS_SKIN, behind);
        for (x, y) in [(60, 30), (0, 30), (119, 30), (60, 0), (60, 59), (20, 20)] {
            assert_eq!(u32::from_le_bytes(at(&pane, &out, x, y)), behind(x, y));
        }
    }

    #[test]
    fn nothing_sharp_can_be_seen_through_a_panel() {
        // Lines as fine as writing, in the strongest colours there are.
        let lines = |x: i32, _| if x % 4 < 2 { 0xff00_0000 } else { 0xffff_ffff };
        let (pane, out) = poured(Glass::PANEL, Theme::LIGHT.panel, lines);
        let row: Vec<u8> = (20..100).map(|x| at(&pane, &out, x, 30)[0]).collect();
        let (least, most) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        assert!(most - least <= 2, "{least} to {most}");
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
