//! Measures how well the reader reads, how long it takes, and how much memory it uses.
//!
//! ```text
//! cargo run --release -p ocr --example accuracy -- <folder> [options]
//! ```
//!
//! The folder holds the pictures as `<name>.png` and a `refs.json` that says, for each name, the
//! text of every row: `{"<name>": {"refs": ["first row", "second row"]}}`.
//!
//! Options:
//! - `--canvas 1920x1080`: pastes each picture 1:1 on an empty screen of that size, the way a
//!   picture sits in a real screenshot.
//! - `--dense 3840x2160`: fills a screen of that size with copies of the pictures, to time the
//!   worst realistic case. There is nothing to score, so only time and memory are printed.
//! - `--blank 8760x2880`: reads an empty screen of that size, to time the cheapest case.
//! - `--only text`: only pictures whose name holds `text`.
//! - `--set name=value`: changes one tuning number, for example `--set scale=1.5`.
//! - `--hold`: when done, prints `HOLD` and waits for a line on standard input, so that the
//!   peak memory of this process can be read from outside before it ends.
//! - `--show`: prints the text read from every picture.

use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use application::ports::{PictureCodec, TextReader};
use domain::{geometry::PxSize, picture::Picture};
use ocr::{OpenThaiReader, Tuning, canonical};
use platform::codec::PngCodec;

struct Options {
    folder: PathBuf,
    canvas: Option<(i32, i32)>,
    dense: Option<(i32, i32)>,
    blank: Option<(i32, i32)>,
    only: Option<String>,
    tuning: Tuning,
    hold: bool,
    show: bool,
}

fn parse_size(text: &str) -> Result<(i32, i32), String> {
    let (w, h) = text.split_once('x').ok_or("a size looks like 1920x1080")?;
    Ok((
        w.parse().map_err(|_| "bad width")?,
        h.parse().map_err(|_| "bad height")?,
    ))
}

fn set(tuning: &mut Tuning, name: &str, value: &str) -> Result<(), String> {
    let number = || {
        value
            .parse::<f32>()
            .map_err(|_| format!("{name}: not a number"))
    };
    let count = || {
        value
            .parse::<usize>()
            .map_err(|_| format!("{name}: not a count"))
    };
    match name {
        "scale" => tuning.scale = number()?,
        "enlarge_limit" => tuning.enlarge_limit = number()?,
        "tile_width" => tuning.tile_width = count()?,
        "tile_height" => tuning.tile_height = count()?,
        "tile" => {
            tuning.tile_width = count()?;
            tuning.tile_height = count()?;
        }
        "overlap" => tuning.overlap = count()?,
        "threshold" => tuning.threshold = number()?,
        "box_threshold" => tuning.box_threshold = number()?,
        "unclip" => tuning.unclip = number()?,
        "min_side" => tuning.min_side = number()?,
        "vertical_padding" => tuning.vertical_padding = number()?,
        "crop_enlarge" => tuning.crop_enlarge = number()?,
        "drop_below" => tuning.drop_below = number()?,
        "second_reader" => tuning.second_reader = value == "true",
        _ => return Err(format!("unknown tuning number {name}")),
    }
    Ok(())
}

fn options() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().ok_or("give the folder with the pictures")?);
    let mut options = Options {
        folder,
        canvas: None,
        dense: None,
        blank: None,
        only: None,
        tuning: Tuning::default(),
        hold: false,
        show: false,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--canvas" => options.canvas = Some(parse_size(&value()?)?),
            "--dense" => options.dense = Some(parse_size(&value()?)?),
            "--blank" => options.blank = Some(parse_size(&value()?)?),
            "--only" => options.only = Some(value()?),
            "--set" => {
                let pair = value()?;
                let (name, text) = pair.split_once('=').ok_or("--set name=value")?;
                set(&mut options.tuning, name, text)?;
            }
            "--hold" => options.hold = true,
            "--show" => options.show = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

/// Where the picture goes on a screen of a given size: the same places the report used.
fn corner_for(canvas: (i32, i32)) -> (i32, i32) {
    match canvas {
        (1920, 1080) => (160, 100),
        (2560, 1440) => (240, 140),
        (3840, 2160) => (400, 300),
        (600, 400) => (20, 0),
        (w, h) => (w / 12, h / 10),
    }
}

fn paste(canvas: (i32, i32), picture: &Picture) -> Result<Picture, String> {
    let (width, height) = canvas;
    let size = picture.size();
    let background = picture
        .pixel(domain::geometry::PxPoint::new(2, 2))
        .unwrap_or(0xFFFF_FFFF);
    let mut argb = vec![background; width as usize * height as usize];
    let (left, top) = corner_for(canvas);
    blit(&mut argb, canvas, picture, (left, top));
    let _ = size;
    Picture::new(PxSize::new(width, height), argb).map_err(|e| e.to_string())
}

fn blit(argb: &mut [u32], canvas: (i32, i32), picture: &Picture, at: (i32, i32)) {
    let size = picture.size();
    for y in 0..size.h {
        let target_y = at.1 + y;
        if target_y < 0 || target_y >= canvas.1 {
            continue;
        }
        let from = picture.row(y);
        let start = (target_y as usize) * canvas.0 as usize;
        for (x, pixel) in from.iter().enumerate() {
            let target_x = at.0 + x as i32;
            if target_x >= 0 && target_x < canvas.0 {
                argb[start + target_x as usize] = *pixel;
            }
        }
    }
}

/// A screen full of the pictures, row after row, with a gap between them.
fn dense(canvas: (i32, i32), pictures: &[Picture]) -> Result<Picture, String> {
    let first = pictures.first().ok_or("no pictures")?;
    let background = first
        .pixel(domain::geometry::PxPoint::new(2, 2))
        .unwrap_or(0xFFFF_FFFF);
    let mut argb = vec![background; canvas.0 as usize * canvas.1 as usize];
    let gap = 8;
    let (mut x, mut y, mut row_height) = (gap, gap, 0);
    'fill: for picture in pictures.iter().cycle() {
        let size = picture.size();
        if x + size.w > canvas.0 {
            x = gap;
            y += row_height + gap;
            row_height = 0;
        }
        if y + size.h > canvas.1 || size.w > canvas.0 {
            break 'fill;
        }
        blit(&mut argb, canvas, picture, (x, y));
        x += size.w + gap;
        row_height = row_height.max(size.h);
    }
    Picture::new(PxSize::new(canvas.0, canvas.1), argb).map_err(|e| e.to_string())
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Edit distance over characters, with one row of memory.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let substitute = previous[j] + usize::from(x != y);
            current.push(substitute.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}

struct Score {
    accuracy: f64,
    edits: usize,
    reference_length: usize,
}

/// The report's metric: both texts cleaned the same way, whitespace collapsed, then one minus
/// the edits over the length of the reference.
fn score(reference_rows: &[String], read_rows: &[String]) -> Score {
    let reference: Vec<char> = collapse(
        &reference_rows
            .iter()
            .map(|row| collapse(&canonical(row)))
            .collect::<Vec<_>>()
            .join(" "),
    )
    .chars()
    .collect();
    let read: Vec<char> = collapse(
        &read_rows
            .iter()
            .map(|r| collapse(r))
            .collect::<Vec<_>>()
            .join(" "),
    )
    .chars()
    .collect();
    let edits = distance(&reference, &read);
    Score {
        accuracy: 1.0 - edits as f64 / reference.len().max(1) as f64,
        edits,
        reference_length: reference.len(),
    }
}

fn partial_note(is_partial: bool) -> &'static str {
    if is_partial {
        " (a part is missing)"
    } else {
        ""
    }
}

fn memory_line() -> String {
    format!(
        "private working set now {:.1} MB, promised {:.1} MB",
        platform::memory::in_use() as f64 / 1e6,
        platform::memory::promised() as f64 / 1e6
    )
}

fn run() -> Result<(), String> {
    let options = options()?;
    let refs: serde_json::Value = serde_json::from_slice(
        &std::fs::read(options.folder.join("refs.json")).map_err(|e| format!("refs.json: {e}"))?,
    )
    .map_err(|e| format!("refs.json: {e}"))?;
    let mut names: Vec<String> = refs
        .as_object()
        .ok_or("refs.json is not an object")?
        .keys()
        .filter(|name| {
            options
                .only
                .as_ref()
                .is_none_or(|only| name.contains(only.as_str()))
        })
        .cloned()
        .collect();
    names.sort();
    let reader = OpenThaiReader::with_tuning(options.tuning.clone());
    println!("tuning {:?}", reader.tuning());
    let codec = PngCodec;
    let load = |name: &str| -> Result<Picture, String> {
        let path: PathBuf = Path::new(&options.folder).join(format!("{name}.png"));
        let bytes = std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
        codec.decode(&bytes).map_err(|e| format!("{name}: {e}"))
    };

    if let Some(canvas) = options.dense.or(options.blank) {
        let pictures: Vec<Picture> = names.iter().map(|n| load(n)).collect::<Result<_, _>>()?;
        let screen = if options.blank.is_some() {
            let size = PxSize::new(canvas.0, canvas.1);
            Picture::new(
                size,
                vec![0xFFFF_FFFF; canvas.0 as usize * canvas.1 as usize],
            )
            .map_err(|e| e.to_string())?
        } else {
            dense(canvas, &pictures)?
        };
        let started = Instant::now();
        let reading = reader.read(&screen).map_err(|e| e.to_string())?;
        let took = started.elapsed();
        let lines = reading.lines;
        let characters: usize = lines.iter().map(|l| l.text.chars().count()).sum();
        println!(
            "dense {}x{}: {} lines{}, {characters} characters, {:.0} ms, {}",
            canvas.0,
            canvas.1,
            lines.len(),
            partial_note(reading.is_partial),
            took.as_secs_f64() * 1e3,
            memory_line()
        );
        return finish(&options);
    }

    let (mut total, mut sum, mut worst) = (Duration::ZERO, 0.0, (f64::MAX, String::new()));
    let mut pooled = (0usize, 0usize);
    for name in &names {
        let reference_rows: Vec<String> = refs[name]["refs"]
            .as_array()
            .ok_or("a picture has no refs")?
            .iter()
            .filter_map(|row| row.as_str().map(str::to_owned))
            .collect();
        let mut picture = load(name)?;
        if let Some(canvas) = options.canvas {
            picture = paste(canvas, &picture)?;
        }
        let started = Instant::now();
        let reading = reader.read(&picture).map_err(|e| format!("{name}: {e}"))?;
        let took = started.elapsed();
        let lines = reading.lines;
        let read_rows: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
        let result = score(&reference_rows, &read_rows);
        println!(
            "{name:<44} {:6.2}%  {:3}/{:3} edits  rows {}/{}{}  {:6.0} ms",
            result.accuracy * 100.0,
            result.edits,
            result.reference_length,
            read_rows.len(),
            reference_rows.len(),
            partial_note(reading.is_partial),
            took.as_secs_f64() * 1e3
        );
        if options.show {
            for line in &lines {
                println!("    {:?} {}", line.place, line.text);
            }
        }
        total += took;
        sum += result.accuracy;
        pooled = (pooled.0 + result.edits, pooled.1 + result.reference_length);
        if result.accuracy < worst.0 {
            worst = (result.accuracy, name.clone());
        }
    }
    let count = names.len().max(1) as f64;
    println!(
        "MEAN {:.2}%  pooled {:.2}%  worst {:.2}% ({})  total {:.1} s  per picture {:.0} ms  {}",
        sum / count * 100.0,
        (1.0 - pooled.0 as f64 / pooled.1.max(1) as f64) * 100.0,
        worst.0 * 100.0,
        worst.1,
        total.as_secs_f64(),
        total.as_secs_f64() * 1e3 / count,
        memory_line()
    );
    finish(&options)
}

/// With `--hold` the process stays until told to go, so the caller can read its peak memory.
fn finish(options: &Options) -> Result<(), String> {
    if options.hold {
        println!("HOLD");
        std::io::stdout().flush().map_err(|e| e.to_string())?;
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(2);
    }
}
