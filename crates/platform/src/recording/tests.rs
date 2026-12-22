//! Whole recordings of made-up pictures and tones, made in this process and played again.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use domain::geometry::PxRect;

use super::{
    Ask, Recorded, Trouble, Why,
    child::{Orders, Set, shoot},
    rehearsal::{BARS, PITCH, Play, Seen, Show, Tones, set, watch},
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("snapkub-recording-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(folder))
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.0).map_or(0, Iterator::count)
    }

    fn set(&self, tones: Tones) -> Set {
        set(Play {
            folder: self.0.clone(),
            show: Show::Test,
            tones,
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ask(w: i32, h: i32, computer_sound: bool, microphone: bool) -> Ask {
    Ask {
        area: PxRect::new(0, 0, w, h),
        computer_sound,
        microphone,
    }
}

/// Records for this long from the first picture on.
fn record(set: &Set, ask: Ask, time: Duration) -> Result<Option<Recorded>, Trouble> {
    let orders = Arc::new(Orders::default());
    let also = orders.clone();
    let (tell, began) = channel();
    let person = thread::spawn(move || {
        // It fails when nothing begins.
        if began.recv().is_ok() {
            thread::sleep(time);
            also.end(Why::Stopped);
        }
    });
    let result = shoot(set, &ask, &orders, &mut || tell.send(()).unwrap());
    drop(tell);
    person.join().unwrap();
    result
}

const FRAME: f64 = 1.0 / 30.0;

fn check_pictures(seen: &Seen, recorded: &Recorded) {
    let length = recorded.length.as_secs_f64();
    let difference = seen.length.as_secs_f64() - length;
    assert!(difference.abs() < 2.0 * FRAME, "off by {difference}");
    let (first, last) = (seen.stills.first().unwrap(), seen.stills.last().unwrap());
    assert_eq!(first.at, Duration::ZERO);
    assert!((last.at.as_secs_f64() + FRAME - length).abs() < 0.001);
    for still in &seen.stills {
        let time = still.at.as_secs_f64();
        let count = f64::from(still.count - first.count) * FRAME;
        // The last picture is there once more at the end.
        assert!(
            still.at == last.at || (time - count).abs() < 1.6 * FRAME,
            "{time} {count}"
        );
        for (have, want) in still.bars.iter().zip(BARS) {
            for shift in [0, 8, 16] {
                let part = |c: u32| (c >> shift & 0xff) as i32;
                let off = (part(*have) - part(want)).abs();
                assert!(off <= 6, "{have:06x} instead of {want:06x}");
            }
        }
    }
}

#[test]
fn a_recording_plays_as_it_was() {
    let folder = Folder::new("whole");
    let ask = ask(641, 361, true, true);
    let recorded = record(&folder.set(Tones::Play), ask, Duration::from_secs(5));
    let recorded = recorded.unwrap().unwrap();
    assert_eq!((recorded.why, recorded.lost_sound), (Why::Stopped, false));
    assert_eq!(folder.files(), 1);
    let name = recorded.file.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("SnapKub 20") && name.ends_with(".mp4"));
    let seen = watch(&recorded.file);
    assert_eq!((seen.size.w, seen.size.h), (640, 360));
    check_pictures(&seen, &recorded);
    // A busy computer leaves some out.
    assert!(seen.stills.len() as f64 > recorded.length.as_secs_f64() / FRAME * 0.5);

    let late = seen.sound_is_late();
    assert!(
        late.len() >= 3 && late.iter().all(|late| late.abs() < 0.05),
        "{late:?}"
    );
    // Both devices play the same, so the tone is twice as loud as one, and as high as it was.
    let sound = seen.sound.unwrap();
    let begins = sound
        .iter()
        .position(|v| v.unsigned_abs() > 20_000)
        .unwrap();
    let tone = &sound[begins + 480..begins + 480 + 2400];
    let turns = tone.windows(2).filter(|v| v[0] < 0 && v[1] >= 0).count();
    assert!((turns as f32 - PITCH / 20.0).abs() <= 1.0, "{turns}");
    assert!(tone.iter().all(|v| v.unsigned_abs() < 30_000));
}

#[test]
fn a_recording_without_sound_has_none() {
    let folder = Folder::new("silent");
    let second = Duration::from_secs(1);
    let recorded = record(
        &folder.set(Tones::Refuse),
        ask(48, 48, false, false),
        second,
    );
    let recorded = recorded.unwrap().unwrap();
    assert!(!recorded.lost_sound);
    let seen = watch(&recorded.file);
    assert!(seen.sound.is_none());
    // Nothing plays on a computer without loudspeakers, and people should know why it is silent.
    let recorded = record(
        &folder.set(Tones::Refuse),
        ask(320, 240, true, false),
        second,
    );
    let recorded = recorded.unwrap().unwrap();
    assert!(recorded.lost_sound && watch(&recorded.file).sound.is_none());
    // But whoever wants to speak should not find out afterwards.
    let refused = record(
        &folder.set(Tones::Refuse),
        ask(320, 240, true, true),
        second,
    );
    assert_eq!(refused, Err(Trouble::NoMicrophone));
    assert_eq!(folder.files(), 2);
}

#[test]
fn a_device_that_goes_away_is_silent_from_then_on() {
    let folder = Folder::new("leaves");
    let ask = ask(320, 240, true, false);
    let recorded = record(&folder.set(Tones::Leave), ask, Duration::from_secs(4));
    let recorded = recorded.unwrap().unwrap();
    assert!(recorded.lost_sound);
    let sound = watch(&recorded.file).sound.unwrap();
    let length = sound.len() as f64 / 48_000.0;
    assert!(
        (length - recorded.length.as_secs_f64()).abs() < 0.05,
        "{length}"
    );
    assert!(sound[..96_000].iter().any(|v| v.unsigned_abs() > 3000));
    assert!(sound[96_000..].iter().all(|v| v.unsigned_abs() < 100));
}

#[test]
fn screens_of_every_shape_are_recorded() {
    let folder = Folder::new("shapes");
    for (w, h, film) in [
        (48, 1000, (48, 1000)),
        (1000, 49, (1000, 48)),
        (2160, 3840, (2160, 3840)),
        (3840, 2160, (3840, 2160)),
        (5120, 2880, (4096, 2304)),
    ] {
        let set = set(Play {
            folder: folder.0.clone(),
            show: Show::Page,
            tones: Tones::Play,
        });
        let recorded = record(&set, ask(w, h, false, false), Duration::from_millis(300));
        let recorded = recorded.unwrap().unwrap();
        let seen = watch(&recorded.file);
        assert_eq!((seen.size.w, seen.size.h), film);
        assert!(!seen.stills.is_empty());
    }
}

#[test]
fn no_room_means_no_file() {
    let folder = Folder::new("room");
    let mut set = folder.set(Tones::Play);
    set.room = Box::new(|_| Some(999_999_999));
    let refused = record(&set, ask(320, 240, true, true), Duration::ZERO);
    assert_eq!(refused, Err(Trouble::NoRoom));
    assert_eq!(folder.files(), 0);
}
