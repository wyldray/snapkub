//! What the app and the process that records tell each other. All numbers go lowest byte first.
//!
//! The app says once what to record. After that it may say `STOP` or `GIVE_UP`, and the end of its pipe
//! means the same as `STOP`. The other side answers with `STARTED` when there is a first picture, and at
//! the end with one of the three others. Whoever reads checks everything, and takes nothing that is
//! longer than it can be.

use std::{
    ffi::OsString,
    io::{self, Read},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};

use domain::{
    film::film_size,
    geometry::{PxRect, PxSize},
};

use super::{Ask, Recorded, Trouble, Why, studio::LONGEST};

pub(super) const STOP: u8 = b's';
pub(super) const GIVE_UP: u8 = b'x';

const STARTED: u8 = 1;
const DONE: u8 = 2;
const FAILED: u8 = 3;
const GIVEN_UP: u8 = 4;

const COMPUTER: u8 = 1;
const MICROPHONE: u8 = 2;
const ASK_BYTES: usize = 17;

/// Windows takes no longer path than this many pairs of bytes.
const LONGEST_PATH: usize = 32_767;
/// What comes before the path: the kind, why it ended, whether sound is missing, the length and how long
/// the path is.
const HEAD_BYTES: usize = 15;
const MOST_BYTES: u64 = (HEAD_BYTES + 2 * LONGEST_PATH) as u64;

/// How it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum End {
    Done(Recorded),
    Failed(Trouble),
    GivenUp,
}

impl Ask {
    /// The size of the video. `None` when there cannot be one of such an area.
    pub(super) fn film(&self) -> Option<PxSize> {
        let PxRect { x, y, w, h } = self.area;
        x.checked_add(w).zip(y.checked_add(h))?;
        film_size(self.area.size())
    }

    pub(super) fn packed(&self) -> Vec<u8> {
        let flag = |asked: bool, flag: u8| if asked { flag } else { 0 };
        let flags = flag(self.computer_sound, COMPUTER) | flag(self.microphone, MICROPHONE);
        let PxRect { x, y, w, h } = self.area;
        let mut out = vec![flags];
        out.extend([x, y, w, h].iter().flat_map(|n| n.to_le_bytes()));
        out
    }

    /// Reads exactly one, and leaves what comes after it.
    pub(super) fn receive(mut from: impl Read) -> io::Result<Self> {
        let refused = || io::Error::from(io::ErrorKind::InvalidData);
        let mut bytes = [0; ASK_BYTES];
        from.read_exact(&mut bytes)?;
        let mut rest = bytes.as_slice();
        let [flags] = part(&mut rest).ok_or_else(refused)?;
        let mut number = || part(&mut rest).map(i32::from_le_bytes).ok_or_else(refused);
        let area = PxRect::new(number()?, number()?, number()?, number()?);
        let ask = Self {
            area,
            computer_sound: flags & COMPUTER != 0,
            microphone: flags & MICROPHONE != 0,
        };
        if flags & !(COMPUTER | MICROPHONE) != 0 || ask.film().is_none() {
            return Err(refused());
        }
        Ok(ask)
    }
}

/// Takes the first bytes away from `rest`.
fn part<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
    let (part, after) = rest.split_first_chunk()?;
    *rest = after;
    Some(*part)
}

pub(super) fn started() -> [u8; 1] {
    [STARTED]
}

impl End {
    pub(super) fn packed(&self) -> Vec<u8> {
        match self {
            Self::GivenUp => vec![GIVEN_UP],
            Self::Failed(trouble) => vec![FAILED, trouble.number()],
            Self::Done(done) => {
                let path: Vec<u16> = done.file.as_os_str().encode_wide().collect();
                let length = done.length.as_millis() as u64;
                let mut out = vec![DONE, done.why.number(), u8::from(done.lost_sound)];
                out.extend(length.to_le_bytes());
                out.extend((path.len() as u32).to_le_bytes());
                out.extend(path.iter().flat_map(|unit| unit.to_le_bytes()));
                out
            }
        }
    }

    /// Nothing at all if this is not exactly one answer within the limits.
    fn unpacked(answer: &[u8]) -> Option<Self> {
        let mut rest = answer;
        let [kind] = part(&mut rest)?;
        let end = match kind {
            GIVEN_UP => Self::GivenUp,
            FAILED => Self::Failed(Trouble::from_number(u8::from_le_bytes(part(&mut rest)?))?),
            DONE => {
                let [why, lost] = part(&mut rest)?;
                let length = Duration::from_millis(u64::from_le_bytes(part(&mut rest)?));
                let units = usize::try_from(u32::from_le_bytes(part(&mut rest)?)).ok()?;
                if units > LONGEST_PATH || length > LONGEST + Duration::from_secs(1) || lost > 1 {
                    return None;
                }
                let (path, after) = rest.split_at_checked(2 * units)?;
                rest = after;
                Self::Done(Recorded {
                    file: path_of(path)?,
                    length,
                    why: Why::from_number(why)?,
                    lost_sound: lost == 1,
                })
            }
            _ => return None,
        };
        rest.is_empty().then_some(end)
    }
}

/// Only a whole path that Windows can open as it is.
fn path_of(bytes: &[u8]) -> Option<PathBuf> {
    let units = bytes
        .as_chunks()
        .0
        .iter()
        .map(|two| u16::from_le_bytes(*two));
    let units: Vec<u16> = units.collect();
    let path = PathBuf::from(OsString::from_wide(&units));
    (!units.contains(&0) && Path::new(&path).is_absolute()).then_some(path)
}

/// Reads all that the other side says. `has_started` is called when there is a first picture. `None` when
/// what comes makes no sense or stops halfway.
pub(super) fn follow(mut from: impl Read, has_started: impl FnOnce()) -> Option<End> {
    let mut first = [0];
    from.read_exact(&mut first).ok()?;
    let mut answer = Vec::new();
    if first == started() {
        has_started();
    } else {
        answer.extend(first);
    }
    from.take(MOST_BYTES + 1).read_to_end(&mut answer).ok()?;
    End::unpacked(&answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(file: &str) -> End {
        End::Done(Recorded {
            file: file.into(),
            length: Duration::from_millis(61_234),
            why: Why::DiskFull,
            lost_sound: true,
        })
    }

    #[test]
    fn a_wish_arrives_as_it_was_sent_and_nothing_after_it_is_read() {
        for (computer_sound, microphone) in [(false, false), (true, false), (false, true)] {
            let ask = Ask {
                area: PxRect::new(-1920, 5, 640, 48),
                computer_sound,
                microphone,
            };
            let mut sent = ask.packed();
            sent.push(STOP);
            let mut pipe = sent.as_slice();
            assert_eq!(Ask::receive(&mut pipe).unwrap(), ask);
            assert_eq!(pipe, [STOP]);
            for end in 0..ASK_BYTES {
                assert!(Ask::receive(&sent[..end]).is_err());
            }
        }
    }

    #[test]
    fn a_wish_that_cannot_be_is_refused() {
        let sent = |flags: u8, area: [i32; 4]| {
            let numbers = area.iter().flat_map(|n| n.to_le_bytes());
            Ask::receive(&*[flags].into_iter().chain(numbers).collect::<Vec<_>>())
        };
        assert!(sent(3, [0, 0, 48, 48]).is_ok());
        assert!(sent(4, [0, 0, 48, 48]).is_err());
        for area in [
            [0, 0, 47, 48],
            [0, 0, 48, 0],
            [0, 0, -48, -48],
            [i32::MAX, 0, 48, 48],
            [0, 1, 48, i32::MAX],
            [i32::MIN, i32::MIN, i32::MIN, i32::MIN],
        ] {
            assert!(sent(0, area).is_err(), "{area:?}");
        }
    }

    #[test]
    fn an_answer_arrives_as_it_was_given() {
        let ends = [
            End::GivenUp,
            End::Failed(Trouble::NoMicrophone),
            done(r"C:\วิดีโอ\a.mp4"),
            done(r"\\server\share\a.mp4"),
        ];
        for end in ends {
            for has_started in [false, true] {
                let mut sent = end.packed();
                if has_started {
                    sent.splice(0..0, started());
                }
                let mut heard = false;
                assert_eq!(follow(&*sent, || heard = true), Some(end.clone()));
                assert_eq!(heard, has_started);
            }
        }
    }

    #[test]
    fn an_answer_that_stops_halfway_or_goes_on_is_refused() {
        for end in [End::GivenUp, End::Failed(Trouble::Other), done(r"C:\a.mp4")] {
            let whole = end.packed();
            for end in 0..whole.len() {
                assert_eq!(follow(&whole[..end], || ()), None);
            }
            assert_eq!(follow(&*[&whole[..], &[0]].concat(), || ()), None);
        }
        assert_eq!(follow(&[STARTED, STARTED][..], || ()), None);
        assert_eq!(follow(&[STARTED][..], || ()), None);
        assert_eq!(follow(io::repeat(DONE), || ()), None);
    }

    #[test]
    fn answers_that_cannot_be_true_are_refused() {
        let changed = |at: usize, to: u8| {
            let mut answer = done(r"C:\a.mp4").packed();
            answer[at] = to;
            End::unpacked(&answer)
        };
        assert!(changed(0, DONE).is_some());
        // The kind, the reason, the lost sound, the length, and the size of the path.
        for (at, to) in [(0, 9), (1, 99), (2, 2), (8, 1), (11, 200), (14, 255)] {
            assert_eq!(changed(at, to), None, "byte {at}");
        }
        assert_eq!(End::unpacked(&[FAILED, 99]), None);
        for path in ["", "a.mp4", r"..\a.mp4", "C:a.mp4", "C:\\a\0.mp4"] {
            assert_eq!(End::unpacked(&done(path).packed()), None, "{path:?}");
        }
    }

    #[test]
    fn nothing_that_is_printed_names_the_file() {
        let printed = format!("{:?}", done(r"C:\secret\a.mp4"));
        assert!(
            !printed.contains("secret") && !printed.contains("mp4"),
            "{printed}"
        );
    }
}
