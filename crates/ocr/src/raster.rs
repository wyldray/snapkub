//! Reading pixels out of a picture: their colour, a window of the picture enlarged for the
//! detector, and the check for windows that hold nothing but one flat colour.

use domain::picture::Picture;

const WHITE: u32 = 0xFFFF_FFFF;

/// What the detector was trained with, in the order blue, green, red. The channels must not be
/// swapped: the numbers belong to the channels as they are stored.
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];

/// Blue, green and red of a pixel, from 0 to 255. See-through parts are shown over white.
pub fn bgr(argb: u32) -> [f32; 3] {
    let [blue, green, red, alpha] = argb.to_le_bytes();
    let channels = [f32::from(blue), f32::from(green), f32::from(red)];
    if alpha == 255 {
        return channels;
    }
    let alpha = f32::from(alpha) / 255.0;
    channels.map(|c| c * alpha + 255.0 * (1.0 - alpha))
}

/// How bright a pixel looks, from 0 to 255.
pub fn luma(argb: u32) -> f32 {
    let [blue, green, red] = bgr(argb);
    0.299 * red + 0.587 * green + 0.114 * blue
}

/// A rectangle of the picture as the detector sees it: the picture with a white margin all
/// round, enlarged by `scale`. `left` and `top` count in enlarged pixels from the margin's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub left: i64,
    pub top: i64,
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    /// Width of the white margin, in picture pixels.
    pub margin: i64,
}

impl Window {
    /// Where a point of the window lies in the picture. `x` and `y` count whole enlarged pixels.
    fn source(&self, x: f64, y: f64) -> (f64, f64) {
        let scale = f64::from(self.scale);
        let margin = self.margin as f64;
        (
            (self.left as f64 + x + 0.5) / scale - 0.5 - margin,
            (self.top as f64 + y + 0.5) / scale - 0.5 - margin,
        )
    }

    /// The part of the picture the window can see, rounded outwards: left, top, right, bottom.
    pub fn source_area(&self) -> (i64, i64, i64, i64) {
        let (left, top) = self.source(-1.0, -1.0);
        let (right, bottom) = self.source(self.width as f64 + 1.0, self.height as f64 + 1.0);
        (
            left.floor() as i64,
            top.floor() as i64,
            right.ceil() as i64,
            bottom.ceil() as i64,
        )
    }
}

pub struct Raster<'a> {
    argb: &'a [u32],
    width: usize,
    height: usize,
}

impl<'a> Raster<'a> {
    pub fn new(picture: &'a Picture) -> Option<Self> {
        let size = picture.size();
        let (width, height) = (usize::try_from(size.w).ok()?, usize::try_from(size.h).ok()?);
        if width == 0 || height == 0 || width.checked_mul(height)? != picture.argb().len() {
            return None;
        }
        Some(Self {
            argb: picture.argb(),
            width,
            height,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// One row, or nothing when the row is not in the picture.
    pub fn row(&self, y: i64) -> Option<&'a [u32]> {
        let y = usize::try_from(y).ok().filter(|y| *y < self.height)?;
        self.argb.get(y * self.width..(y + 1) * self.width)
    }

    /// A pixel, taking the nearest one of the picture when the place lies outside it.
    pub fn pixel_clamped(&self, x: i64, y: i64) -> u32 {
        let x = x.clamp(0, self.width as i64 - 1);
        let y = y.clamp(0, self.height as i64 - 1);
        self.row(y)
            .and_then(|row| row.get(x as usize))
            .copied()
            .unwrap_or(WHITE)
    }

    /// True when every pixel of the area (the part inside the picture) is within `tolerance` of
    /// the first one in each channel. Nothing can be read in such an area.
    pub fn is_flat(&self, area: (i64, i64, i64, i64), tolerance: i32) -> bool {
        let (left, top, right, bottom) = area;
        let left = left.clamp(0, self.width as i64) as usize;
        let right = right.clamp(0, self.width as i64) as usize;
        let top = top.clamp(0, self.height as i64);
        let bottom = bottom.clamp(0, self.height as i64);
        if left >= right || top >= bottom {
            return true;
        }
        let mut reference = None;
        for y in top..bottom {
            let Some(cells) = self.row(y).and_then(|row| row.get(left..right)) else {
                continue;
            };
            for &pixel in cells {
                let first = *reference.get_or_insert(pixel);
                if pixel != first
                    && pixel
                        .to_le_bytes()
                        .iter()
                        .zip(first.to_le_bytes())
                        .any(|(a, b)| (i32::from(*a) - i32::from(b)).abs() > tolerance)
                {
                    return false;
                }
            }
        }
        true
    }

    /// Writes the window as the detector wants it: blue, green and red planes one after another,
    /// each pixel as `(value / 255 - mean) / deviation`. Places outside the picture are white.
    /// `out` must hold three planes of `window.width` by `window.height`.
    pub fn fill_detector_input(&self, window: &Window, out: &mut [f32]) {
        let (width, height) = (window.width, window.height);
        let plane = width * height;
        if width == 0 || out.len() != 3 * plane {
            return;
        }
        let gain: [f32; 3] = std::array::from_fn(|c| 1.0 / (255.0 * DEVIATION[c]));
        let shift: [f32; 3] = std::array::from_fn(|c| -MEAN[c] / DEVIATION[c]);
        let columns: Vec<(i64, f32)> = (0..width)
            .map(|u| {
                let x = window.source(u as f64, 0.0).0;
                (x.floor() as i64, (x - x.floor()) as f32)
            })
            .collect();
        let (blue_plane, rest) = out.split_at_mut(plane);
        let (green_plane, red_plane) = rest.split_at_mut(plane);
        let rows = blue_plane
            .chunks_exact_mut(width)
            .zip(green_plane.chunks_exact_mut(width))
            .zip(red_plane.chunks_exact_mut(width));
        for (v, ((blue_row, green_row), red_row)) in rows.enumerate() {
            let y = window.source(0.0, v as f64).1;
            let (y0, fy) = (y.floor() as i64, (y - y.floor()) as f32);
            let (upper, lower) = (self.row(y0), self.row(y0 + 1));
            let fetch = |row: Option<&[u32]>, x: i64| {
                row.and_then(|r| usize::try_from(x).ok().and_then(|x| r.get(x)))
                    .copied()
                    .unwrap_or(WHITE)
            };
            let cells = blue_row
                .iter_mut()
                .zip(green_row.iter_mut())
                .zip(red_row.iter_mut())
                .zip(&columns);
            for (((blue, green), red), &(x0, fx)) in cells {
                let colour = if fx == 0.0 && fy == 0.0 {
                    bgr(fetch(upper, x0))
                } else {
                    let a = bgr(fetch(upper, x0));
                    let b = bgr(fetch(upper, x0 + 1));
                    let c = bgr(fetch(lower, x0));
                    let d = bgr(fetch(lower, x0 + 1));
                    std::array::from_fn(|k| {
                        let top = a[k] + (b[k] - a[k]) * fx;
                        let bottom = c[k] + (d[k] - c[k]) * fx;
                        top + (bottom - top) * fy
                    })
                };
                *blue = colour[0] * gain[0] + shift[0];
                *green = colour[1] * gain[1] + shift[1];
                *red = colour[2] * gain[2] + shift[2];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::geometry::PxSize;

    fn picture(width: i32, height: i32, pixel: impl Fn(i32, i32) -> u32) -> Picture {
        let argb = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect();
        Picture::new(PxSize::new(width, height), argb).expect("a picture")
    }

    #[test]
    fn colours_come_out_as_blue_green_red_and_see_through_shows_white() {
        assert_eq!(bgr(0xFF10_2030), [48.0, 32.0, 16.0]);
        assert_eq!(bgr(0x0010_2030), [255.0, 255.0, 255.0]);
        assert!((luma(0xFFFF_FFFF) - 255.0).abs() < 0.01);
        assert!(luma(0xFF00_0000).abs() < 0.01);
    }

    #[test]
    fn rows_and_clamped_pixels_stay_inside_the_picture() {
        let p = picture(3, 2, |x, y| 0xFF00_0000 | (y * 3 + x) as u32);
        let raster = Raster::new(&p).expect("a raster");
        assert_eq!(raster.row(1).map(<[u32]>::len), Some(3));
        assert!(raster.row(-1).is_none() && raster.row(2).is_none());
        assert_eq!(raster.pixel_clamped(-5, -5), 0xFF00_0000);
        assert_eq!(raster.pixel_clamped(99, 99), 0xFF00_0005);
    }

    #[test]
    fn an_area_of_one_colour_is_flat_and_one_dot_makes_it_not() {
        let flat = picture(8, 8, |_, _| 0xFF20_2020);
        let raster = Raster::new(&flat).expect("a raster");
        assert!(raster.is_flat((0, 0, 8, 8), 2));
        assert!(raster.is_flat((-50, -50, 90, 90), 2));
        assert!(
            raster.is_flat((20, 20, 30, 30), 2),
            "outside the picture has nothing"
        );
        let dotted = picture(8, 8, |x, y| {
            if (x, y) == (3, 4) {
                0xFF28_2020
            } else {
                0xFF20_2020
            }
        });
        let raster = Raster::new(&dotted).expect("a raster");
        assert!(!raster.is_flat((0, 0, 8, 8), 2));
        assert!(raster.is_flat((0, 0, 3, 8), 2));
        // A change of one level is not text.
        let faint = picture(8, 8, |x, _| 0xFF20_2020 + x as u32 % 2);
        assert!(
            Raster::new(&faint)
                .expect("a raster")
                .is_flat((0, 0, 8, 8), 2)
        );
    }

    #[test]
    fn a_window_at_scale_one_copies_pixels_and_normalises_them() {
        let white = picture(4, 4, |_, _| 0xFFFF_FFFF);
        let raster = Raster::new(&white).expect("a raster");
        let window = Window {
            left: 0,
            top: 0,
            width: 4,
            height: 4,
            scale: 1.0,
            margin: 0,
        };
        let mut out = vec![0.0; 3 * 16];
        raster.fill_detector_input(&window, &mut out);
        for (channel, chunk) in out.chunks(16).enumerate() {
            let expected = (1.0 - MEAN[channel]) / DEVIATION[channel];
            assert!(
                chunk.iter().all(|v| (v - expected).abs() < 1e-4),
                "channel {channel}"
            );
        }
    }

    #[test]
    fn a_window_over_the_margin_is_white_and_the_picture_sits_inside_it() {
        // A black 2 by 2 picture with a margin of 2 pixels: the black square is at 2..4.
        let black = picture(2, 2, |_, _| 0xFF00_0000);
        let raster = Raster::new(&black).expect("a raster");
        let window = Window {
            left: 0,
            top: 0,
            width: 6,
            height: 6,
            scale: 1.0,
            margin: 2,
        };
        let mut out = vec![0.0; 3 * 36];
        raster.fill_detector_input(&window, &mut out);
        let blue = out.get(..36).expect("the blue plane");
        let dark = -MEAN[0] / DEVIATION[0];
        let light = (1.0 - MEAN[0]) / DEVIATION[0];
        assert!((blue[2 * 6 + 2] - dark).abs() < 1e-4);
        assert!((blue[3 * 6 + 3] - dark).abs() < 1e-4);
        assert!((blue[0] - light).abs() < 1e-4);
        assert!((blue[4 * 6 + 4] - light).abs() < 1e-4);
    }

    #[test]
    fn enlarging_blends_neighbours_and_keeps_the_edges() {
        // Black on the left half, white on the right: at scale 2 the middle must be grey.
        let split = picture(4, 4, |x, _| if x < 2 { 0xFF00_0000 } else { 0xFFFF_FFFF });
        let raster = Raster::new(&split).expect("a raster");
        let window = Window {
            left: 2,
            top: 2,
            width: 4,
            height: 2,
            scale: 2.0,
            margin: 0,
        };
        let mut out = vec![0.0; 3 * 8];
        raster.fill_detector_input(&window, &mut out);
        let grey = |v: f32| (v * DEVIATION[0] + MEAN[0]) * 255.0;
        let first_row: Vec<f32> = out.iter().take(4).map(|v| grey(*v)).collect();
        // The source columns are 0.75, 1.25, 1.75 and 2.25.
        assert!(first_row[0] < 1.0, "{first_row:?}");
        assert!((first_row[1] - 63.75).abs() < 0.5, "{first_row:?}");
        assert!((first_row[2] - 191.25).abs() < 0.5, "{first_row:?}");
        assert!(first_row[3] > 254.0, "{first_row:?}");
    }

    #[test]
    fn the_source_area_covers_what_the_window_reads() {
        let window = Window {
            left: 100,
            top: 40,
            width: 64,
            height: 32,
            scale: 2.0,
            margin: 10,
        };
        let (left, top, right, bottom) = window.source_area();
        assert!(
            left <= 40 && right >= 72 && top <= 10 && bottom >= 26,
            "{left} {top} {right} {bottom}"
        );
    }
}
