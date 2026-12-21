//! Pictures that are too long to be read as a whole.

use super::*;
use crate::{editor::popup::keys, scroll};

const LONG: PxSize = PxSize::new(900, 9_000);
const SECOND: Duration = Duration::from_secs(1);

/// Every row has a colour of its own, so that one in the wrong place shows.
fn rows_of_their_own(size: PxSize) -> Picture {
    let row = |i: i32| 0xFF00_0000 | (i / size.w * 1_871 + 77) as u32;
    Picture::new(size, (0..size.w * size.h).map(row).collect()).unwrap()
}

fn long() -> Desk {
    Desk::with(Home::Clipboard, LONG)
}

impl Desk {
    /// Turns the wheel down and waits until nothing moves.
    fn scroll(&mut self, notches: f32) {
        self.editor.turn_wheel(-notches);
        self.rest();
    }

    fn rest(&mut self) {
        self.editor.step(Instant::now() + SECOND, false, false);
    }

    /// How far down the picture is, in pixels of the window.
    fn down(&self) -> i32 {
        self.editor.fit().scroll()
    }

    fn most(&self) -> i32 {
        self.editor.fit().scroll_most()
    }

    /// The row of the picture that is this far below the upper edge of what people see.
    fn row(&self, y: i32) -> f32 {
        let seen = self.editor.fit().seen();
        let at = PxPoint::new(seen.x + 10, seen.y + y);
        self.editor.fit().to_picture(at).y
    }

    /// A spot from the corner of what people see.
    fn at(&self, x: i32, y: i32) -> PxPoint {
        let seen = self.editor.fit().seen();
        PxPoint::new(seen.x + x, seen.y + y)
    }

    fn hand(&mut self, what: Hand, at: PxPoint) -> Change {
        self.editor.hand(what, at, false, &self.studio)
    }

    fn face(&self) -> Face {
        let scale = Scale::from_dpi(DPI);
        let mut face = Face::new(&self.studio, &self.editor, Theme::LIGHT, scale, &[]).unwrap();
        self.draw(&mut face);
        face
    }

    /// As the window does it.
    fn draw(&self, face: &mut Face) {
        if self.editor.needs_dress() {
            face.dress(&self.studio, &self.editor);
        }
        face.draw(&self.studio, &self.editor, Touch::default())
            .unwrap();
    }
}

#[test]
fn a_long_picture_opens_at_its_top_and_scrolls_from_end_to_end() {
    let mut desk = long();
    let fit = desk.editor.fit();
    assert!(fit.is_long());
    assert_eq!((fit.zoom(), desk.down()), (1.0, 0));
    // It stays off the header and the bars.
    let plan = &desk.editor.plan;
    let seen = desk.editor.scale.rect_dip(fit.seen());
    assert!(seen.y >= plan.window_pane().bottom() && seen.x >= plan.tools_pane().right());
    assert!(seen.bottom() <= plan.question().y);
    desk.scroll(-3.0);
    assert_eq!(desk.down(), 0);
    desk.scroll(2.0);
    assert_eq!(desk.down(), desk.editor.scale.px(240.0));
    desk.scroll(9_999.0);
    assert_eq!(desk.down(), desk.most());
    assert_eq!(desk.editor.fit().sheet().bottom(), fit.seen().bottom());
    desk.scroll(-9_999.0);
    assert_eq!(desk.editor.fit(), fit);
}

#[test]
fn the_wheel_and_the_keys_do_nothing_to_a_picture_that_is_all_in_sight() {
    let mut desk = Desk::new(Home::Clipboard);
    let fit = desk.editor.fit();
    assert_eq!(desk.editor.turn_wheel(-3.0), Change::Nothing);
    for code in [keys::PAGE_DOWN, keys::END, keys::PAGE_UP, keys::HOME] {
        assert_eq!(desk.key(code, false), None);
    }
    let (changed, next) = desk.editor.step(Instant::now(), false, false);
    assert!(!changed && next == Next::Wait);
    assert_eq!(desk.editor.fit(), fit);
    // There is no bar, so this begins a crop as everywhere else.
    desk.tool(Tool::Crop);
    let way = desk.editor.plan.scroll_way().centre();
    let at = desk.editor.scale.px(way.x);
    desk.hand(Hand::Down, PxPoint::new(at, 300));
    assert!(desk.editor.editing.cropping().is_some());
}

#[test]
fn it_glides_unless_people_want_no_motion() {
    let mut desk = long();
    assert_eq!(desk.editor.turn_wheel(-4.0), Change::Anything);
    let start = Instant::now();
    let (changed, next) = desk
        .editor
        .step(start + Duration::from_millis(40), false, false);
    assert!(changed && next == Next::Frame);
    let on_the_way = desk.down();
    let end = desk.editor.scale.px(480.0);
    assert!(0 < on_the_way && on_the_way < end);
    let (changed, next) = desk.editor.step(start + SECOND, false, false);
    assert!(changed && next == Next::Wait);
    assert_eq!(desk.down(), end);

    let mut desk = long();
    desk.editor.turn_wheel(-4.0);
    let (changed, next) = desk.editor.step(Instant::now(), true, false);
    assert!(changed && next == Next::Wait);
    assert_eq!(desk.down(), end);
}

#[test]
fn keys_go_by_pages_and_to_the_ends() {
    let mut desk = long();
    let page = desk.editor.fit().seen().h;
    let mut press = |code| {
        desk.key(code, false);
        desk.rest();
        desk.down()
    };
    let one = press(keys::PAGE_DOWN);
    // What was at the lower edge is still in sight.
    assert!((page * 3 / 4..page).contains(&one), "{one} of {page}");
    assert_eq!(press(keys::PAGE_DOWN), 2 * one);
    assert_eq!(press(keys::PAGE_UP), one);
    assert_eq!(press(keys::HOME), 0);
    let end = press(keys::END);
    assert_eq!(end, desk.most());
    assert_eq!(desk.marks(), 0);
    // They go on while people hold them down.
    let key = KeyPress {
        code: keys::PAGE_UP,
        repeat: true,
        ..KeyPress::default()
    };
    desk.editor.key(key, &desk.studio);
    desk.rest();
    assert_eq!(desk.down(), end - one);
}

#[test]
fn what_is_open_keeps_the_wheel_and_the_keys() {
    let mut desk = long();
    desk.tool(Tool::Arrow);
    for open in [EditorCommand::Lines, EditorCommand::Icons] {
        desk.choose(open);
        desk.scroll(2.0);
        desk.key(keys::PAGE_DOWN, false);
        desk.rest();
        assert_eq!(desk.down(), 0, "{open:?}");
        assert!(desk.editor.popup.is_some());
    }
}

#[test]
fn a_mark_that_is_being_drawn_follows_the_wheel() {
    let mut desk = long();
    desk.tool(Tool::Figure);
    let (from, to) = (desk.at(100, 200), desk.at(400, 500));
    desk.hand(Hand::Down, from);
    desk.hand(Hand::Drag, to);
    desk.scroll(10.0);
    let down = desk.editor.scale.px(1_200.0);
    assert_eq!(desk.down(), down);
    let drawn = desk.editor.document().marks()[0].shape.extent();
    assert_eq!(
        (drawn.top, drawn.bottom),
        (200.5, (500 + down) as f32 + 0.5)
    );
    // Only the end moved, and the pointer still has it.
    desk.hand(Hand::Drag, PxPoint::new(to.x, to.y + 10));
    desk.hand(Hand::Up, PxPoint::new(to.x, to.y + 10));
    let drawn = desk.editor.document().marks()[0].shape.extent();
    assert_eq!(drawn.bottom, (510 + down) as f32 + 0.5);
    desk.scroll(3.0);
    assert_eq!(desk.editor.document().marks()[0].shape.extent(), drawn);
    desk.choose(EditorCommand::Undo);
    assert_eq!(desk.marks(), 0);
}

#[test]
fn a_drag_past_the_edge_ends_where_people_can_see_it() {
    let mut desk = long();
    desk.scroll(10.0);
    desk.tool(Tool::Arrow);
    let seen = desk.editor.fit().seen();
    desk.hand(Hand::Down, desk.at(100, 100));
    desk.hand(Hand::Drag, PxPoint::new(seen.x + 100, seen.bottom() + 70));
    desk.hand(Hand::Up, PxPoint::new(seen.x + 100, seen.bottom() + 70));
    let drawn = desk.editor.document().marks()[0].shape.extent();
    assert_eq!(drawn.bottom, desk.row(seen.h));
    // Nothing begins on rows that are behind the header or the bars.
    desk.hand(Hand::Down, PxPoint::new(seen.x + 100, seen.bottom() + 70));
    desk.hand(Hand::Up, PxPoint::new(seen.x + 300, seen.y + 300));
    assert_eq!(desk.marks(), 1);
}

#[test]
fn the_pointer_tells_what_is_under_it_after_the_picture_moved() {
    let mut desk = long();
    desk.tool(Tool::Arrow);
    desk.drag((100, 400), (500, 400));
    let at = desk.at(200, 220);
    desk.hand(Hand::Over, at);
    assert_eq!(desk.editor.cursor(at), Cursor::Cross);
    // 180 pixels: now the arrow is there.
    desk.scroll(1.0);
    assert_eq!(desk.editor.cursor(at), Cursor::Move);
    assert!(desk.editor.held_mark().is_some());
    desk.scroll(1.0);
    assert_eq!(desk.editor.cursor(at), Cursor::Cross);
}

#[test]
fn the_bar_can_be_dragged_and_its_way_can_be_pressed() {
    let mut desk = long();
    // Even with the tool that begins anywhere.
    desk.tool(Tool::Crop);
    let (scale, way) = (desk.editor.scale, desk.editor.plan.scroll_way());
    let at = |y: f32| PxPoint::new(scale.px(way.centre().x), scale.px(y));
    desk.hand(Hand::Over, at(way.y + 5.0));
    assert_eq!(desk.editor.cursor(at(way.y + 5.0)), Cursor::Arrow);
    // The bar is at the top, and stays under the pointer.
    desk.hand(Hand::Down, at(way.y + 5.0));
    desk.rest();
    assert_eq!(desk.down(), 0);
    desk.hand(Hand::Drag, at(way.y + 5.0 + way.h / 3.0));
    let third = desk.down();
    let share = third as f32 / desk.most() as f32;
    assert!((0.33..0.4).contains(&share), "{share}");
    desk.hand(Hand::Drag, at(way.y + 5_000.0));
    assert_eq!(desk.down(), desk.most());
    desk.hand(Hand::Drag, at(way.y + 5.0 + way.h / 3.0));
    assert_eq!(desk.down(), third);
    desk.hand(Hand::Up, at(way.y + 5.0 + way.h / 3.0));
    // Let go, it stays.
    desk.hand(Hand::Over, at(way.y + 300.0));
    assert_eq!(desk.down(), third);
    // A press beside the bar brings its middle there, and then people have hold of it.
    desk.hand(Hand::Down, at(way.bottom() - 1.0));
    desk.rest();
    assert_eq!(desk.down(), desk.most());
    desk.hand(Hand::Drag, at(way.centre().y));
    assert!((desk.down() - desk.most() / 2).abs() < 20);
    desk.hand(Hand::Lost, PxPoint::default());
    desk.hand(Hand::Drag, at(way.y));
    assert!((desk.down() - desk.most() / 2).abs() < 20);
    assert_eq!(desk.editor.document().crop().size(), LONG);
}

#[test]
fn the_field_goes_with_the_picture_and_typing_brings_it_back() {
    let mut desk = long();
    desk.scroll(5.0);
    desk.tool(Tool::Text);
    desk.hand(Hand::Down, desk.at(200, 300));
    desk.hand(Hand::Up, desk.at(200, 300));
    desk.write("แถวนี้");
    let place = |desk: &Desk| desk.editor.writing.as_ref().unwrap().place;
    let (before, spot) = (place(&desk), desk.editor.writing.as_ref().unwrap().spot.at);
    desk.scroll(1.0);
    assert!((place(&desk).y - before.y + 120.0).abs() < 0.01);
    assert_eq!((place(&desk).x, place(&desk).w), (before.x, before.w));
    // Out of sight. A press where it would be, above the picture, is a press beside it.
    desk.scroll(20.0);
    assert!(place(&desk).bottom() < 0.0);
    desk.scroll(-19.5);
    assert!(!desk.editor.is_on_field(DipPoint {
        x: place(&desk).centre().x,
        y: desk.editor.lane().y - 1.0,
    }));
    desk.scroll(30.0);
    // The words keep their keys.
    desk.key(keys::HOME, false);
    desk.rest();
    let lane = desk.editor.lane();
    let now = place(&desk);
    assert!(now.y >= lane.y - 1.0 && now.bottom() <= lane.bottom() + 1.0);
    desk.scroll(30.0);
    desk.write("ผิด");
    desk.rest();
    let now = place(&desk);
    assert!(now.y >= lane.y - 1.0 && now.bottom() <= lane.bottom() + 1.0);
    desk.scroll(30.0);
    let down = desk.down();
    desk.key(ENTER, false);
    assert_eq!(desk.texts(), ["ผิดแถวนี้"]);
    assert_eq!(desk.down(), down);
    let stands_at = |shape: &Shape| match shape {
        Shape::Text { at, .. } => Some(at.y),
        _ => None,
    };
    let text = &desk.editor.document().marks()[0].shape;
    assert_eq!(stands_at(text), Some(spot.y));
}

#[test]
fn a_field_at_the_edge_comes_into_sight_at_once() {
    let mut desk = long();
    desk.tool(Tool::Text);
    let seen = desk.editor.fit().seen();
    for y in [1, seen.h - 2] {
        desk.scroll(if y == 1 { 4.0 } else { 0.0 });
        desk.hand(Hand::Down, desk.at(200, y));
        desk.rest();
        desk.hand(Hand::Up, desk.at(200, y));
        let (place, lane) = (
            desk.editor.writing.as_ref().unwrap().place,
            desk.editor.lane(),
        );
        assert!(place.y >= lane.y - 1.0 && place.bottom() <= lane.bottom() + 1.0);
        desk.key(ESCAPE, false);
    }
}

#[test]
fn cropping_to_something_short_shows_all_of_it_and_undoing_that_goes_back_there() {
    let mut desk = long();
    desk.scroll(20.0);
    let (top, bottom) = (desk.row(200), desk.row(500));
    desk.tool(Tool::Crop);
    desk.drag((100, 200), (700, 500));
    let fit = desk.editor.fit();
    assert!(!fit.is_long() && desk.down() == 0);
    assert_eq!(desk.editor.document().crop().size(), PxSize::new(601, 301));
    // Now it settles, as every picture does.
    assert!(desk.editor.pop.is_some());
    desk.choose(EditorCommand::Undo);
    let fit = desk.editor.fit();
    assert!(fit.is_long() && desk.editor.pop.is_none());
    assert_eq!(desk.editor.grown, 1.0);
    let seen = fit.seen();
    let middle = desk.row(seen.h / 2);
    assert!(((top + bottom) / 2.0 - middle).abs() < 2.0, "{middle}");
    desk.choose(EditorCommand::Redo);
    assert!(!desk.editor.fit().is_long());
    assert_eq!(desk.down(), 0);
}

#[test]
fn cropping_to_something_long_keeps_what_people_look_at() {
    let mut desk = long();
    desk.tool(Tool::Crop);
    desk.hand(Hand::Down, desk.at(100, 300));
    desk.scroll(40.0);
    let seen = desk.editor.fit().seen();
    let middle = desk.row(seen.h / 2);
    desk.hand(Hand::Drag, desk.at(700, seen.h));
    desk.hand(Hand::Up, desk.at(700, seen.h));
    assert!(desk.editor.document().crop().y == 300 && desk.editor.fit().is_long());
    // The crop ends in sight, so this is its end.
    assert_eq!(desk.down(), desk.most());
    desk.choose(EditorCommand::Undo);
    let after = desk.row(desk.editor.fit().seen().h / 2);
    assert!((after - middle).abs() < 4.0, "{after} instead of {middle}");
    // Nothing settles: that would take all of the picture.
    assert!(desk.editor.pop.is_none());
}

#[test]
fn a_backdrop_or_another_screen_leaves_people_where_they_are() {
    let mut desk = long();
    desk.choose(EditorCommand::Backdrop);
    assert_eq!(desk.down(), 0);
    desk.scroll(9_999.0);
    desk.key(BACKSPACE, false);
    assert!(desk.editor.document().background().is_none());
    assert_eq!(desk.down(), desk.most());
    desk.scroll(-30.0);
    let middle = |desk: &Desk| desk.row(desk.editor.fit().seen().h / 2);
    let before = middle(&desk);
    // A small screen, on which the picture has to shrink.
    let small = (Scale::from_dpi(96), PxSize::new(1_000, 700));
    desk.editor.rescale(small.0);
    desk.editor.arrange(small.0, small.1, &desk.studio);
    assert!(desk.editor.fit().zoom() < 1.0);
    let after = middle(&desk);
    assert!((after - before).abs() < 300.0, "{after} and not {before}");
}

#[test]
fn undoing_a_mark_does_not_move_the_picture() {
    let mut desk = long();
    desk.tool(Tool::Arrow);
    desk.drag((100, 100), (300, 300));
    desk.scroll(20.0);
    let down = desk.down();
    desk.choose(EditorCommand::Undo);
    desk.rest();
    assert_eq!((desk.marks(), desk.down()), (0, down));
    desk.choose(EditorCommand::Redo);
    desk.rest();
    assert_eq!((desk.marks(), desk.down()), (1, down));
}

#[test]
fn the_hint_is_about_scrolling_until_people_have_done_it() {
    let mut desk = long();
    assert_eq!(desk.editor.hint()[1], words::SCROLL_TIP);
    desk.editor.key(
        KeyPress {
            code: keys::DOWN,
            ..KeyPress::default()
        },
        &desk.studio,
    );
    desk.rest();
    assert!(desk.down() > 0);
    assert_ne!(desk.editor.hint()[1], words::SCROLL_TIP);
}

#[test]
fn a_picture_that_is_placed_comes_into_sight() {
    let mut desk = long();
    desk.scroll(5.0);
    assert_eq!(desk.editor.place(striped(300, 200), &desk.studio), None);
    desk.rest();
    let placed = desk.editor.document().marks()[0].shape.extent();
    let middle = desk.row(desk.editor.fit().seen().h / 2);
    assert!(placed.top < middle && middle < placed.bottom);
}

#[test]
fn people_see_the_right_rows_and_nothing_else_moves() {
    for has_backdrop in [false, true] {
        let mut desk = Desk::showing(Home::Clipboard, rows_of_their_own(LONG));
        if has_backdrop {
            desk.choose(EditorCommand::Backdrop);
        }
        let mut face = desk.face();
        let first = face.front().unwrap().argb().to_vec();
        let width = face.size().w;
        let (scale, plan) = (desk.editor.scale, desk.editor.plan);
        let way = scale.rect_px(plan.scroll_way());
        // The hint is about scrolling until people have done it.
        let hint = plan.hint(Tray::Line).map(|line| scale.rect_px(line));
        for notches in [0.0, 1.0, 17.3, 9_999.0] {
            desk.scroll(notches);
            // The glass is poured only once.
            assert!(!desk.editor.needs_dress());
            desk.draw(&mut face);
            let (front, fit) = (face.front().unwrap().argb(), desk.editor.fit());
            let (seen, image) = (fit.seen(), fit.image());
            let pixel = |x: i32, y: i32| front[(y * width + x) as usize];
            for y in seen.y..seen.bottom() {
                let row = y - image.y;
                let is_row = (0..LONG.h).contains(&row);
                let wanted = if is_row {
                    0xFF00_0000 | (row * 1_871 + 77) as u32
                } else {
                    Swatch::Orange.argb()
                };
                assert_eq!(pixel(seen.middle().x, y), wanted, "{y}");
            }
            for (i, (now, before)) in (0..).zip(front.iter().zip(&first)) {
                let at = PxPoint::new(i % width, i / width);
                let may_change = [seen, way, hint[0], hint[1]];
                if !may_change.iter().any(|place| place.contains(at)) {
                    assert_eq!(now, before, "{at:?}");
                }
            }
        }
    }
}

#[test]
fn only_the_rows_that_people_see_are_scaled() {
    let wide = PxSize::new(3_200, 12_000);
    for has_backdrop in [false, true] {
        let mut desk = Desk::showing(Home::Clipboard, rows_of_their_own(wide));
        if has_backdrop {
            desk.choose(EditorCommand::Backdrop);
        }
        let all = desk.editor.sheet(desk.editor.fit().sheet()).unwrap();
        for notches in [0.0, 12.0, 9_999.0] {
            desk.scroll(notches);
            let fit = desk.editor.fit();
            assert!(fit.zoom() < 1.0);
            let part = desk.editor.seen_rows();
            assert!(part.h <= fit.seen().h + 2 * desk.editor.corner().ceil() as i32);
            let rows = desk.editor.sheet(part).unwrap();
            assert_eq!(rows.size(), part.size());
            // They are the same rows as if all of it had been made.
            for y in fit.seen().y..fit.seen().bottom() {
                let made = rows.row(y - part.y);
                assert!(made == all.row(y - fit.sheet().y), "{y}");
            }
        }
    }
}

#[test]
fn drawing_only_what_changed_is_enough_on_a_long_picture_too() {
    let mut desk = long();
    desk.scroll(10.0);
    let mut face = desk.face();
    let h = desk.editor.fit().seen().h;
    let steps = [(100, 60), (130, 20), (180, -40), (300, 90), (420, h - 5)];
    let steps: Vec<_> = steps
        .into_iter()
        .chain([(500, h + 60), (640, 300)])
        .collect();
    for tool in [
        Tool::Pen,
        Tool::Arrow,
        Tool::Figure,
        Tool::Cover,
        Tool::Step,
    ] {
        desk.tool(tool);
        follow_a_drag(&mut desk, &mut face, &steps);
    }
    // The last one is picked up again after it went partly out of sight.
    desk.scroll(1.0);
    desk.tool(Tool::Figure);
    let drawn = desk.editor.document().marks()[2].shape.extent();
    let corner = desk
        .editor
        .fit()
        .to_screen(PicPoint::new(drawn.right, drawn.bottom));
    let seen = desk.editor.fit().seen();
    let (x, y) = (corner.x as i32 - seen.x, corner.y as i32 - seen.y);
    follow_a_drag(&mut desk, &mut face, &[(x, y), (x + 9, y - 30), (x, h + 9)]);
    assert_ne!(desk.editor.document().marks()[2].shape.extent(), drawn);
}

#[test]
fn the_bar_is_next_to_the_picture_and_only_if_it_is_long() {
    let desk = long();
    let (way, room) = (desk.editor.plan.scroll_way(), desk.editor.plan.room());
    assert!(way.x >= room.right() && way.right() <= desk.editor.plan.size.w);
    assert!(way.w > 2.0 * scroll::BAR);
    assert!(desk.editor.is_on_scroll_way(way.centre()));
    assert!(
        !Desk::new(Home::Clipboard)
            .editor
            .is_on_scroll_way(way.centre())
    );
}
