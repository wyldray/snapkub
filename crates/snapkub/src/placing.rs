//! Where the small windows go.

use domain::geometry::{DipSize, PxPoint, PxRect, Scale};
use platform::screens::{pointer, work_area};
use ui::panel::{Keyboard, Stand};

/// The menu grows out of the tray icon, which sits near this spot of its lower edge.
const MENU_ANCHOR: (f32, f32) = (0.76, 1.0);
/// Free space between a window and the edge of the screen.
const MARGIN: f32 = 12.0;
/// The same for what comes up after a capture.
const CORNER_ROOM: f32 = 20.0;
const ABOVE_TRAY: f32 = 8.0;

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

/// At the lower right of the screen people are looking at, out of the way of their work.
pub fn in_the_corner(size: DipSize) -> Option<Stand> {
    let (free, scale) = work_area(pointer())?;
    let size = scale.size_px(size);
    let room = scale.px(CORNER_ROOM);
    let corner = PxPoint::new(
        (free.right() - room - size.w).max(free.x),
        (free.bottom() - room - size.h).max(free.y),
    );
    Some(Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(corner, scale)
    })
}

/// With its lower right corner at `spot`, or as near as the screen allows.
pub fn up_from(spot: PxPoint, size: DipSize) -> Option<Stand> {
    // The corner itself lies just outside of what stands there.
    let (free, scale) = work_area(PxPoint::new(spot.x - 1, spot.y - 1))?;
    let size = scale.size_px(size);
    let place = PxRect::new(spot.x - size.w, spot.y - size.h, size.w, size.h).kept_in(free);
    Some(Stand {
        on_top: true,
        keyboard: Keyboard::Never,
        ..Stand::new(place.origin(), scale)
    })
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
    use super::*;

    const SIZE: DipSize = DipSize { w: 288.0, h: 222.0 };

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
