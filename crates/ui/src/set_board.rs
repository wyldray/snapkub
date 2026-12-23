//! All pictures of the set on one board: to put them in order, take some out, and choose how they
//! are pasted.

use std::{borrow::Cow, cell::RefCell, rc::Rc, time::Instant};

use application::{ports::PortError, shelf::Shelf};
use domain::{
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    motion::{self, mix},
    picture::Picture,
    picture_set::PictureId,
    scaling,
    web::Device,
};

use crate::{
    card::{CHIP_SHADOW, mat},
    face::Drop,
    icons, menu,
    painter::{Align, Painter, Type},
    panel::{Control, Kind, Stage, View},
    strings::{card, keys, set as words, web},
    switch::Switch,
    theme::{SHADOW, SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardCommand {
    Shrink,
    End,
    CopyAgain,
    Picture(PictureId),
    Remove(PictureId),
    BringBack,
    Steps,
    Joined,
    More,
}

pub struct SetBoard {
    /// In the order they will be pasted.
    tiles: Vec<Tile>,
    carried: Option<Carried>,
    scroll: Slide,
    pub is_copied: bool,
    pub steps: Switch,
    pub joined: Switch,
    /// Which step was just taken out and can still come back.
    pub taken_out: Option<usize>,
    /// How large the tick next to the status is drawn.
    pub tick: f32,
    /// The capture key, as people read it.
    pub hotkey: String,
    /// The most height the screen leaves for the whole board.
    room: f32,
}

struct Tile {
    id: PictureId,
    /// Nothing if it could not be made. The picture itself is fine then.
    thumb: Option<Rc<Shelf>>,
    /// What the picture shows a web page on, if it does.
    device: Option<Device>,
    /// Its top left corner on the grid.
    at: Slide,
    /// What it looked like when it was drawn last, and for which look that was.
    sheet: RefCell<Option<(Theme, Scale, Picture)>>,
}

/// The picture in the hand.
struct Carried {
    id: PictureId,
    /// The spot on it where the hand holds it.
    hold: DipPoint,
    /// Where the hand is on the board.
    hand: DipPoint,
    scrolled: Instant,
}

/// Something on its way to its place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    from: DipPoint,
    to: DipPoint,
    at: DipPoint,
    since: Option<Instant>,
}

const WIDTH: f32 = 364.0;
const SIDE: f32 = 16.0;
const INNER: f32 = WIDTH - 2.0 * SIDE;
const INDENT: f32 = 4.0;
const TOP: f32 = 12.0;
const HEADER: f32 = 44.0;
const BUTTON: f32 = 44.0;
const STATUS: DipRect = DipRect {
    x: SIDE + INDENT,
    y: TOP + HEADER,
    w: INNER - INDENT,
    h: 30.0,
};
/// The part of the board that shows the pictures starts here.
const GRID_TOP: f32 = STATUS.y + STATUS.h + 8.0;
/// Two rows and the top of a third, so that people see there is more.
const GRID_MOST: f32 = 256.0;
const TILE: DipSize = DipSize { w: 162.0, h: 104.0 };
/// From one tile to the next.
const STEP: DipSize = DipSize { w: 170.0, h: 112.0 };
const COLUMNS: usize = 2;
const THUMB: DipSize = DipSize { w: 142.0, h: 84.0 };
/// The name of a device below its picture, which gets smaller for it.
const NAME: DipRect = DipRect::new(0.0, 76.0, TILE.w, 22.0);
const NAMED_THUMB: DipSize = DipSize { w: 142.0, h: 62.0 };
const NAME_STYLE: Type = Type::regular(14.0);
const CHIP: f32 = 26.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_STYLE: Type = Type::medium(15.0);
const EMPTY: f32 = 92.0;
const HINT: f32 = 44.0;
const STEPS_ROW: f32 = 48.0;
const JOINED_ROW: f32 = 58.0;
const MAIN_GAP: f32 = 10.0;
const MAIN: f32 = 52.0;
/// Everything under the grid, down to the lower edge of the board.
const BELOW_GRID: f32 = HINT + 1.0 + STEPS_ROW + 1.0 + JOINED_ROW + MAIN_GAP + MAIN + SIDE;
const STATUS_STYLE: Type = Type::regular(15.0);
const LOUD_STYLE: Type = Type::medium(15.0);
/// Numbers of the notes. A number is never used for another note.
const NOTE_STATUS: u32 = 1;
const NOTE_EMPTY: u32 = 2;
const NOTE_EMPTY_HINT: u32 = 3;
const NOTE_TAKEN_OUT: u32 = 4;
const NOTE_ORDER: u32 = 5;
const SHEET_SHADOW: Drop = Drop {
    down: 2.0,
    blur: 8.0,
    colour: SHADOW.alpha(0.18),
};
const LIFT_SHADOW: Drop = Drop {
    down: 10.0,
    blur: 26.0,
    colour: SHADOW.alpha(0.3),
};
/// Held this close to the upper or lower edge, a picture makes the board scroll.
const EDGE: f32 = 28.0;
/// How fast, in design units per second.
const SCROLL_SPEED: f32 = 520.0;

impl Slide {
    const fn resting(at: DipPoint) -> Self {
        Self {
            from: at,
            to: at,
            at,
            since: None,
        }
    }

    fn send(&mut self, to: DipPoint) {
        if to != self.to {
            *self = Self {
                from: self.at,
                to,
                at: self.at,
                since: Some(Instant::now()),
            };
        }
    }

    /// Answers whether it moved.
    fn step(&mut self, now: Instant, calm: bool) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        let elapsed = now.saturating_duration_since(since);
        let t = motion::TILE_SLIDE.progress(elapsed, calm);
        self.at = DipPoint {
            x: mix(self.from.x, self.to.x, t),
            y: mix(self.from.y, self.to.y, t),
        };
        if motion::TILE_SLIDE.is_over(elapsed, calm) {
            *self = Self::resting(self.to);
        }
        true
    }
}

impl Tile {
    fn new(id: PictureId, thumb: Option<Rc<Shelf>>, device: Option<Device>, at: DipPoint) -> Self {
        Self {
            id,
            thumb,
            device,
            at: Slide::resting(at),
            sheet: RefCell::default(),
        }
    }

    /// The tile without its buttons, as one picture.
    fn sheet(&self, stage: &Stage) -> Result<Picture, PortError> {
        let look = (stage.theme(), stage.scale());
        if let Some((theme, scale, sheet)) = &*self.sheet.borrow()
            && (*theme, *scale) == look
        {
            return Ok(sheet.clone());
        }
        let sheet = stage.apart(TILE, |stage| self.draw(stage))?;
        let (theme, scale) = look;
        self.sheet.replace(Some((theme, scale, sheet.clone())));
        Ok(sheet)
    }

    /// The most room the picture takes, and the middle of it.
    fn room(&self) -> (DipSize, DipPoint) {
        let size = if self.device.is_some() {
            NAMED_THUMB
        } else {
            THUMB
        };
        let above = (TILE.h - THUMB.h) / 2.0;
        let middle = DipPoint {
            x: TILE.w / 2.0,
            y: above + size.h / 2.0,
        };
        (size, middle)
    }

    /// Whatever cannot be drawn is left out. The tile can still be moved and taken out.
    fn draw(&self, stage: &mut Stage) {
        let all = DipRect::new(0.0, 0.0, TILE.w, TILE.h);
        let theme = stage.theme();
        let scale = stage.scale();
        let _ = stage.paint(|p| {
            mat(p, all, &theme);
            if let Some(device) = self.device {
                // Lines of the grid behind letters make them hard to read.
                let below = DipRect::new(0.0, NAME.y - 2.0, all.w, all.h);
                p.inside(all, corner::BUTTON, || p.fill(below, 0.0, theme.mat));
                let name = web::name(device);
                p.text(name, NAME, NAME_STYLE, Align::Centre, theme.ink);
            }
            let edge = corner::BUTTON - 0.5;
            p.outline(all.inset(0.5), edge, 1.0, theme.sheet_edge);
        });
        let (most, c) = self.room();
        let picture = self
            .thumb
            .as_ref()
            .and_then(|thumb| thumb.picture().ok())
            .and_then(|p| {
                let size = scaling::fit(p.size(), scale.size_px(most));
                scaling::scaled(&p, size).ok()
            });
        if let Some(picture) = picture {
            let size = picture.size();
            let at = PxPoint::new(scale.px(c.x) - size.w / 2, scale.px(c.y) - size.h / 2);
            let place = PxRect::new(at.x, at.y, size.w, size.h);
            stage.shadow(place, SHEET_SHADOW, all.inset(1.0));
            stage.picture(&picture, at, all);
        }
    }
}

/// Where the picture at `index` belongs on the grid.
fn slot(index: usize) -> DipPoint {
    DipPoint {
        x: (index % COLUMNS) as f32 * STEP.w,
        y: (index / COLUMNS) as f32 * STEP.h,
    }
}

/// Which place is nearest to a tile at `at`.
fn index_at(at: DipPoint) -> usize {
    let part = |v: f32, half: f32, step: f32| ((v + half / 2.0) / step).max(0.0) as usize;
    let column = part(at.x, TILE.w, STEP.w).min(COLUMNS - 1);
    part(at.y, TILE.h, STEP.h) * COLUMNS + column
}

impl SetBoard {
    pub fn new(hotkey: String) -> Self {
        Self {
            tiles: Vec::new(),
            carried: None,
            scroll: Slide::resting(DipPoint::default()),
            is_copied: false,
            steps: Switch::new(false),
            joined: Switch::new(false),
            taken_out: None,
            tick: 1.0,
            hotkey,
            room: f32::INFINITY,
        }
    }

    /// Says how much height the screen leaves for the board, in design units. The grid of
    /// pictures gives way to it, so that the button at the bottom stays on the screen.
    pub fn set_room(&mut self, room: f32) {
        if !room.is_nan() {
            self.room = room;
            // What the grid was scrolled to may lie behind the end of a shorter one.
            self.scroll_to(self.scroll.to.y);
        }
    }

    pub fn room(&self) -> f32 {
        self.room
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Shows these pictures in this order, with the name of the device that a web page was captured
    /// on. The ones that were here already slide to their place.
    pub fn show(
        &mut self,
        pictures: impl IntoIterator<Item = (PictureId, Option<Rc<Shelf>>, Option<Device>)>,
    ) {
        let mut before = std::mem::take(&mut self.tiles);
        self.tiles = pictures
            .into_iter()
            .enumerate()
            .map(|(i, (id, thumb, device))| {
                let known = before.iter().position(|tile| tile.id == id);
                match known {
                    Some(at) => before.swap_remove(at),
                    None => Tile::new(id, thumb, device, slot(i)),
                }
            })
            .collect();
        let held = self.carried.as_ref().map(|c| c.id);
        if held.is_some_and(|id| self.index_of(id).is_none()) {
            self.carried = None;
        }
        self.send_home();
        self.scroll_to(self.scroll.to.y);
    }

    /// Frees the pictures that are ready to draw. They come back when they are needed.
    pub fn rest(&mut self) {
        for tile in &self.tiles {
            tile.sheet.take();
        }
    }

    pub fn index_of(&self, id: PictureId) -> Option<usize> {
        self.tiles.iter().position(|tile| tile.id == id)
    }

    /// The picture at this place, or the last one if there are fewer.
    pub fn picture_near(&self, index: usize) -> Option<PictureId> {
        let last = self.tiles.len().checked_sub(1)?;
        self.tiles.get(index.min(last)).map(|tile| tile.id)
    }

    /// Everything slides to its place, except what people hold.
    fn send_home(&mut self) {
        let held = self.carried.as_ref().map(|c| c.id);
        for (i, tile) in self.tiles.iter_mut().enumerate() {
            if Some(tile.id) != held {
                tile.at.send(slot(i));
            }
        }
    }

    /// Moves the animations on. Answers whether anything moved.
    pub fn step(&mut self, now: Instant, calm: bool) -> bool {
        let mut moved = self.scroll.step(now, calm);
        for tile in &mut self.tiles {
            moved |= tile.at.step(now, calm);
        }
        moved |= self.steps.step(now, calm);
        moved |= self.joined.step(now, calm);
        moved | self.scroll_for_hand(now)
    }

    // Carrying

    /// The picture follows the hand, which is at `hand` now and has come `by` since it took hold.
    pub fn carry(&mut self, id: PictureId, by: DipPoint, hand: DipPoint) {
        match &mut self.carried {
            Some(carried) if carried.id == id => carried.hand = hand,
            _ => {
                let Some(tile) = self.tiles.iter().find(|tile| tile.id == id) else {
                    return;
                };
                let taken = self.on_grid(DipPoint {
                    x: hand.x - by.x,
                    y: hand.y - by.y,
                });
                self.carried = Some(Carried {
                    id,
                    hold: DipPoint {
                        x: taken.x - tile.at.at.x,
                        y: taken.y - tile.at.at.y,
                    },
                    hand,
                    scrolled: Instant::now(),
                });
            }
        }
        self.follow_hand();
    }

    /// Lets go of the picture. Says which one it was and where it ended up.
    pub fn put_down(&mut self) -> Option<(PictureId, usize)> {
        let id = self.carried.take()?.id;
        self.send_home();
        Some((id, self.index_of(id)?))
    }

    fn follow_hand(&mut self) {
        let Some(carried) = &self.carried else {
            return;
        };
        let hand = self.on_grid(carried.hand);
        let at = DipPoint {
            x: hand.x - carried.hold.x,
            y: hand.y - carried.hold.y,
        };
        let Some(from) = self.index_of(carried.id) else {
            return;
        };
        let to = index_at(at).min(self.tiles.len() - 1);
        let mut tile = self.tiles.remove(from);
        tile.at = Slide::resting(at);
        self.tiles.insert(to, tile);
        if from != to {
            self.send_home();
        }
    }

    // Scrolling

    fn content_height(&self) -> f32 {
        let rows = self.tiles.len().div_ceil(COLUMNS);
        (rows as f32 * STEP.h - (STEP.h - TILE.h)).max(0.0)
    }

    /// The window through which people see the grid.
    fn grid(&self) -> DipRect {
        let h = self.content_height().min(self.grid_most());
        DipRect::new(SIDE, GRID_TOP, INNER, h)
    }

    /// As tall as the design wants it, or as tall as the room allows, but never less than a row.
    fn grid_most(&self) -> f32 {
        let fits = self.room - GRID_TOP - BELOW_GRID;
        fits.clamp(TILE.h, GRID_MOST)
    }

    fn scroll_most(&self) -> f32 {
        self.content_height() - self.grid().h
    }

    /// From the board to the grid below its window.
    fn on_grid(&self, at: DipPoint) -> DipPoint {
        let grid = self.grid();
        DipPoint {
            x: at.x - grid.x,
            y: at.y - grid.y + self.scroll.at.y,
        }
    }

    fn scroll_to(&mut self, y: f32) {
        let y = y.clamp(0.0, self.scroll_most());
        self.scroll.send(DipPoint { x: 0.0, y });
    }

    /// One row for each notch of the wheel.
    pub fn turn_wheel(&mut self, notches: f32) {
        self.scroll_to(self.scroll.to.y - notches * STEP.h);
    }

    /// Scrolls just far enough to show all of this picture.
    pub fn reveal(&mut self, id: PictureId) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let top = slot(i).y;
        let lowest = top + TILE.h - self.grid().h;
        self.scroll_to(self.scroll.to.y.clamp(lowest.min(top), top));
    }

    /// A picture held at the edge scrolls the board. Answers whether it goes on.
    fn scroll_for_hand(&mut self, now: Instant) -> bool {
        let grid = self.grid();
        let most = self.scroll_most();
        let before = self.scroll.at.y;
        let Some(carried) = &mut self.carried else {
            return false;
        };
        let elapsed = now.saturating_duration_since(carried.scrolled);
        carried.scrolled = now;
        let up = carried.hand.y < grid.y + EDGE && before > 0.0;
        let down = carried.hand.y > grid.bottom() - EDGE && before < most;
        if !up && !down {
            return false;
        }
        let way = if up { -SCROLL_SPEED } else { SCROLL_SPEED };
        let y = (before + way * elapsed.as_secs_f32()).clamp(0.0, most);
        self.scroll = Slide::resting(DipPoint { x: 0.0, y });
        self.follow_hand();
        true
    }

    // Places

    /// Where people see a picture on the board.
    pub fn picture_place(&self, id: PictureId) -> Option<DipRect> {
        let tile = self.index_of(id).and_then(|i| self.tiles.get(i))?;
        Some(self.tile_place(tile))
    }

    fn tile_place(&self, tile: &Tile) -> DipRect {
        let grid = self.grid();
        let at = tile.at.at;
        let y = grid.y + at.y - self.scroll.at.y;
        DipRect::new(grid.x + at.x, y, TILE.w, TILE.h)
    }

    /// The line below the pictures.
    fn hint_row(&self) -> DipRect {
        let y = if self.is_empty() {
            STATUS.y + EMPTY
        } else {
            self.grid().bottom()
        };
        DipRect::new(SIDE, y, INNER, HINT)
    }

    fn steps_row(&self) -> DipRect {
        DipRect::new(SIDE, self.hint_row().bottom() + 1.0, INNER, STEPS_ROW)
    }

    fn joined_row(&self) -> DipRect {
        DipRect::new(SIDE, self.steps_row().bottom() + 1.0, INNER, JOINED_ROW)
    }

    fn main_place(&self) -> DipRect {
        let y = self.joined_row().bottom() + MAIN_GAP;
        DipRect::new(SIDE, y, INNER, MAIN)
    }

    /// How a picture is called: by the number on it, and by its device if it has one.
    fn name_of(&self, id: PictureId) -> String {
        let at = self.index_of(id);
        let number = card::number(at.map_or(0, |i| i + 1));
        match at.and_then(|i| self.tiles.get(i)?.device) {
            Some(device) => format!("{number} {}", web::name(device)),
            None => number,
        }
    }

    /// What people would get if they pasted now.
    fn status(&self) -> String {
        match self.len() {
            0 | 1 => words::COPIED_ONE.to_owned(),
            n if self.joined.is_on() => words::joined(n),
            n => words::copied(n),
        }
    }

    // Drawing

    fn holds(&self, tile: &Tile) -> bool {
        self.carried.as_ref().is_some_and(|c| c.id == tile.id)
    }

    fn lay_tile(&self, stage: &mut Stage, tile: &Tile) {
        let grid = self.grid();
        let place = self.tile_place(tile);
        if place.bottom() <= grid.y || place.y >= grid.bottom() {
            tile.sheet.take();
            return;
        }
        let Ok(sheet) = tile.sheet(stage) else {
            return;
        };
        let place = stage.px(place);
        if !self.holds(tile) {
            return stage.picture(&sheet, place.origin(), grid);
        }
        let grown = place.scaled_about(place.middle(), motion::TILE_LIFT);
        stage.shadow(grown, LIFT_SHADOW, grid);
        let sheet = scaling::scaled(&sheet, grown.size()).unwrap_or(sheet);
        stage.picture(&sheet, grown.origin(), grid);
    }

    /// The number of a picture in the corner of its tile.
    fn lay_number(&self, stage: &mut Stage, index: usize, tile: &Tile) {
        let grid = self.grid();
        let place = self.tile_place(tile);
        let number = (index + 1).to_string();
        let w = (stage.measure(&number, CHIP_STYLE) + 2.0 * CHIP_GAP).max(CHIP);
        let chip = DipRect::new(place.x + CHIP_GAP, place.y + CHIP_GAP, w, CHIP);
        if chip.bottom() <= grid.y || chip.y >= grid.bottom() {
            return;
        }
        stage.shadow(stage.px(chip), CHIP_SHADOW, grid);
        if self.carried.is_none() {
            let chip = remove_chip(remove_place(place));
            stage.shadow(stage.px(chip), CHIP_SHADOW, grid);
        }
        let theme = stage.theme();
        // A tile without its number still shows its picture.
        let _ = stage.paint(|p| {
            p.clipped(grid, || {
                p.fill(chip, corner::SMALL, theme.surface);
                p.text(&number, chip, CHIP_STYLE, Align::Centre, theme.ink);
            });
        });
    }

    fn paint_status(&self, p: &Painter, theme: &Theme) {
        let tick = DipRect::new(STATUS.x, STATUS.centre().y - 10.0, 20.0, 20.0);
        p.turned(tick.centre(), self.tick, 0.0, || {
            let ink = theme.snap_text;
            p.icon(icons::TICK, icons::VIEW, tick, icons::STROKE, ink);
        });
        let from = tick.right() + 8.0;
        let r = DipRect::new(from, STATUS.y, STATUS.right() - from, STATUS.h);
        p.text(&self.status(), r, STATUS_STYLE, Align::Left, theme.ink);
    }

    /// Where the two lines of an empty board are.
    fn empty_lines() -> (DipRect, DipRect) {
        let line = |y, h| DipRect::new(SIDE + 6.0, STATUS.y + y, INNER - 6.0, h);
        (line(14.0, 27.0), line(41.0, 24.0))
    }

    fn paint_empty(&self, p: &Painter, theme: &Theme) {
        let (title, hint) = Self::empty_lines();
        let style = Type::medium(18.0);
        p.text(words::EMPTY, title, style, Align::Left, theme.ink);
        let style = Type::regular(16.0);
        p.text(words::EMPTY_HINT, hint, style, Align::Left, theme.muted);
    }

    /// Where the line below the pictures is written.
    fn hint_line(&self) -> DipRect {
        let row = self.hint_row();
        DipRect::new(row.x + INDENT, row.y, row.w - INDENT, row.h)
    }

    fn paint_hint(&self, p: &Painter, theme: &Theme) {
        let row = self.hint_line();
        let style = Type::regular(14.0);
        if let Some(step) = self.taken_out {
            p.text(&words::taken_out(step), row, style, Align::Left, theme.ink);
        } else if self.len() > 1 {
            p.text(words::ORDER, row, style, Align::Left, theme.muted);
        }
    }

    /// How far down the grid is scrolled, right next to it.
    fn paint_scroll(&self, p: &Painter, theme: &Theme) {
        let (grid, all) = (self.grid(), self.content_height());
        if all <= grid.h {
            return;
        }
        let h = (grid.h * grid.h / all).max(24.0);
        let y = grid.y + (grid.h - h) * self.scroll.at.y / self.scroll_most();
        let bar = DipRect::new(grid.right() + 6.0, y, 4.0, h);
        p.fill(bar, 2.0, theme.ink.alpha(0.3));
    }

    fn paint_rows(&self, p: &Painter, theme: &Theme) {
        let style = Type::regular(16.0);
        let (steps, joined) = (self.steps_row(), self.joined_row());
        for row in [steps, joined] {
            let line = DipRect::new(row.x, row.y - 1.0, row.w, 1.0);
            p.fill(line, 0.0, theme.line);
        }
        let line = |row: DipRect, y, h| DipRect::new(row.x + INDENT, row.y + y, row.w, h);
        let label = line(steps, 0.0, steps.h);
        p.text(words::STEPS, label, style, Align::Left, theme.ink);
        let label = line(joined, 8.75, 21.6);
        p.text(words::JOINED, label, style, Align::Left, theme.ink);
        let below = line(joined, 30.35, 18.9);
        let small = Type::regular(14.0);
        p.text(words::JOINED_FOR, below, small, Align::Left, theme.muted);
    }

    fn paint_copy_again(&self, r: DipRect, p: &Painter, theme: &Theme) {
        let square = icons::leading(r, 6.0, 20.0);
        let ink = theme.snap_text;
        p.icon(icons::COPY, icons::VIEW, square, icons::STROKE, ink);
        let from = square.right() + 8.0;
        let text = DipRect::new(from, r.y, r.right() - from, r.h);
        let label = words::copy_again(self.len());
        p.text(&label, text, LOUD_STYLE, Align::Left, ink);
    }

    fn paint_more(&self, r: DipRect, p: &Painter) {
        let square = icons::leading(r, 16.0, 22.0);
        p.icon(icons::MORE, icons::VIEW, square, icons::STROKE, WHITE);
        let from = square.right() + 10.0;
        let text = DipRect::new(from, r.y, r.right() - from, r.h);
        p.text(words::MORE, text, Type::medium(18.0), Align::Left, WHITE);
        menu::paint_key(p, r, &self.hotkey, 15.0);
    }
}

/// The button that takes a picture out: larger than it looks.
fn remove_place(tile: DipRect) -> DipRect {
    DipRect::new(tile.right() - BUTTON, tile.y, BUTTON, BUTTON)
}

fn remove_chip(r: DipRect) -> DipRect {
    DipRect::new(r.right() - CHIP_GAP - CHIP, r.y + CHIP_GAP, CHIP, CHIP)
}

fn paint_remove(r: DipRect, hover: bool, p: &Painter, theme: &Theme) {
    let chip = remove_chip(r);
    let (ground, ink) = if hover {
        (SNAP, WHITE)
    } else {
        (theme.surface, theme.ink)
    };
    p.fill(chip, corner::SMALL, ground);
    p.icon(icons::CLOSE, icons::VIEW, chip.inset(5.0), 2.6, ink);
}

/// Where a switch lies at the right end of its row.
fn switch_place(row: DipRect) -> DipRect {
    DipRect::new(row.right() - 68.0, row.centre().y - 22.0, 68.0, BUTTON)
}

impl View for SetBoard {
    type Command = BoardCommand;

    fn size(&self) -> DipSize {
        DipSize {
            w: WIDTH,
            h: self.main_place().bottom() + SIDE,
        }
    }

    /// The buttons that take pictures out come after all pictures, so that those keep their places
    /// when the buttons are hidden during a move.
    fn controls(&self) -> Vec<Control<BoardCommand>> {
        use BoardCommand as C;
        let right = WIDTH - SIDE;
        let header = |i: f32| DipRect::new(right - i * BUTTON, TOP, BUTTON, BUTTON);
        let mut all = vec![
            Control::plain(C::Shrink, header(2.0)).tip(words::SHRINK),
            Control::plain(C::End, header(1.0)).tip(words::END),
        ];
        if !self.is_copied && !self.is_empty() {
            let place = DipRect::new(SIDE, STATUS.centre().y - 22.0, 190.0, BUTTON);
            all.push(Control::plain(C::CopyAgain, place));
        }
        let on_grid = |command, place| Control {
            kind: Kind::Bare,
            within: Some(self.grid()),
            ..Control::plain(command, place)
        };
        all.extend(self.tiles.iter().map(|tile| Control {
            carry: true,
            ..on_grid(C::Picture(tile.id), self.tile_place(tile))
        }));
        if self.carried.is_none() {
            all.extend(self.tiles.iter().map(|tile| {
                let place = remove_place(self.tile_place(tile));
                Control {
                    mouse_only: true,
                    ..on_grid(C::Remove(tile.id), place).tip(words::REMOVE)
                }
            }));
        }
        if self.taken_out.is_some() {
            let row = self.hint_row();
            let place = DipRect::new(row.right() - 96.0, row.y, 96.0, row.h);
            all.push(Control::plain(C::BringBack, place));
        }
        for (command, row) in [(C::Steps, self.steps_row()), (C::Joined, self.joined_row())] {
            all.push(Control {
                radius: BUTTON / 2.0,
                ..Control::plain(command, switch_place(row))
            });
        }
        all.push(Control::main(C::More, self.main_place()));
        all
    }

    fn can_drag(&self, at: DipPoint) -> bool {
        !self.grid().contains(at)
    }

    fn set_out(&self, stage: &mut Stage) {
        let (held, lying): (Vec<_>, Vec<_>) = self
            .tiles
            .iter()
            .enumerate()
            .partition(|(_, tile)| self.holds(tile));
        for layer in [lying, held] {
            for (_, tile) in &layer {
                self.lay_tile(stage, tile);
            }
            for (i, tile) in &layer {
                self.lay_number(stage, *i, tile);
            }
        }
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        let title = DipRect::new(SIDE + 6.0, TOP, 200.0, HEADER);
        let style = Type::medium(20.0);
        p.text(words::TITLE, title, style, Align::Left, theme.ink);
        if self.is_empty() {
            self.paint_empty(p, theme);
        } else if self.is_copied {
            self.paint_status(p, theme);
        }
        self.paint_scroll(p, theme);
        self.paint_hint(p, theme);
        self.paint_rows(p, theme);
    }

    fn paint_control(&self, c: &Control<BoardCommand>, hover: bool, p: &Painter, theme: &Theme) {
        use BoardCommand as C;
        let r = c.place;
        let icon = |data| {
            let square = r.inset(11.0);
            p.icon(data, icons::VIEW, square, icons::STROKE, theme.ink);
        };
        let track = DipRect::new(r.x + 6.0, r.y + 7.0, r.w - 12.0, 30.0);
        match c.command {
            C::Shrink => icon(icons::DOWN),
            C::End => icon(icons::CLOSE),
            C::CopyAgain => self.paint_copy_again(r, p, theme),
            // Drawn together with the pictures.
            C::Picture(_) => {}
            C::Remove(_) => paint_remove(r, hover, p, theme),
            C::BringBack => {
                let label = words::BRING_BACK;
                p.text(label, r, LOUD_STYLE, Align::Centre, theme.snap_text);
            }
            C::Steps => self.steps.paint(track, p, theme),
            C::Joined => self.joined.paint(track, p, theme),
            C::More => self.paint_more(r, p),
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<BoardCommand>) -> Spoken {
        use BoardCommand as C;
        // The number on the picture, as people read it.
        let step = |id| self.index_of(id).map_or(0, |i| i + 1);
        match c.command {
            C::Shrink => Spoken::new(words::SHRINK),
            C::End => Spoken::new(words::END),
            C::CopyAgain => Spoken::new(&words::copy_again(self.len())),
            C::Picture(id) => Spoken::new(&self.name_of(id)).hint(words::PICTURE_HINT),
            C::Remove(id) => Spoken::new(&words::take_out(step(id))),
            C::BringBack => Spoken::new(words::BRING_BACK).key(keys::UNDO),
            C::Steps => Spoken::new(words::STEPS).role(Role::Switch(self.steps.is_on())),
            C::Joined => Spoken::new(words::JOINED)
                .hint(words::JOINED_FOR)
                .role(Role::Switch(self.joined.is_on())),
            C::More => Spoken::new(words::MORE).key(&self.hotkey),
        }
    }

    /// The words that are on no button: what would be pasted, and what to do with the pictures.
    fn notes(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        if self.is_empty() {
            let (title, hint) = Self::empty_lines();
            notes.push(Note::new(NOTE_EMPTY, words::EMPTY, title));
            notes.push(Note::new(NOTE_EMPTY_HINT, words::EMPTY_HINT, hint));
        } else if self.is_copied {
            notes.push(Note::new(NOTE_STATUS, self.status(), STATUS));
        }
        if let Some(step) = self.taken_out {
            let words = words::taken_out(step);
            notes.push(Note::new(NOTE_TAKEN_OUT, words, self.hint_line()));
        } else if self.len() > 1 {
            notes.push(Note::new(NOTE_ORDER, words::ORDER, self.hint_line()));
        }
        notes
    }

    fn news(&self) -> Vec<String> {
        let taken_out = self.taken_out.map(words::taken_out);
        let state = match self.len() {
            0 => None,
            _ if self.is_copied => Some(self.status()),
            n => Some(words::copy_again(n)),
        };
        taken_out.into_iter().chain(state).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use domain::{
        geometry::PxSize,
        picture_set::{MAX_PICTURES, PictureSet},
    };

    use super::*;
    use crate::heard::{assert_named, named, names};

    fn board(count: usize) -> SetBoard {
        let mut set = PictureSet::new();
        for _ in 0..count {
            set.add(PxSize::new(10, 10)).unwrap();
        }
        let mut board = SetBoard::new("PrtScn".into());
        board.show(set.items().iter().map(|item| (item.id, None, None)));
        board.is_copied = true;
        board
    }

    fn order(b: &SetBoard) -> Vec<u64> {
        b.tiles.iter().map(|tile| tile.id.get()).collect()
    }

    fn point(x: f32, y: f32) -> DipPoint {
        DipPoint { x, y }
    }

    /// Takes the picture at `from` by its middle and holds it at the middle of place `to`.
    fn carry(b: &mut SetBoard, from: usize, to: usize) {
        let id = b.tiles[from].id;
        let (start, end) = (slot(from), slot(to));
        let by = point(end.x - start.x, end.y - start.y);
        let hand = point(
            SIDE + end.x + TILE.w / 2.0,
            GRID_TOP + end.y + TILE.h / 2.0 - b.scroll.at.y,
        );
        b.carry(id, by, hand);
    }

    #[test]
    fn heights_match_the_design() {
        for (count, height) in [(0, 378.0), (1, 428.0), (2, 428.0), (3, 540.0), (5, 580.0)] {
            assert_eq!(board(count).size().h, height, "{count} pictures");
        }
    }

    #[test]
    fn a_full_board_gives_way_to_the_height_the_screen_leaves() {
        let mut b = board(MAX_PICTURES);
        assert_eq!(b.size().h, 580.0);
        // 1080p at 200%, 768 lines at 125%, and a screen far too low.
        for room in [476.0, 550.0, 340.0, 120.0] {
            b.set_room(room);
            let main = b.controls().last().unwrap().place;
            assert_eq!(main.bottom() + SIDE, b.size().h);
            let one_row = b.grid().h == TILE.h;
            assert!(b.size().h <= room || one_row, "room {room}");
            assert!(b.grid().h >= TILE.h);
        }
        assert_eq!(b.grid().h, TILE.h);
        // With room again it is as it was designed.
        b.set_room(f32::INFINITY);
        assert_eq!(b.size().h, 580.0);
    }

    #[test]
    fn a_smaller_grid_still_scrolls_to_every_picture() {
        let mut b = board(MAX_PICTURES);
        b.set_room(400.0);
        let (grid, last) = (b.grid().h, b.tiles[MAX_PICTURES - 1].id);
        assert!(grid < GRID_MOST);
        b.reveal(last);
        assert_eq!(b.scroll.to.y, b.content_height() - grid);
        // A shorter grid moves what was scrolled to back into reach.
        b.set_room(f32::INFINITY);
        assert_eq!(b.scroll.to.y, b.content_height() - GRID_MOST);
    }

    #[test]
    fn room_changes_nothing_for_a_board_that_already_fits() {
        for count in [0, 1, 2, 3] {
            let mut b = board(count);
            let before = b.size();
            b.set_room(before.h);
            assert_eq!(b.size(), before, "{count} pictures");
        }
    }

    #[test]
    fn a_carried_picture_makes_room_for_itself_and_stays_where_it_is_put_down() {
        let mut b = board(4);
        let first = b.tiles[0].id;
        carry(&mut b, 0, 3);
        assert_eq!(order(&b), [1, 2, 3, 0]);
        assert_eq!(b.put_down(), Some((first, 3)));
        assert_eq!(b.put_down(), None);
    }

    #[test]
    fn nothing_moves_while_a_picture_is_held_over_its_own_place() {
        let mut b = board(4);
        carry(&mut b, 1, 1);
        assert_eq!(order(&b), [0, 1, 2, 3]);
        let second = b.tiles[1].id;
        assert_eq!(b.put_down(), Some((second, 1)));
    }

    #[test]
    fn a_picture_cannot_be_put_behind_the_last_place() {
        let mut b = board(3);
        carry(&mut b, 0, 9);
        assert_eq!(order(&b), [1, 2, 0]);
    }

    #[test]
    fn the_board_scrolls_only_as_far_as_there_are_pictures() {
        let mut b = board(8);
        b.turn_wheel(-1.0);
        assert_eq!(b.scroll.to.y, 112.0);
        b.turn_wheel(-9.0);
        assert_eq!(b.scroll.to.y, 440.0 - 256.0);
        b.turn_wheel(20.0);
        assert_eq!(b.scroll.to.y, 0.0);
        let last = b.tiles[7].id;
        b.reveal(last);
        assert_eq!(b.scroll.to.y, 440.0 - 256.0);
        let third = b.tiles[2].id;
        b.reveal(third);
        assert_eq!(b.scroll.to.y, 112.0);
        // With fewer pictures there is nothing to scroll any more.
        let left: Vec<_> = b
            .tiles
            .iter()
            .take(4)
            .map(|tile| (tile.id, None, None))
            .collect();
        b.show(left);
        assert_eq!(b.scroll.to.y, 0.0);
    }

    #[test]
    fn a_picture_held_at_the_lower_edge_goes_on_to_places_out_of_sight() {
        let mut b = board(10);
        let first = b.tiles[0].id;
        b.carry(first, point(0.0, 200.0), point(60.0, GRID_TOP + 250.0));
        let mut now = Instant::now();
        for _ in 0..200 {
            now += Duration::from_millis(16);
            b.step(now, false);
        }
        assert_eq!(b.scroll.at.y, b.scroll_most());
        assert_eq!(b.put_down(), Some((first, 8)));
    }

    #[test]
    fn pictures_slide_when_the_order_changes_and_then_rest() {
        let mut b = board(3);
        let turned: Vec<_> = b
            .tiles
            .iter()
            .rev()
            .map(|tile| (tile.id, None, None))
            .collect();
        b.show(turned);
        let start = Instant::now();
        assert!(b.step(start + Duration::from_millis(30), false));
        assert_ne!(b.tiles[0].at.at, slot(0));
        assert!(b.step(start + Duration::from_secs(1), false));
        assert!(!b.step(start + Duration::from_secs(2), false));
        for (i, tile) in b.tiles.iter().enumerate() {
            assert_eq!(tile.at.at, slot(i));
        }
    }

    #[test]
    fn pictures_cannot_be_taken_out_while_one_is_carried() {
        let mut b = board(3);
        let removes = |b: &SetBoard| {
            let all = b.controls();
            all.iter()
                .filter(|c| matches!(c.command, BoardCommand::Remove(_)))
                .count()
        };
        assert_eq!(removes(&b), 3);
        carry(&mut b, 0, 1);
        assert_eq!(removes(&b), 0);
    }
    #[test]
    fn every_state_of_the_board_has_names_for_what_it_shows() {
        for count in [0, 1, 2, 5, MAX_PICTURES] {
            for (is_copied, taken_out, is_set_up) in [
                (true, None, false),
                (false, None, false),
                (true, Some(2), true),
                (false, Some(1), true),
            ] {
                let mut b = board(count);
                b.is_copied = is_copied;
                b.taken_out = taken_out;
                b.steps.turn(is_set_up);
                b.joined.turn(is_set_up);
                let state = format!("{count} pictures, {is_copied}, {taken_out:?}, {is_set_up}");
                let scene = assert_named(&b, &state);
                assert_eq!(scene.title, words::TITLE);
                let said = names(&scene);
                for step in 1..=count {
                    let (picture, take_out) = (card::number(step), words::take_out(step));
                    assert!(said.contains(&picture.as_str()), "{state}: {picture}");
                    assert!(said.contains(&take_out.as_str()), "{state}: {take_out}");
                }
                if count > 0 {
                    assert_eq!(named(&scene, "ภาพที่ 1").hint, words::PICTURE_HINT);
                }
                let looks = |name: &str| named(&scene, name).role;
                assert_eq!(looks(words::STEPS), Role::Switch(is_set_up), "{state}");
                assert_eq!(looks(words::JOINED), Role::Switch(is_set_up), "{state}");
                assert_eq!(said.contains(&words::BRING_BACK), taken_out.is_some());
                assert_eq!(said.contains(&words::EMPTY), count == 0, "{state}");
                // Without a copy the button that copies says what is not yet there.
                let again = words::copy_again(count);
                assert_eq!(said.contains(&again.as_str()), !is_copied && count > 0);
                let news = usize::from(count > 0) + usize::from(taken_out.is_some());
                assert_eq!(b.news().len(), news, "{state}");
            }
        }
    }

    #[test]
    fn the_buttons_that_take_pictures_out_are_named_by_the_number_on_the_picture() {
        let mut b = board(3);
        let second = b.tiles[1].id;
        // The number is where the picture is, not what it was called.
        b.show(
            b.tiles
                .iter()
                .rev()
                .map(|tile| (tile.id, None, None))
                .collect::<Vec<_>>(),
        );
        let scene = assert_named(&b, "turned");
        let name = |id| words::take_out(b.index_of(id).unwrap() + 1);
        assert_eq!(name(second), "เอาภาพที่ 2 ออก");
        assert!(names(&scene).contains(&name(second).as_str()));
    }
    #[test]
    fn a_web_page_is_called_by_its_device_and_nothing_moves_for_it() {
        let plain = board(3);
        let mut b = SetBoard::new("PrtScn".into());
        let ids = plain.tiles.iter().map(|tile| tile.id);
        let devices = [Some(Device::Phone), None, Some(Device::Desktop)];
        b.show(ids.zip(devices).map(|(id, device)| (id, None, device)));
        b.is_copied = true;
        assert_eq!(b.size(), plain.size());
        let places = |b: &SetBoard| b.controls().iter().map(|c| c.place).collect::<Vec<_>>();
        assert_eq!(places(&b), places(&plain));
        let scene = assert_named(&b, "devices");
        for name in ["ภาพที่ 1 มือถือ", "ภาพที่ 2", "ภาพที่ 3 เดสก์ท็อป"]
        {
            assert_eq!(named(&scene, name).hint, words::PICTURE_HINT);
        }
    }

    #[test]
    fn the_name_of_a_device_lies_below_the_picture_and_inside_the_tile() {
        let tile = |device| Tile::new(board(1).tiles[0].id, None, device, slot(0));
        let (size, middle) = tile(None).room();
        assert_eq!((size, middle), (THUMB, point(TILE.w / 2.0, TILE.h / 2.0)));
        let (size, middle) = tile(Some(Device::Tablet)).room();
        assert!(middle.y + size.h / 2.0 < NAME.y && NAME.bottom() < TILE.h);
        let studio = crate::painter::Studio::new().unwrap();
        for device in Device::ALL {
            assert!(studio.measure(web::name(device), NAME_STYLE) < THUMB.w);
        }
    }
}
