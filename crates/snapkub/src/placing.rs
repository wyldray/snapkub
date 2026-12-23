//! Where the small windows go.

use domain::geometry::{DipSize, PxPoint, PxRect, PxSize, Scale};
use platform::screens::{pointer, work_area};
use ui::panel::{Keyboard, Panel, Stand, View};

/// The menu grows out of the tray icon, which sits near this spot of its lower edge.
const MENU_ANCHOR: (f32, f32) = (0.76, 1.0);
/// Free space between a window and the edge of the screen.
pub const MARGIN: f32 = 12.0;
/// The same for what comes up after a capture.
const CORNER_ROOM: f32 = 20.0;
/// Between two things that stand side by side there.
const CORNER_GAP: f32 = 12.0;
const ABOVE_TRAY: f32 = 8.0;
const TOP_ROOM: f32 = 18.0;

/// Next to the tray icon, or next to the pointer when Windows will not say where the icon is.
pub fn by_the_tray(icon: Option<PxRect>, size: DipSize) -> Option<Stand> {
    let icon = icon.unwrap_or_else(|| {
        let p = pointer();
        PxRect::new(p.x, p.y, 1, 1)
    });
    let (free, scale) = work_area(icon.middle())?;
    Some(Stand {
        anchor: MENU_ANCHOR,
        on_top: true,
        ..Stand::new(menu_corner(icon, size, free, scale), scale)
    })
}

/// Where the bar of the frozen screen will be, which is where people look next.
pub fn at_the_top(size: DipSize) -> Option<Stand> {
    let (free, scale) = work_area(pointer())?;
    let size = scale.size_px(size);
    let x = (free.middle().x - size.w / 2).max(free.x);
    Some(Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(PxPoint::new(x, free.y + scale.px(TOP_ROOM)), scale)
    })
}

/// Where something of this size stands at the lower edge of a screen, in the middle.
pub fn at_the_bottom(size: DipSize, (free, scale): (PxRect, Scale)) -> PxPoint {
    let size = scale.size_px(size);
    PxPoint::new(
        (free.middle().x - size.w / 2).max(free.x),
        (free.bottom() - scale.px(MARGIN) - size.h).max(free.y),
    )
}

/// In the middle of the screen people are looking at.
pub fn in_the_middle(size: DipSize) -> Option<Stand> {
    let (free, scale) = work_area(pointer())?;
    let size = scale.size_px(size);
    let c = free.middle();
    let corner = PxPoint::new(
        (c.x - size.w / 2).max(free.x),
        (c.y - size.h / 2).max(free.y),
    );
    Some(Stand::new(corner, scale))
}

/// At the lower right of the screen people are looking at, out of the way of their work. What
/// `stands` there already stays in sight.
pub fn in_the_corner(size: DipSize, stands: Option<PxRect>) -> Option<Stand> {
    let (free, scale) = work_area(pointer())?;
    let place = corner_place(scale.size_px(size), stands, free, scale);
    Some(Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(place.origin(), scale)
    })
}

/// Where the lower right corner of it is then, for something that may still take another height.
pub fn corner_spot(size: DipSize, stands: Option<PxRect>) -> Option<PxPoint> {
    let (free, scale) = work_area(pointer())?;
    let place = corner_place(scale.size_px(size), stands, free, scale);
    Some(PxPoint::new(
        place.right(),
        free.bottom() - scale.px(CORNER_ROOM),
    ))
}

fn corner_place(size: PxSize, stands: Option<PxRect>, free: PxRect, scale: Scale) -> PxRect {
    let room = scale.px(CORNER_ROOM);
    let place = PxRect::new(
        (free.right() - room - size.w).max(free.x),
        (free.bottom() - room - size.h).max(free.y),
        size.w,
        size.h,
    );
    next_to(place, stands, free, scale.px(CORNER_GAP))
}

/// To the left of what `stands` in the way, if the screen has room for both.
fn next_to(place: PxRect, stands: Option<PxRect>, free: PxRect, gap: i32) -> PxRect {
    let Some(stands) = stands.filter(|s| s.intersect(place).is_some()) else {
        return place;
    };
    let x = stands.x - gap - place.w;
    if x < free.x {
        return place;
    }
    PxRect { x, ..place }
}

/// The corner that `up_from` takes. What hangs over the edge of its screen still belongs there, and
/// not to the screen that the corner has reached.
pub fn lower_right(place: PxRect) -> PxPoint {
    let place = work_area(place.middle()).map_or(place, |(free, _)| place.kept_in(free));
    PxPoint::new(place.right(), place.bottom())
}

/// Moves a panel that hangs over the edge of its screen, or whose screen is gone.
pub fn bring_in<V: View>(panel: &mut Panel<V>) {
    let place = panel.place();
    if let Some((free, _)) = work_area(place.middle()) {
        panel.move_to(place.kept_in(free).origin());
    }
}

/// Next to a part of the screen, or inside it at an edge when it leaves no room around it. Never under
/// the pointer, which has work to do there.
pub fn beside(area: PxRect, gap: i32, size: DipSize) -> Option<Stand> {
    let (free, scale) = work_area(area.middle())?;
    let place = beside_place(area.grow(gap), scale.size_px(size), free, pointer())?;
    Some(Stand {
        on_top: true,
        ..Stand::new(place.origin(), scale)
    })
}

fn beside_place(area: PxRect, size: PxSize, free: PxRect, pointer: PxPoint) -> Option<PxRect> {
    let c = area.middle();
    let (x, y) = (c.x - size.w / 2, c.y - size.h / 2);
    let at = |x, y| PxRect::new(x, y, size.w, size.h).kept_in(free);
    let around = [
        at(x, area.bottom()),
        at(x, area.y - size.h),
        at(area.right(), y),
        at(area.x - size.w, y),
    ];
    let inside = [
        at(x, area.bottom() - size.h),
        at(x, area.y),
        at(area.x, area.y),
    ];
    let outside = around.into_iter().find(|p| p.intersect(area).is_none());
    outside.or(inside.into_iter().find(|p| !p.contains(pointer)))
}

/// The screen of what has its lower right corner at `spot`: what the taskbar leaves of it, and its
/// scale.
pub fn screen_at(spot: PxPoint) -> Option<(PxRect, Scale)> {
    // The corner itself lies just outside of what stands there.
    work_area(PxPoint::new(spot.x - 1, spot.y - 1))
}

/// With its lower right corner at `spot`, or as near as the screen allows. What `stands` there
/// already stays in sight.
pub fn up_from(spot: PxPoint, size: DipSize, stands: Option<PxRect>) -> Option<Stand> {
    let (free, scale) = screen_at(spot)?;
    let size = scale.size_px(size);
    let place = PxRect::new(spot.x - size.w, spot.y - size.h, size.w, size.h).kept_in(free);
    let place = next_to(place, stands, free, scale.px(CORNER_GAP));
    Some(Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(place.origin(), scale)
    })
}

/// The most height, in design units, that a window may have on the screen where `spot` is, which
/// is the lower right corner of what stands there. Without a spot it is the screen people look at.
pub fn height_room(spot: Option<PxPoint>) -> Option<f32> {
    let (free, scale) = spot.map_or_else(|| work_area(pointer()), screen_at)?;
    Some(room_in(free, scale))
}

/// What the taskbar leaves, less the free space at both edges.
fn room_in(free: PxRect, scale: Scale) -> f32 {
    (scale.dip(free.h) - 2.0 * CORNER_ROOM).max(0.0)
}

fn menu_corner(icon: PxRect, size: DipSize, free: PxRect, scale: Scale) -> PxPoint {
    let size = scale.size_px(size);
    let margin = scale.px(MARGIN);
    let keep = |v: i32, from: i32, room: i32, size: i32| {
        v.min(from + room - margin - size).max(from + margin)
    };
    let x = icon.middle().x - (size.w as f32 * MENU_ANCHOR.0) as i32;
    let y = icon.y - scale.px(ABOVE_TRAY) - size.h;
    PxPoint::new(
        keep(x, free.x, free.w, size.w),
        keep(y, free.y, free.h, size.h),
    )
}

#[cfg(test)]
mod tests {
    use domain::{
        geometry::PxSize,
        picture_set::{MAX_PICTURES, PictureSet},
    };
    use ui::set_board::SetBoard;

    use super::*;

    const SIZE: DipSize = DipSize { w: 288.0, h: 222.0 };

    #[test]
    fn a_full_board_fits_on_small_screens_with_its_main_button() {
        // 1080p at 200%, 768 lines at 125% and at 100%, each with the taskbar below.
        let cases = [
            (PxRect::new(0, 0, 1920, 1000), Scale::from_dpi(192)),
            (PxRect::new(0, 0, 1366, 718), Scale::from_dpi(120)),
            (PxRect::new(0, 0, 1024, 728), Scale::from_dpi(96)),
        ];
        let mut set = PictureSet::new();
        for _ in 0..MAX_PICTURES {
            set.add(PxSize::new(10, 10)).unwrap();
        }
        for (free, scale) in cases {
            let mut board = SetBoard::new("PrtScn".into());
            board.show(set.items().iter().map(|item| (item.id, None, None)));
            board.set_room(room_in(free, scale));
            let size = scale.size_px(board.size());
            // Standing with its lower right corner at the corner of the screen, as `up_from` does.
            let corner = PxPoint::new(free.right(), free.bottom());
            let place = PxRect::new(corner.x - size.w, corner.y - size.h, size.w, size.h);
            let place = place.kept_in(free);
            assert_eq!(place.intersect(free), Some(place), "{free:?}");
        }
    }

    #[test]
    fn what_stands_beside_an_area_covers_it_only_without_room_around() {
        let free = PxRect::new(0, 0, 1920, 1040);
        let size = PxSize::new(420, 76);
        let cases = [
            (PxRect::new(500, 200, 900, 600), Some((740, 800))),
            (PxRect::new(500, 200, 900, 840), Some((740, 124))),
            (PxRect::new(400, 0, 900, 1040), Some((1300, 482))),
            (PxRect::new(900, 0, 1020, 1040), Some((480, 482))),
        ];
        for (area, corner) in cases {
            let place = beside_place(area, size, free, area.middle()).unwrap();
            assert_eq!(Some((place.x, place.y)), corner, "{area:?}");
            assert_eq!(place.intersect(area), None);
        }
        let spots = [
            free.middle(),
            PxPoint::new(960, 1000),
            PxPoint::new(960, 20),
        ];
        let long = Scale::ONE.size_px(ui::long_panel::SIZE);
        for (size, pointer) in spots
            .map(|p| (size, p))
            .into_iter()
            .chain(spots.map(|p| (long, p)))
        {
            let place = beside_place(free, size, free, pointer).unwrap();
            assert!(!place.contains(pointer) && !place.contains(free.middle()));
            assert_eq!(place.intersect(free), Some(place));
        }
    }

    #[test]
    fn the_menu_stays_on_the_free_part_of_its_screen() {
        let scale = Scale::from_dpi(144);
        let screen = PxRect::new(-2560, 0, 2560, 1440);
        let cases = [
            // Taskbar below, above and at the left.
            (
                PxRect::new(-2560, 0, 2560, 1368),
                PxRect::new(-200, 1380, 36, 48),
            ),
            (
                PxRect::new(-2560, 72, 2560, 1368),
                PxRect::new(-200, 12, 36, 48),
            ),
            (
                PxRect::new(-2488, 0, 2488, 1440),
                PxRect::new(-2540, 1300, 36, 48),
            ),
        ];
        for (free, icon) in cases {
            let at = menu_corner(icon, SIZE, free, scale);
            let size = scale.size_px(SIZE);
            let place = PxRect::new(at.x, at.y, size.w, size.h);
            assert_eq!(place.intersect(free), Some(place), "{icon:?}");
            assert_eq!(place.intersect(screen), Some(place));
        }
    }
}
