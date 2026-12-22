//! Crisp shapes, icons and Thai text on a bitmap. Wraps Direct2D's software renderer, so no
//! graphics card and none of its memory is involved.

use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    mem::ManuallyDrop,
    rc::Rc,
};

use application::ports::PortError;
use domain::{
    document::{FontName, Shades},
    geometry::{DipPoint, DipRect, PxPoint, PxRect, PxSize, Scale},
    picture::{Picture, Trace},
    scaling::{fit, scaled},
    typing,
};
use platform::dib::Dib;
use windows::{
    Win32::{
        Foundation::{D2DERR_RECREATE_TARGET, RECT},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED,
                    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
                    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE,
                D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_BRUSH_PROPERTIES,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
                D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND,
                D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_NONE,
                D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_LAYER_PARAMETERS, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
                D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap,
                ID2D1DCRenderTarget, ID2D1Factory, ID2D1Geometry, ID2D1PathGeometry,
                ID2D1SolidColorBrush, ID2D1StrokeStyle,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection1, IDWriteTextFormat,
                IDWriteTextLayout,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
    },
    core::{BOOL, Error, HSTRING, Interface, w},
};
use windows_numerics::{Matrix3x2, Vector2};

use crate::{
    fonts::{self, Face, Installed},
    letters::{self, Letters},
    svg_path::{Step, read},
    theme::Colour,
};

const FONT_FILES: [&[u8]; 2] = [
    include_bytes!("../../../assets/fonts/Prompt-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Prompt-Medium.ttf"),
];

/// The family of these files.
pub const OWN_FONT: &str = "Prompt";

/// Formats that are kept at once. The list of fonts needs a new one for every line.
const MOST_FORMATS: usize = 64;
/// Wider than any line, yet small enough for exact arithmetic.
const ENDLESS: f32 = 16_384.0;
/// No line shows more characters than this at once, so nobody has to measure the rest of it.
const MOST_SHOWN: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: Weight,
    pub face: Face,
}

impl Type {
    pub const fn regular(size: f32) -> Self {
        Self {
            size,
            weight: Weight::Regular,
            face: Face::OWN,
        }
    }

    pub const fn medium(size: f32) -> Self {
        Self {
            size,
            weight: Weight::Medium,
            face: Face::OWN,
        }
    }
}

/// What a line is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nib {
    pub width: f32,
    /// How long a dash, the gap after it, the next dash and so on are, in line widths. Round ends make
    /// each dash one width longer and each gap as much shorter. Empty without gaps.
    pub gaps: &'static [f32],
}

impl From<f32> for Nib {
    /// Without gaps.
    fn from(width: f32) -> Self {
        Self { width, gaps: &[] }
    }
}

/// Everything drawing needs. Made when the first window opens and dropped with the last one.
pub struct Studio {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    round: ID2D1StrokeStyle,
    write: IDWriteFactory5,
    fonts: IDWriteFontCollection1,
    /// The fonts of this machine, once somebody needs one.
    installed: OnceCell<Option<IDWriteFontCollection1>>,
    formats: RefCell<Vec<(Type, IDWriteTextFormat)>>,
    /// What was drawn last of every picture that somebody still has.
    pictures: RefCell<Vec<Print>>,
}

/// A picture at the size at which it was drawn last.
struct Print {
    of: Trace,
    size: PxSize,
    bitmap: ID2D1Bitmap,
}

/// Keeps the drawing tools while they are in use. Windows that rest can do without them.
#[derive(Default)]
pub struct Workshop(RefCell<Option<Rc<Studio>>>);

impl Workshop {
    pub fn studio(&self) -> Result<Rc<Studio>, PortError> {
        if let Some(studio) = &*self.0.borrow() {
            return Ok(studio.clone());
        }
        let studio = Rc::new(Studio::new()?);
        self.0.replace(Some(studio.clone()));
        Ok(studio)
    }

    pub fn is_open(&self) -> bool {
        self.0.borrow().is_some()
    }

    /// Frees the tools. The next window that draws gets new ones.
    pub fn close(&self) {
        self.0.take();
    }
}

/// Draws in design units on one bitmap.
pub struct Painter<'a> {
    studio: &'a Studio,
}

/// Lines end and turn softly, as drawn by hand.
const ROUND: D2D1_STROKE_STYLE_PROPERTIES = D2D1_STROKE_STYLE_PROPERTIES {
    startCap: D2D1_CAP_STYLE_ROUND,
    endCap: D2D1_CAP_STYLE_ROUND,
    dashCap: D2D1_CAP_STYLE_ROUND,
    lineJoin: D2D1_LINE_JOIN_ROUND,
    miterLimit: 10.0,
    dashStyle: D2D1_DASH_STYLE_SOLID,
    dashOffset: 0.0,
};

const PIXELS: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};
/// Windows makes no bitmaps much longer than this. Anything longer is drawn a little softer.
const LONGEST_PRINT: i32 = 8_192;

fn failed(what: &'static str) -> impl Fn(Error) -> PortError {
    move |e| PortError::System {
        what,
        code: e.code().0,
    }
}

impl Studio {
    pub fn new() -> Result<Self, PortError> {
        Self::open().map_err(failed("start drawing"))
    }

    fn open() -> windows::core::Result<Self> {
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: PIXELS,
            ..Default::default()
        };
        // SAFETY: ordinary COM calls on live objects. The font data is part of the program, so it
        // is valid for as long as anything can read it; DirectWrite also takes its own copy.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let loader = write.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            let set = write.CreateFontSetBuilder()?;
            for file in FONT_FILES {
                let file = loader.CreateInMemoryFontFileReference(
                    &write,
                    file.as_ptr().cast(),
                    file.len() as u32,
                    None,
                )?;
                set.AddFontFile(&file)?;
            }
            let fonts = write.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
            Ok(Self {
                target: factory.CreateDCRenderTarget(&properties)?,
                round: factory.CreateStrokeStyle(&ROUND, None)?,
                factory,
                write,
                fonts,
                installed: OnceCell::new(),
                formats: RefCell::default(),
                pictures: RefCell::default(),
            })
        }
    }

    /// Frees what is kept of pictures to draw them again quickly.
    pub fn forget_pictures(&self) {
        self.pictures.take();
    }

    /// The picture at this size, made anew only if it was drawn at another one before.
    fn print(&self, picture: &Picture, size: PxSize) -> Option<ID2D1Bitmap> {
        let mut pictures = self.pictures.borrow_mut();
        let known = pictures.iter().position(|p| p.of.is_of(picture));
        if let Some(known) = known.and_then(|i| pictures.get(i))
            && known.size == size
        {
            return Some(known.bitmap.clone());
        }
        // Before the new one is made, so that they are not both in memory.
        if let Some(i) = known {
            pictures.swap_remove(i);
        }
        let scaled = scaled(picture, size).ok()?;
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: PIXELS,
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let (width, height) = (size.w as u32, size.h as u32);
        // SAFETY: `scaled` has `height` rows of `width` pixels with four bytes each, and Windows copies
        // them.
        let bitmap = unsafe {
            self.target.CreateBitmap(
                D2D_SIZE_U { width, height },
                Some(scaled.argb().as_ptr().cast()),
                4 * width,
                &properties,
            )
        };
        let bitmap = bitmap.ok()?;
        pictures.push(Print {
            of: picture.trace(),
            size,
            bitmap: bitmap.clone(),
        });
        Some(bitmap)
    }

    /// Draws on `dib` with the design's zero point at `origin`.
    pub fn paint(
        &self,
        dib: &mut Dib,
        scale: Scale,
        origin: PxPoint,
        draw: impl FnOnce(&Painter),
    ) -> Result<(), PortError> {
        let size = dib.size();
        let all = PxRect::new(0, 0, size.w, size.h);
        self.paint_part(dib, all, scale, origin, draw)
    }

    /// As `paint`, but only `part` of the bitmap changes, and only its size costs time.
    pub fn paint_part(
        &self,
        // Nobody may read the pixels while they are being drawn.
        dib: &mut Dib,
        part: PxRect,
        scale: Scale,
        origin: PxPoint,
        draw: impl FnOnce(&Painter),
    ) -> Result<(), PortError> {
        let place = RECT {
            left: part.x,
            top: part.y,
            right: part.right(),
            bottom: part.bottom(),
        };
        let dpi = 96.0 * scale.factor();
        self.pictures.borrow_mut().retain(|p| !p.of.is_cold());
        // SAFETY: the bitmap outlives the drawing, which ends before this returns.
        let drawn = unsafe {
            self.target
                .BindDC(dib.dc(), &place)
                .map_err(failed("bind bitmap"))?;
            self.target.SetDpi(dpi, dpi);
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.target.BeginDraw();
            self.target.SetTransform(&Matrix3x2::translation(
                scale.dip(origin.x - part.x),
                scale.dip(origin.y - part.y),
            ));
            draw(&Painter { studio: self });
            self.target.EndDraw(None, None)
        };
        match drawn {
            // The software renderer has no device to lose, and the next frame draws again anyway.
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => Ok(()),
            other => other.map_err(failed("draw")),
        }
    }

    fn installed(&self) -> Option<&IDWriteFontCollection1> {
        let read = || {
            let mut all: Option<IDWriteFontCollection1> = None;
            // SAFETY: `all` outlives the call.
            unsafe { self.write.GetSystemFontCollection(false, &mut all, false) }.ok()?;
            all
        };
        self.installed.get_or_init(read).as_ref()
    }

    /// All fonts of this machine that people can choose, by name.
    pub fn installed_fonts(&self) -> Vec<Installed> {
        self.installed().map(fonts::installed).unwrap_or_default()
    }

    /// What to draw with when people chose this font. Our own takes the place of one that is gone.
    pub fn face(&self, font: Option<&FontName>) -> Face {
        let is_there = |font: &&FontName| {
            let (mut index, mut exists) = (0, BOOL::default());
            let name = HSTRING::from(font.as_str());
            self.installed().is_some_and(|all| {
                // SAFETY: everything pointed at outlives the call.
                let found = unsafe { all.FindFamilyName(&name, &mut index, &mut exists) };
                found.is_ok() && exists.as_bool()
            })
        };
        let Some(font) = font.filter(is_there) else {
            return Face::OWN;
        };
        Face::named(font, || self.growth(font.as_str()).unwrap_or(1.0))
    }

    /// By how much letters of this font have to grow to look as large as ours.
    fn growth(&self, name: &str) -> Option<f32> {
        let all = self.installed()?;
        [true, false].into_iter().find_map(|thai| {
            let ours = fonts::letter_height(&self.fonts, OWN_FONT, thai)?;
            Some(ours / fonts::letter_height(all, name, thai)?)
        })
    }

    /// How wide a line of text is.
    pub fn measure(&self, text: &str, style: Type) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: `m` outlives the call.
        let done = self
            .layout(text, style)
            .and_then(|l| unsafe { l.GetMetrics(&mut m) });
        done.map_or(0.0, |()| m.widthIncludingTrailingWhitespace)
    }

    /// A line of text that can be asked where its letters are.
    pub fn letters(&self, text: &str, style: Type) -> Result<Letters, PortError> {
        self.layout(text, style)
            .and_then(|layout| Letters::new(text, layout))
            .map_err(failed("lay out text"))
    }

    /// `text` with line breaks where it would be wider than `width`.
    pub fn wrapped(&self, text: &str, style: Type, width: f32) -> Result<String, PortError> {
        self.layout(text, style)
            .and_then(|layout| letters::wrapped(text, &layout, width))
            .map_err(failed("wrap text"))
    }

    pub(crate) fn layout(
        &self,
        text: &str,
        style: Type,
    ) -> windows::core::Result<IDWriteTextLayout> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(style)?;
        // SAFETY: ordinary COM calls; the text is copied.
        unsafe {
            let layout = self
                .write
                .CreateTextLayout(&text, &format, ENDLESS, ENDLESS)?;
            // The shared format may be left centred by the last text that was drawn.
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            Ok(layout)
        }
    }

    fn format(&self, style: Type) -> windows::core::Result<IDWriteTextFormat> {
        if let Some((_, f)) = self.formats.borrow().iter().find(|(s, _)| *s == style) {
            return Ok(f.clone());
        }
        let weight: DWRITE_FONT_WEIGHT = match style.weight {
            Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Weight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
        };
        let (name, all) = match (style.face.name(), self.installed()) {
            (Some(name), Some(installed)) => (HSTRING::from(name), installed),
            _ => (HSTRING::from(OWN_FONT), &self.fonts),
        };
        // SAFETY: ordinary COM calls; the name outlives them. Signs missing from the font come from
        // Windows' own Thai font.
        let format = unsafe {
            let format = self.write.CreateTextFormat(
                &name,
                all,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!("th-TH"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format
        };
        let mut formats = self.formats.borrow_mut();
        if formats.len() >= MOST_FORMATS {
            formats.remove(0);
        }
        formats.push((style, format.clone()));
        Ok(format)
    }

    fn path(&self, steps: &[Step]) -> windows::core::Result<ID2D1PathGeometry> {
        // SAFETY: ordinary COM calls; every figure that begins also ends before the sink closes.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let mut open = false;
            for step in steps {
                if matches!(step, Step::Move(..)) && open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    open = false;
                }
                match *step {
                    Step::Move(x, y) => {
                        sink.BeginFigure(Vector2::new(x, y), D2D1_FIGURE_BEGIN_FILLED);
                        open = true;
                    }
                    _ if !open => {}
                    Step::Line(x, y) => sink.AddLine(Vector2::new(x, y)),
                    Step::Curve([a, b, c, d, x, y]) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: Vector2::new(a, b),
                        point2: Vector2::new(c, d),
                        point3: Vector2::new(x, y),
                    }),
                    Step::Arc {
                        rx,
                        ry,
                        turn,
                        large,
                        clockwise,
                        x,
                        y,
                    } => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2::new(x, y),
                        size: D2D_SIZE_F {
                            width: rx,
                            height: ry,
                        },
                        rotationAngle: turn,
                        sweepDirection: if clockwise {
                            D2D1_SWEEP_DIRECTION_CLOCKWISE
                        } else {
                            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                        },
                        arcSize: if large {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    }),
                    Step::Close => {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            Ok(path)
        }
    }
}

/// The first `fits` bytes of `text`, and "…" if that is not all of it.
pub fn shortened(text: &str, fits: usize) -> Cow<'_, str> {
    match text.get(..fits) {
        Some(start) if fits < text.len() => Cow::Owned(cut_short(start)),
        _ => Cow::Borrowed(text),
    }
}

fn cut_short(start: &str) -> String {
    format!("{}…", start.trim_end())
}

/// How exactly the way around a figure is measured, in drawing units.
const LENGTH_TOLERANCE: f32 = 0.25;

/// `gaps` stretched a little, so that they fit a whole number of times into `length`.
fn closed_up(gaps: &[f32], length: f32) -> Vec<f32> {
    let one: f32 = gaps.iter().sum();
    let times = (length / one).round().max(1.0);
    let stretch = length / (one * times);
    // A figure can be so small that there is no way around it.
    let is_sound = stretch.is_finite() && stretch > 0.0;
    let stretch = if is_sound { stretch } else { 1.0 };
    gaps.iter().map(|v| v * stretch).collect()
}

fn area(r: DipRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn rounded(r: DipRect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: area(r),
        radiusX: radius,
        radiusY: radius,
    }
}

impl Painter<'_> {
    /// Runs `draw` with everything grown or shrunk around `centre` and turned by `degrees`.
    pub fn turned(&self, centre: DipPoint, factor: f32, degrees: f32, draw: impl FnOnce()) {
        let c = Vector2::new(centre.x, centre.y);
        let change =
            Matrix3x2::scale_around(factor, factor, c) * Matrix3x2::rotation_around(degrees, c);
        self.seen_through(change, draw);
    }

    /// Runs `draw` with its zero point at `origin` and everything `factor` times as large.
    pub fn placed(&self, origin: DipPoint, factor: f32, draw: impl FnOnce()) {
        let change = Matrix3x2::scale(factor, factor) * Matrix3x2::translation(origin.x, origin.y);
        self.seen_through(change, draw);
    }

    fn seen_through(&self, change: Matrix3x2, draw: impl FnOnce()) {
        let target = &self.studio.target;
        let mut before = Matrix3x2::identity();
        // SAFETY: both matrices outlive their calls, and the old one is put back afterwards.
        unsafe {
            target.GetTransform(&mut before);
            target.SetTransform(&(change * before));
            draw();
            target.SetTransform(&before);
        }
    }

    /// Runs `draw` so that nothing lands outside `r` and its round corners.
    pub fn inside(&self, r: DipRect, radius: f32, draw: impl FnOnce()) {
        let target = &self.studio.target;
        // SAFETY: the layer is taken back right after drawing, and the mask outlives it. Without a
        // mask the drawing is skipped instead of spilling out.
        unsafe {
            let mask = self
                .studio
                .factory
                .CreateRoundedRectangleGeometry(&rounded(r, radius))
                .and_then(|g| g.cast::<ID2D1Geometry>());
            let Ok(mask) = mask else {
                return;
            };
            let layer = D2D1_LAYER_PARAMETERS {
                contentBounds: area(r),
                geometricMask: ManuallyDrop::new(Some(mask)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                ..Default::default()
            };
            target.PushLayer(&layer, None);
            draw();
            target.PopLayer();
            drop(ManuallyDrop::into_inner(layer.geometricMask));
        }
    }

    /// Runs `draw` so that nothing lands outside `r`. Much cheaper than `inside`.
    pub fn clipped(&self, r: DipRect, draw: impl FnOnce()) {
        let target = &self.studio.target;
        // SAFETY: the clip is taken back right after drawing.
        unsafe {
            target.PushAxisAlignedClip(&area(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            draw();
            target.PopAxisAlignedClip();
        }
    }

    fn brush(&self, c: Colour) -> Option<ID2D1SolidColorBrush> {
        let colour = D2D1_COLOR_F {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        };
        // SAFETY: the colour outlives the call. Without a brush that one shape is skipped.
        unsafe { self.studio.target.CreateSolidColorBrush(&colour, None) }.ok()
    }

    pub fn fill(&self, r: DipRect, radius: f32, colour: Colour) {
        if let Some(b) = self.brush(colour) {
            // SAFETY: drawing between `BeginDraw` and `EndDraw` with live objects.
            unsafe {
                self.studio
                    .target
                    .FillRoundedRectangle(&rounded(r, radius), &b);
            }
        }
    }

    /// A line around `r`, centred on its edge.
    pub fn outline(&self, r: DipRect, radius: f32, nib: impl Into<Nib>, colour: Colour) {
        let nib = nib.into();
        if !nib.gaps.is_empty() {
            // SAFETY: as in `fill`.
            let shape = unsafe {
                let factory = &self.studio.factory;
                factory.CreateRoundedRectangleGeometry(&rounded(r, radius))
            };
            if let Ok(shape) = shape {
                self.trace(&shape.into(), nib, colour, true);
            }
            return;
        }
        let width = nib.width;
        if let Some(b) = self.brush(colour) {
            // SAFETY: as in `fill`.
            unsafe {
                self.studio.target.DrawRoundedRectangle(
                    &rounded(r, radius),
                    &b,
                    width,
                    None::<&ID2D1StrokeStyle>,
                );
            }
        }
    }

    /// A line through all of `points`. Where it crosses itself it is no darker.
    pub fn line(&self, points: &[DipPoint], nib: impl Into<Nib>, colour: Colour) {
        let steps: Vec<Step> = points
            .iter()
            .enumerate()
            .map(|(i, p)| match i {
                0 => Step::Move(p.x, p.y),
                _ => Step::Line(p.x, p.y),
            })
            .collect();
        if let Ok(path) = self.studio.path(&steps) {
            self.trace(&path.into(), nib.into(), colour, false);
        }
    }

    /// Draws along the edge of `shape` with round ends and corners. Where `is_closed`, the gaps become a
    /// little wider or narrower, so that the last one ends where the first dash begins. A line that
    /// people are still drawing has to keep its dashes where they are.
    fn trace(&self, shape: &ID2D1Geometry, nib: Nib, colour: Colour, is_closed: bool) {
        let Some(b) = self.brush(colour) else {
            return;
        };
        let (factory, width) = (&self.studio.factory, nib.width);
        let has_gaps = !nib.gaps.is_empty();
        let style = has_gaps.then_some(nib.gaps).and_then(|gaps| {
            let gaps = if is_closed {
                // SAFETY: as in `fill`.
                let length = unsafe { shape.ComputeLength(None, LENGTH_TOLERANCE) };
                closed_up(gaps, length.ok()? / width)
            } else {
                gaps.to_vec()
            };
            let properties = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                ..ROUND
            };
            // SAFETY: the description outlives the call.
            unsafe { factory.CreateStrokeStyle(&properties, Some(&gaps)) }.ok()
        });
        let style = style.as_ref().unwrap_or(&self.studio.round);
        // SAFETY: as in `fill`.
        unsafe { self.studio.target.DrawGeometry(shape, &b, width, style) };
    }

    /// A dashed box. `dash` is how long a dash and a gap are.
    pub fn dashes(&self, r: DipRect, width: f32, dash: [f32; 2], colour: Colour) {
        let style = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_FLAT,
            endCap: D2D1_CAP_STYLE_FLAT,
            dashCap: D2D1_CAP_STYLE_FLAT,
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            ..Default::default()
        };
        // Windows counts dashes in line widths.
        let dash = dash.map(|v| v / width);
        // SAFETY: the description outlives the call.
        let style = unsafe { self.studio.factory.CreateStrokeStyle(&style, Some(&dash)) };
        if let (Some(b), Ok(style)) = (self.brush(colour), style) {
            // SAFETY: as in `fill`.
            unsafe {
                self.studio
                    .target
                    .DrawRectangle(&area(r), &b, width, &style);
            }
        }
    }

    /// A picture that fills `r`, with the colours of `Picture::weakened`. It lies on whole pixels of the
    /// bitmap, so that it is as sharp as it can be.
    pub fn picture(&self, picture: &Picture, r: DipRect) {
        let target = &self.studio.target;
        let (mut to, mut dpi) = (Matrix3x2::default(), (0.0, 0.0));
        // SAFETY: ordinary COM calls on live objects. Everything pointed at outlives its call.
        unsafe {
            target.GetTransform(&mut to);
            target.GetDpi(&mut dpi.0, &mut dpi.1);
        }
        let unit = dpi.0 / 96.0;
        let zoom = to.m11 * unit;
        if zoom <= 0.0 || !zoom.is_finite() {
            return;
        }
        let side = |v: f32| ((v * zoom).round() as i32).max(1);
        let size = PxSize::new(side(r.w), side(r.h));
        let room = PxSize::new(LONGEST_PRINT, LONGEST_PRINT);
        let Some(bitmap) = self.studio.print(picture, fit(size, room)) else {
            return;
        };
        // Halves always go the same way, or the pieces of a finished picture would not meet.
        let whole = |v: f32| (v + 0.5).floor();
        let start = |v: f32, moved: f32| whole((v * to.m11 + moved) * unit) / unit - moved;
        let (x, y) = (start(r.x, to.m31) / to.m11, start(r.y, to.m32) / to.m11);
        let place = D2D_RECT_F {
            left: x,
            top: y,
            right: x + size.w as f32 / zoom,
            bottom: y + size.h as f32 / zoom,
        };
        // SAFETY: as in `fill`.
        unsafe {
            let smooth = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
            target.DrawBitmap(&bitmap, Some(&place), 1.0, smooth, None);
        }
    }

    /// A few colours that run into each other all over `r`.
    pub fn shades(&self, r: DipRect, radius: f32, shades: &Shades) {
        let PxSize { w, h } = shades.size;
        let is_whole = shades.size.area() == Some(shades.argb.len());
        let (Ok(width), Ok(height), true) = (u32::try_from(w), u32::try_from(h), is_whole) else {
            return;
        };
        let bitmap = D2D1_BITMAP_PROPERTIES {
            pixelFormat: PIXELS,
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let stretched = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let place = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: Matrix3x2::scale(r.w / w.max(1) as f32, r.h / h.max(1) as f32)
                * Matrix3x2::translation(r.x, r.y),
        };
        let target = &self.studio.target;
        // SAFETY: there are `height` rows of `width` pixels with four bytes each, and Windows copies them.
        // The descriptions outlive their calls. Without a brush the shades are left out.
        unsafe {
            let size = D2D_SIZE_U { width, height };
            let pixels = shades.argb.as_ptr().cast();
            let brush = target
                .CreateBitmap(size, Some(pixels), 4 * width, &bitmap)
                .and_then(|b| target.CreateBitmapBrush(&b, Some(&stretched), Some(&place)));
            if let Ok(brush) = brush {
                target.FillRoundedRectangle(&rounded(r, radius), &brush);
            }
        }
    }

    /// A closed figure with straight sides. Full of colour, or only a line.
    pub fn polygon(&self, corners: &[DipPoint], nib: Option<Nib>, colour: Colour) {
        let sides = corners.iter().enumerate().map(|(i, p)| match i {
            0 => Step::Move(p.x, p.y),
            _ => Step::Line(p.x, p.y),
        });
        let steps: Vec<Step> = sides.chain([Step::Close]).collect();
        let Ok(path) = self.studio.path(&steps) else {
            return;
        };
        match (nib, self.brush(colour)) {
            (Some(nib), _) => self.trace(&path.into(), nib, colour, true),
            // SAFETY: as in `fill`.
            (None, Some(b)) => unsafe { self.studio.target.FillGeometry(&path, &b, None) },
            (None, None) => {}
        }
    }

    /// An ellipse that fills `r`. Full of colour, or only a line.
    pub fn oval(&self, r: DipRect, nib: Option<Nib>, colour: Colour) {
        let Some(b) = self.brush(colour) else {
            return;
        };
        let centre = r.centre();
        let shape = D2D1_ELLIPSE {
            point: Vector2::new(centre.x, centre.y),
            radiusX: r.w / 2.0,
            radiusY: r.h / 2.0,
        };
        let Some(nib) = nib else {
            // SAFETY: as in `fill`.
            unsafe { self.studio.target.FillEllipse(&shape, &b) };
            return;
        };
        // SAFETY: as in `fill`.
        if let Ok(shape) = unsafe { self.studio.factory.CreateEllipseGeometry(&shape) } {
            self.trace(&shape.into(), nib, colour, true);
        }
    }

    pub fn dot(&self, centre: DipPoint, radius: f32, colour: Colour) {
        if let Some(b) = self.brush(colour) {
            let shape = D2D1_ELLIPSE {
                point: Vector2::new(centre.x, centre.y),
                radiusX: radius,
                radiusY: radius,
            };
            // SAFETY: as in `fill`.
            unsafe { self.studio.target.FillEllipse(&shape, &b) };
        }
    }

    /// One line of text, centred from top to bottom in `r`.
    pub fn text(&self, text: &str, r: DipRect, style: Type, align: Align, colour: Colour) {
        let (Some(b), Ok(format)) = (self.brush(colour), self.studio.format(style)) else {
            return;
        };
        let align: DWRITE_TEXT_ALIGNMENT = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Centre => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: as in `fill`. The format is ours alone, so changing its alignment is fine.
        unsafe {
            let _ = format.SetTextAlignment(align);
            self.studio.target.DrawText(
                &text,
                &format,
                &area(r),
                &b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// One line of text that stands on `at`, its baseline.
    pub fn words(&self, text: &str, at: DipPoint, style: Type, align: Align, colour: Colour) {
        let (Some(b), Ok(letters)) = (self.brush(colour), self.studio.letters(text, style)) else {
            return;
        };
        let left = match align {
            Align::Left => 0.0,
            Align::Centre => letters.width() / 2.0,
            Align::Right => letters.width(),
        };
        let corner = Vector2::new(at.x - left, at.y - letters.baseline());
        // SAFETY: as in `fill`.
        unsafe {
            self.studio.target.DrawTextLayout(
                corner,
                letters.layout(),
                &b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
    }

    /// Fills SVG path data; sizes work as in `icon`.
    pub fn shape(&self, data: &str, view: f32, r: DipRect, colour: Colour) {
        let (Some(b), Ok(path)) = (self.brush(colour), self.studio.path(&read(data))) else {
            return;
        };
        let fit = Matrix3x2::scale(r.w / view, r.w / view) * Matrix3x2::translation(r.x, r.y);
        self.seen_through(fit, || {
            // SAFETY: as in `fill`.
            unsafe {
                self.studio.target.FillGeometry(&path, &b, None);
            }
        });
    }

    pub fn measure(&self, text: &str, style: Type) -> f32 {
        self.studio.measure(text, style)
    }

    /// How many bytes of `text` can be shown in `width`, always whole letters. Less than all of them
    /// means that "…" comes behind them.
    pub fn fitting(&self, text: &str, style: Type, width: f32) -> usize {
        let start = match text.char_indices().nth(MOST_SHOWN) {
            Some((end, _)) => text.get(..end).unwrap_or_default(),
            None if self.measure(text, style) <= width => return text.len(),
            None => text,
        };
        let places: Vec<usize> = typing::places(start).collect();
        let fits = places.partition_point(|place| {
            let start = start.get(..*place).unwrap_or_default();
            self.measure(&cut_short(start), style) <= width
        });
        places.get(fits.saturating_sub(1)).copied().unwrap_or(0)
    }

    /// As much of `text` as is `width` wide.
    pub fn fitted<'a>(&self, text: &'a str, style: Type, width: f32) -> Cow<'a, str> {
        shortened(text, self.fitting(text, style, width))
    }

    /// As `Studio::face`.
    pub fn face(&self, font: Option<&FontName>) -> Face {
        self.studio.face(font)
    }

    /// Strokes SVG path data that was drawn for a `view` sized square, scaled into `r`.
    pub fn icon(&self, data: &str, view: f32, r: DipRect, stroke: f32, colour: Colour) {
        let (Some(b), Ok(path)) = (self.brush(colour), self.studio.path(&read(data))) else {
            return;
        };
        let fit = Matrix3x2::scale(r.w / view, r.w / view) * Matrix3x2::translation(r.x, r.y);
        self.seen_through(fit, || {
            // SAFETY: as in `fill`.
            unsafe {
                self.studio
                    .target
                    .DrawGeometry(&path, &b, stroke, &self.studio.round);
            }
        });
    }
}
