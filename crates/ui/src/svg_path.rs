//! Reads the path data of the design's icons, so a picture in the design and in the app is the
//! same text.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Arc {
        rx: f32,
        ry: f32,
        turn: f32,
        large: bool,
        clockwise: bool,
        x: f32,
        y: f32,
    },
    Close,
}

/// Understands `M L H V C S A Z` in both cases. Stops at the first thing it does not know.
pub fn read(text: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut pen = Pen::default();
    let mut rest = Reader(text);
    let mut command = None;
    loop {
        if let Some(next) = rest.letter() {
            command = Some(next);
        } else if rest.is_empty() {
            return steps;
        }
        let Some(step) = command.and_then(|c| pen.follow(c, &mut rest)) else {
            return steps;
        };
        steps.push(step);
        // More numbers after a move are lines; after a close there must be a new command.
        command = match command {
            Some('M') => Some('L'),
            Some('m') => Some('l'),
            Some('z' | 'Z') => None,
            other => other,
        };
    }
}

#[derive(Default)]
struct Pen {
    x: f32,
    y: f32,
    start: (f32, f32),
    /// The last curve's second handle, which `S` mirrors.
    handle: Option<(f32, f32)>,
}

impl Pen {
    fn follow(&mut self, command: char, rest: &mut Reader) -> Option<Step> {
        let handle = self.handle.take();
        let (ox, oy) = if command.is_ascii_lowercase() {
            (self.x, self.y)
        } else {
            (0.0, 0.0)
        };
        match command.to_ascii_uppercase() {
            'M' => {
                self.to(ox + rest.number()?, oy + rest.number()?);
                self.start = (self.x, self.y);
                Some(Step::Move(self.x, self.y))
            }
            'L' => {
                self.to(ox + rest.number()?, oy + rest.number()?);
                Some(Step::Line(self.x, self.y))
            }
            'H' => {
                self.x = ox + rest.number()?;
                Some(Step::Line(self.x, self.y))
            }
            'V' => {
                self.y = oy + rest.number()?;
                Some(Step::Line(self.x, self.y))
            }
            'C' => {
                let mut p = [0.0; 6];
                for (i, v) in p.iter_mut().enumerate() {
                    *v = rest.number()? + if i % 2 == 0 { ox } else { oy };
                }
                Some(self.curve(p))
            }
            'S' => {
                let (hx, hy) = handle.unwrap_or((self.x, self.y));
                let mut p = [2.0 * self.x - hx, 2.0 * self.y - hy, 0.0, 0.0, 0.0, 0.0];
                for (i, v) in p.iter_mut().enumerate().skip(2) {
                    *v = rest.number()? + if i % 2 == 0 { ox } else { oy };
                }
                Some(self.curve(p))
            }
            'A' => {
                let (rx, ry, turn) = (rest.number()?, rest.number()?, rest.number()?);
                let (large, clockwise) = (rest.flag()?, rest.flag()?);
                self.to(ox + rest.number()?, oy + rest.number()?);
                Some(Step::Arc {
                    rx,
                    ry,
                    turn,
                    large,
                    clockwise,
                    x: self.x,
                    y: self.y,
                })
            }
            'Z' => {
                (self.x, self.y) = self.start;
                Some(Step::Close)
            }
            _ => None,
        }
    }

    fn curve(&mut self, p: [f32; 6]) -> Step {
        self.to(p[4], p[5]);
        self.handle = Some((p[2], p[3]));
        Step::Curve(p)
    }

    fn to(&mut self, x: f32, y: f32) {
        (self.x, self.y) = (x, y);
    }
}

struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn skip_gaps(&mut self) {
        self.0 = self
            .0
            .trim_start_matches(|c: char| c == ',' || c.is_whitespace());
    }

    fn is_empty(&mut self) -> bool {
        self.skip_gaps();
        self.0.is_empty()
    }

    fn letter(&mut self) -> Option<char> {
        self.skip_gaps();
        let c = self.0.chars().next().filter(char::is_ascii_alphabetic)?;
        self.0 = &self.0[1..];
        Some(c)
    }

    /// `0` and `1` in arcs may stand right next to the following number.
    fn flag(&mut self) -> Option<bool> {
        self.skip_gaps();
        let on = match self.0.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.0 = &self.0[1..];
        Some(on)
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_gaps();
        let mut dot = false;
        let end = self
            .0
            .char_indices()
            .find(|(i, c)| match c {
                '-' | '+' => *i > 0,
                '.' => std::mem::replace(&mut dot, true),
                c => !c.is_ascii_digit(),
            })
            .map_or(self.0.len(), |(i, _)| i);
        let (number, rest) = self.0.split_at(end);
        let value = number.parse().ok()?;
        self.0 = rest;
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_kinds_of_coordinates() {
        assert_eq!(
            read("M4 8h7M12 4v7l-1.5.5z"),
            [
                Step::Move(4.0, 8.0),
                Step::Line(11.0, 8.0),
                Step::Move(12.0, 4.0),
                Step::Line(12.0, 11.0),
                Step::Line(10.5, 11.5),
                Step::Close,
            ]
        );
    }

    #[test]
    fn arcs_end_where_the_next_command_starts() {
        let steps = read("M7.500 7a7.200 7.200 0 1 0 9 0l1 1");
        assert!(matches!(
            steps[1],
            Step::Arc { large: true, clockwise: false, x, y, .. } if x == 16.5 && y == 7.0
        ));
        assert_eq!(steps[2], Step::Line(17.5, 8.0));
    }

    #[test]
    fn a_smooth_curve_mirrors_the_last_handle() {
        let steps = read("M0 0C1 1 2 4 4 4s3 1 4 0");
        assert_eq!(steps[2], Step::Curve([6.0, 4.0, 7.0, 5.0, 8.0, 4.0]));
    }

    #[test]
    fn numbers_after_a_move_are_lines() {
        assert_eq!(
            read("m1 1 2 2"),
            [Step::Move(1.0, 1.0), Step::Line(3.0, 3.0)]
        );
    }

    #[test]
    fn broken_text_ends_quietly() {
        for text in ["", "M", "M1", "Q1 2", "M1 1zz", "M1 1L--", "1 2", "Mก"] {
            assert!(read(text).len() <= 3, "{text}");
        }
    }
}
