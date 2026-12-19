//! Pastes a picture for real, but on a window station of our own: that has its own clipboard, so the
//! one people are using stays as it is.
#![allow(clippy::unwrap_used, clippy::undocumented_unsafe_blocks)]

use std::{rc::Rc, slice, sync::mpsc, thread, time::Duration};

use application::{
    ports::{ClipboardWriter, PictureCodec},
    shelf::Shelf,
};
use domain::{geometry::PxSize, picture::Picture};
use platform::{
    codec::PngCodec,
    event_loop::{self, Next},
    host::Host,
};
use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HGLOBAL},
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_DIB,
            StationsAndDesktops::{
                CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, HDESK,
                SetProcessWindowStation, SetThreadDesktop,
            },
        },
    },
    core::{PCWSTR, w},
};

fn own_station() -> HDESK {
    unsafe {
        let station = CreateWindowStationW(None, 0, GENERIC_ALL.0, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(
            w!("default"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
        desktop
    }
}

fn picture() -> Picture {
    let argb = (0..7 * 5).map(|i| 0xff00_0000 | (i * 7_654_321)).collect();
    Picture::new(PxSize::new(7, 5), argb).unwrap()
}

fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

/// What another program gets when it pastes.
fn paste(format: u32) -> Option<Vec<u8>> {
    unsafe {
        OpenClipboard(None).unwrap();
        let data = GetClipboardData(format).ok().map(|h| {
            let block = HGLOBAL(h.0);
            let bytes = slice::from_raw_parts(GlobalLock(block).cast::<u8>(), GlobalSize(block));
            let copy = bytes.to_vec();
            let _ = GlobalUnlock(block);
            copy
        });
        CloseClipboard().unwrap();
        data
    }
}

fn check(png: Option<Vec<u8>>, bitmap: Option<Vec<u8>>) {
    let wanted = picture();
    // A clipboard block may be longer than what was put in it; PNG and bitmap know their own end.
    assert_eq!(
        PngCodec.decode(&png.unwrap()).unwrap().argb(),
        wanted.argb()
    );
    let bitmap = bitmap.unwrap();
    let stride = 24;
    for y in 0..5usize {
        let row = &bitmap[40 + (4 - y) * stride..];
        for x in 0..7usize {
            let got = &row[x * 3..x * 3 + 3];
            assert_eq!(got, &wanted.argb()[y * 7 + x].to_le_bytes()[..3]);
        }
    }
}

#[test]
fn another_program_gets_every_pixel_while_we_run_and_after_we_end() {
    let desktop = own_station().0 as isize;
    let host = Host::new().unwrap();
    let shelf = Shelf::new(Rc::new(PngCodec), picture());
    host.clipboard().unwrap().offer(shelf.clone()).unwrap();

    // Win+V and the cloud are told to stay out.
    for flag in [
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        assert_eq!(paste(format(flag)).unwrap()[..4], [0; 4]);
    }

    for packed in [false, true] {
        if packed {
            shelf.pack().unwrap();
            host.clipboard().unwrap().offer(shelf.clone()).unwrap();
        }
        let (send, receive) = mpsc::channel();
        let waker = host.waker();
        thread::spawn(move || {
            unsafe { SetThreadDesktop(HDESK(desktop as *mut _)).unwrap() };
            let png = paste(format(w!("PNG")));
            send.send((png, paste(u32::from(CF_DIB.0)))).unwrap();
            waker.wake();
        });
        let mut got = None;
        let mut turns = 0;
        event_loop::run(|| {
            got = receive.try_recv().ok();
            turns += 1;
            if got.is_some() || turns > 200 {
                Next::Quit
            } else {
                Next::WaitFor(Duration::from_millis(20))
            }
        });
        let (png, bitmap) = got.unwrap();
        check(png, bitmap);
    }

    // Nothing was asked for this time, so the app has to leave the picture behind as it goes.
    host.clipboard().unwrap().offer(shelf).unwrap();
    drop(host);
    let png = format(w!("PNG"));
    assert!(unsafe { IsClipboardFormatAvailable(png) }.is_ok());
    check(paste(png), paste(u32::from(CF_DIB.0)));
}
