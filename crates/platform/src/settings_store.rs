//! `%LOCALAPPDATA%\SnapKub\settings.json`. Each value is read on its own, so one bad value costs
//! only itself.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::PathBuf,
};

use application::ports::{PortError, SettingsStore};
use domain::{
    document::{
        Badge, Bend, Choices, Figure, FontName, Head, Icon, Lettering, Line, LineStyle, LineWidth,
        Swatch, TextSize,
    },
    settings::{Delay, Settings},
};
use serde_json::{Value, json, value::RawValue};

/// A real file is far smaller; anything bigger is not ours.
const LARGEST_FILE: u64 = 64 * 1024;

/// The two files that the app writes in `profile_folder`: the settings, and the file that is written
/// beside them and then renamed over them.
pub const FILE_NAMES: [&str; 2] = ["settings.json", "settings.new"];

/// The folder that holds the settings of the person who is signed in.
pub fn profile_folder() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("SnapKub")
}

pub struct JsonFile {
    path: PathBuf,
}

impl JsonFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn in_profile() -> Self {
        Self::new(profile_folder().join(FILE_NAMES[0]))
    }

    fn read(&self) -> Option<Value> {
        let mut text = Vec::new();
        fs::File::open(&self.path)
            .ok()?
            .take(LARGEST_FILE)
            .read_to_end(&mut text)
            .ok()?;
        // Some editors mark the start of a text file this way, and others write letters in an older way.
        let text = String::from_utf8_lossy(&text);
        values(text.trim_start_matches('\u{feff}'))
    }
}

impl SettingsStore for JsonFile {
    fn load(&self) -> Settings {
        parse(&self.read().unwrap_or_default())
    }

    fn save(&self, s: &Settings) -> Result<(), PortError> {
        let text = format!("{:#}\n", to_json(s));
        let write = || {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            // Written beside and swapped in, so a power cut never leaves half a file.
            let next = self.path.with_extension("new");
            let mut file = fs::File::create(&next)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&next, &self.path)
        };
        write().map_err(|e| PortError::System {
            what: "save settings",
            code: e.raw_os_error().unwrap_or(-1),
        })
    }
}

/// Every value is taken apart on its own. One that cannot be read is as good as not there.
fn values(text: &str) -> Option<Value> {
    let all: HashMap<String, Box<RawValue>> = serde_json::from_str(text).ok()?;
    let read = |(name, raw): (String, Box<RawValue>)| {
        let value = serde_json::from_str(raw.get()).ok()?;
        Some((name, value))
    };
    Some(Value::Object(all.into_iter().filter_map(read).collect()))
}

fn parse(v: &Value) -> Settings {
    let usual = Settings::default();
    let flag = |name: &str, otherwise| v[name].as_bool().unwrap_or(otherwise);
    let word = |name: &str| v[name].as_str();
    Settings {
        hotkey: v["hotkey"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(usual.hotkey),
        welcomed: flag("welcomed", usual.welcomed),
        took_print_screen: flag("tookPrintScreen", usual.took_print_screen),
        delay: v["delay"]
            .as_u64()
            .and_then(Delay::from_seconds)
            .unwrap_or_default(),
        editor_fills_screen: flag("editorFillsScreen", usual.editor_fills_screen),
        choices: Choices {
            colour: word("colour")
                .and_then(Swatch::from_key)
                .unwrap_or(usual.choices.colour),
            highlight: word("highlight")
                .and_then(Swatch::from_key)
                .unwrap_or(usual.choices.highlight),
            letters: Lettering {
                font: word("textFont").and_then(FontName::new),
                size: v["textSize"]
                    .as_u64()
                    .and_then(TextSize::from_number)
                    .unwrap_or_default(),
            },
            line: Line {
                width: v["lineWidth"]
                    .as_u64()
                    .and_then(LineWidth::from_number)
                    .unwrap_or_default(),
                style: word("lineStyle")
                    .and_then(LineStyle::from_key)
                    .unwrap_or_default(),
            },
            head: word("arrowHead")
                .and_then(Head::from_key)
                .unwrap_or_default(),
            bend: word("arrowBend")
                .and_then(Bend::from_key)
                .unwrap_or_default(),
            badge: word("badge").and_then(Badge::from_key).unwrap_or_default(),
            figure: word("figure")
                .and_then(Figure::from_key)
                .unwrap_or_default(),
            is_filled: flag("filled", false),
            icon: word("icon").and_then(Icon::from_key),
        },
    }
}

fn to_json(s: &Settings) -> Value {
    json!({
        "hotkey": s.hotkey.to_string(),
        "welcomed": s.welcomed,
        "tookPrintScreen": s.took_print_screen,
        "delay": s.delay.seconds(),
        "editorFillsScreen": s.editor_fills_screen,
        "colour": s.choices.colour.key(),
        "highlight": s.choices.highlight.key(),
        "textFont": s.choices.letters.font.as_ref().map(FontName::as_str),
        "textSize": s.choices.letters.size.number(),
        "lineWidth": s.choices.line.width.number(),
        "lineStyle": s.choices.line.style.key(),
        "arrowHead": s.choices.head.key(),
        "arrowBend": s.choices.bend.key(),
        "badge": s.choices.badge.key(),
        "figure": s.choices.figure.key(),
        "filled": s.choices.is_filled,
        "icon": s.choices.icon.map(Icon::key),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Settings {
        parse(&values(text).unwrap_or_default())
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let s = Settings {
            hotkey: "Ctrl + Shift + F9".parse().unwrap(),
            welcomed: true,
            took_print_screen: true,
            delay: Delay::Ten,
            editor_fills_screen: true,
            choices: Choices {
                colour: Swatch::Blue,
                highlight: Swatch::Green,
                letters: Lettering {
                    font: FontName::new("TH Sarabun New"),
                    size: TextSize::ALL[0],
                },
                line: Line {
                    width: LineWidth::THICKEST,
                    style: LineStyle::Dotted,
                },
                head: Head::Sharp,
                bend: Bend::Corner,
                badge: Badge::Sign,
                figure: Figure::Star,
                is_filled: true,
                icon: Some(Icon::Bulb),
            },
        };
        assert_eq!(parse(&to_json(&s)), s);
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let s = read(
            r#"{"hotkey":"S","tipsLeft":9999,"welcomed":true,"delay":7,"editorFillsScreen":"yes","colour":"pink","highlight":3,"textFont":"a\u0000b","textSize":25,"lineWidth":300,"lineStyle":"wavy","arrowHead":1,"arrowBend":"round","badge":"cloud","figure":7,"filled":"yes","icon":""}"#,
        );
        assert_eq!(
            s,
            Settings {
                welcomed: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_file_of_an_older_app_keeps_all_that_still_counts() {
        let s = read(r#"{"hotkey":"F9","tipsLeft":3,"welcomed":true}"#);
        assert!(s.welcomed);
        assert_eq!(s.hotkey.to_string(), "F9");
    }

    #[test]
    fn a_value_that_no_one_can_read_costs_only_itself() {
        for bad in [r#""textFont":"\ud800""#, r#""tipsLeft":1e999"#] {
            let read = read(&format!(r#"{{{bad},"welcomed":true,"hotkey":"F9"}}"#));
            assert!(read.welcomed, "{bad}");
            assert_eq!(read.hotkey.to_string(), "F9");
        }
        // Notepad as it was long ago wrote Thai letters in one byte each.
        let path = std::env::temp_dir().join(format!("snapkub-old-{}.json", std::process::id()));
        fs::write(&path, b"{\"textFont\":\"\xa1\xa2\",\"hotkey\":\"F9\"}").unwrap();
        let settings = JsonFile::new(path.clone()).load();
        fs::remove_file(path).unwrap();
        assert_eq!(settings.hotkey.to_string(), "F9");
    }

    #[test]
    fn a_broken_or_odd_file_means_defaults() {
        for text in ["", "{", "[]", "null", "{\"hotkey\":{}}"] {
            assert_eq!(read(text), Settings::default(), "{text}");
        }
    }

    #[test]
    fn a_file_that_was_changed_in_notepad_still_counts() {
        let path = std::env::temp_dir().join(format!("snapkub-mark-{}.json", std::process::id()));
        fs::write(&path, "\u{feff}{\"hotkey\":\"F9\"}").unwrap();
        let settings = JsonFile::new(path.clone()).load();
        fs::remove_file(path).unwrap();
        assert_eq!(settings.hotkey.to_string(), "F9");
    }

    #[test]
    fn an_oversized_file_is_ignored_and_saving_replaces_it() {
        let path = std::env::temp_dir().join(format!("snapkub-test-{}.json", std::process::id()));
        let padding = " ".repeat(LARGEST_FILE as usize);
        fs::write(&path, format!("{padding}{{\"welcomed\":true}}")).unwrap();
        let store = JsonFile::new(path.clone());
        assert!(!store.load().welcomed);
        let s = Settings {
            welcomed: true,
            ..Settings::default()
        };
        store.save(&s).unwrap();
        assert_eq!(store.load(), s);
        fs::remove_file(path).unwrap();
    }
}
