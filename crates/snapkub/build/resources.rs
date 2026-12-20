//! Writes a resource file as the linker takes it, so that no resource compiler has to be found.

use std::error::Error;

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const VERSION: u16 = 16;
/// Words that are the same for everybody.
const NEUTRAL: u16 = 0;
const UTF_16: u16 = 1200;

/// The icon gets the number 1, under which Windows and the app itself look for it.
pub fn file(icon: &[u8], name: &str, version: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut file = Vec::new();
    // Every resource file begins with an empty resource.
    add(&mut file, 0, 0, &[]);
    let mut group = icon.get(..6).ok_or("the icon file is too short")?.to_vec();
    let count = u16::from_le_bytes([group[4], group[5]]);
    for number in 1..=count {
        let at = 6 + 16 * usize::from(number - 1);
        let entry = icon.get(at..at + 16).ok_or("an icon is missing")?;
        let word = |at: usize| {
            entry[at..at + 4]
                .iter()
                .rev()
                .fold(0, |n, b| n << 8 | usize::from(*b))
        };
        let (length, from) = (word(8), word(12));
        let picture = icon.get(from..from + length).ok_or("an icon is cut off")?;
        add(&mut file, ICON, number, picture);
        // Here the group names the picture. In the icon file the same place says where it begins.
        group.extend(&entry[..12]);
        group.extend(number.to_le_bytes());
    }
    add(&mut file, ICON_GROUP, 1, &group);
    add(&mut file, VERSION, 1, &about(name, version)?);
    Ok(file)
}

fn add(file: &mut Vec<u8>, kind: u16, number: u16, content: &[u8]) {
    const HEADER: u32 = 32;
    file.extend((content.len() as u32).to_le_bytes());
    file.extend(HEADER.to_le_bytes());
    // A number in place of a name is marked by 0xFFFF.
    words(file, &[0xFFFF, kind, 0xFFFF, number]);
    // The version of the data, how it is kept in memory, its language, and two more versions.
    words(file, &[0, 0, 0, NEUTRAL, 0, 0, 0, 0]);
    file.extend(content);
    fill(file);
}

/// What File Explorer and Task Manager say about the program.
fn about(name: &str, version: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut numbers = [0_u16; 4];
    for (number, part) in numbers.iter_mut().zip(version.split('.')) {
        *number = part.parse()?;
    }
    let [major, minor, patch, build] = numbers;
    let mut fixed = Vec::new();
    for value in [0xFEEF_04BD_u32, 0x0001_0000] {
        fixed.extend(value.to_le_bytes());
    }
    for _ in ["file", "product"] {
        words(&mut fixed, &[minor, major, build, patch]);
    }
    // No flags, a program for Windows.
    for value in [0x3F_u32, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(value.to_le_bytes());
    }
    let strings: Vec<u8> = [
        ("FileDescription", name),
        ("FileVersion", version),
        ("InternalName", name),
        ("ProductName", name),
        ("ProductVersion", version),
    ]
    .into_iter()
    .flat_map(|(key, value)| text(key, value))
    .collect();
    let table = block(&format!("{NEUTRAL:04x}{UTF_16:04x}"), &[], 0, 1, &strings);
    let strings = block("StringFileInfo", &[], 0, 1, &table);
    let mut languages = Vec::new();
    words(&mut languages, &[NEUTRAL, UTF_16]);
    let length = languages.len() as u16;
    let languages = block("Translation", &languages, length, 0, &[]);
    let languages = block("VarFileInfo", &[], 0, 1, &languages);
    let length = fixed.len() as u16;
    let inside = [strings, languages].concat();
    Ok(block("VS_VERSION_INFO", &fixed, length, 0, &inside))
}

fn text(key: &str, value: &str) -> Vec<u8> {
    let mut content = Vec::new();
    words(&mut content, &wide(value));
    // Counted in letters here, and not in bytes.
    let length = content.len() as u16 / 2;
    block(key, &content, length, 1, &[])
}

/// `kind` is 1 for text. What is `inside` comes after the content.
fn block(key: &str, content: &[u8], length: u16, kind: u16, inside: &[u8]) -> Vec<u8> {
    let mut block = Vec::new();
    words(&mut block, &[0, length, kind]);
    words(&mut block, &wide(key));
    fill(&mut block);
    block.extend(content);
    fill(&mut block);
    block.extend(inside);
    let whole = (block.len() as u16).to_le_bytes();
    block[..2].copy_from_slice(&whole);
    fill(&mut block);
    block
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn words(to: &mut Vec<u8>, words: &[u16]) {
    to.extend(words.iter().flat_map(|word| word.to_le_bytes()));
}

/// Everything begins at a multiple of four bytes.
fn fill(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}
