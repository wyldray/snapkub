//! How the browser and we talk: each message is JSON with a zero after it.
//!
//! What comes in is made from pages that anybody may have written. A message that is too long or makes no
//! sense is passed over, and none of its text ever gets into an error.

use std::{
    collections::HashMap,
    io::{BufRead, Read},
};

use serde_json::value::RawValue;

/// A strip of a page takes at most some ten million bytes. More than this is no answer to us.
pub(super) const LONGEST_MESSAGE: usize = 128 * 1024 * 1024;

/// Hands over one message after the other, until there are no more or `take` wants no more.
pub(super) fn listen(from: impl BufRead, longest: usize, mut take: impl FnMut(Message) -> bool) {
    let mut from = from;
    loop {
        let mut text = Vec::new();
        let room = longest as u64 + 1;
        let Ok(read) = from.by_ref().take(room).read_until(0, &mut text) else {
            return;
        };
        if text.pop() != Some(0) {
            if read < room as usize || !pass_over(&mut from) {
                return;
            }
            continue;
        }
        if let Some(message) = Message::new(text)
            && !take(message)
        {
            return;
        }
    }
}

/// Goes on behind the next zero. `false` when there is none.
fn pass_over(from: &mut impl BufRead) -> bool {
    loop {
        let Ok(some) = from.fill_buf() else {
            return false;
        };
        if some.is_empty() {
            return false;
        }
        let end = some.iter().position(|b| *b == 0);
        let used = end.map_or(some.len(), |end| end + 1);
        from.consume(used);
        if end.is_some() {
            return true;
        }
    }
}

/// One message. Its text can be very long, so it is there only once.
pub(super) struct Message {
    text: String,
    /// Which question it answers.
    pub id: Option<u64>,
    /// What has happened, if it answers no question.
    pub event: Option<String>,
    /// Which page it is about.
    pub session: Option<String>,
}

pub(super) type Parts<'a> = HashMap<&'a str, &'a RawValue>;

fn parts(text: &str) -> Option<Parts<'_>> {
    serde_json::from_str(text).ok()
}

impl Message {
    fn new(text: Vec<u8>) -> Option<Self> {
        let text = String::from_utf8(text).ok()?;
        let parts = parts(&text)?;
        let read = |name| parts.get(name).map(|part: &&RawValue| part.get());
        let word = |name| read(name).and_then(|part| serde_json::from_str::<String>(part).ok());
        let id = read("id").and_then(|part| serde_json::from_str(part).ok());
        let (event, session) = (word("method"), word("sessionId"));
        Some(Self {
            id,
            event,
            session,
            text,
        })
    }

    /// The browser could not do what it was asked for.
    pub fn is_refusal(&self) -> bool {
        parts(&self.text).is_none_or(|parts| parts.contains_key("error"))
    }

    /// What it says, as JSON: the answer, or more about what has happened.
    fn body(&self) -> Option<Parts<'_>> {
        let mut parts = parts(&self.text)?;
        let body = parts.remove("result").or_else(|| parts.remove("params"))?;
        self::parts(body.get())
    }

    /// The parts of one part of what it says, each as it was sent. One that cannot be read spoils no other.
    pub fn parts_of(&self, name: &str) -> Option<Parts<'_>> {
        parts(self.body()?.get(name)?.get())
    }

    /// A part of what it says, by the names on the way to it.
    pub fn value(&self, path: &[&str]) -> Option<serde_json::Value> {
        let (first, rest) = path.split_first()?;
        let mut value: serde_json::Value =
            serde_json::from_str(self.body()?.get(first)?.get()).ok()?;
        for name in rest {
            value = value.get_mut(name)?.take();
        }
        Some(value)
    }

    pub fn word(&self, path: &[&str]) -> Option<String> {
        match self.value(path)? {
            serde_json::Value::String(word) => Some(word),
            _ => None,
        }
    }

    pub fn number(&self, path: &[&str]) -> Option<f64> {
        self.value(path)?.as_f64()
    }

    /// The bytes that this part holds.
    pub fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        let part = self.body()?.get(name)?.get();
        unpacked(part.strip_prefix('"')?.strip_suffix('"')?.as_bytes())
    }
}

/// What base64 stands for.
fn unpacked(text: &[u8]) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let filled = text.iter().rev().take_while(|b| **b == b'=').count();
    let text = text.get(..text.len() - filled)?;
    if filled > 2 {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(text.len() / 4 * 3 + 2).ok()?;
    for group in text.chunks(4) {
        let mut bits = 0u32;
        for digit in group {
            bits = bits << 6 | u32::from(digit_value(*digit)?);
        }
        bits <<= 6 * (4 - group.len());
        let [_, a, b, c] = bits.to_be_bytes();
        bytes.extend([a, b, c].into_iter().take(group.len() * 3 / 4));
    }
    Some(bytes)
}

fn digit_value(digit: u8) -> Option<u8> {
    Some(match digit {
        b'A'..=b'Z' => digit - b'A',
        b'a'..=b'z' => digit - b'a' + 26,
        b'0'..=b'9' => digit - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Cursor};

    use super::*;

    fn heard(text: &[u8], longest: usize) -> Vec<Message> {
        let mut all = Vec::new();
        // A small buffer, so that messages lie across its edge.
        let from = BufReader::with_capacity(7, Cursor::new(text.to_vec()));
        listen(from, longest, |message| {
            all.push(message);
            true
        });
        all
    }

    #[test]
    fn messages_come_one_by_one_whatever_is_between_them() {
        let text = b"{\"id\":1,\"result\":{}}\0nonsense\0\0[1]\0\xff\xfe\0{\"id\":\0{\"method\":\"A.b\",\"params\":{\"n\":4.5},\"sessionId\":\"S\"}\0{\"id\":9";
        let all = heard(text, 1000);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].id, all[0].event.as_deref()), (Some(1), None));
        assert!(!all[0].is_refusal());
        assert_eq!(all[1].event.as_deref(), Some("A.b"));
        assert_eq!(all[1].session.as_deref(), Some("S"));
        assert_eq!(all[1].number(&["n"]), Some(4.5));
    }

    #[test]
    fn a_message_that_is_too_long_is_passed_over_and_the_next_one_is_heard() {
        let long = format!("{{\"id\":1,\"result\":\"{}\"}}", "x".repeat(200));
        let text = format!("{long}\0{{\"id\":2}}\0");
        for longest in [50, long.len() - 1] {
            let ids: Vec<_> = heard(text.as_bytes(), longest)
                .iter()
                .map(|m| m.id)
                .collect();
            assert_eq!(ids, [Some(2)], "{longest}");
        }
        assert_eq!(heard(text.as_bytes(), long.len()).len(), 2);
        assert!(heard(long.as_bytes(), 50).is_empty());
    }

    #[test]
    fn listening_ends_when_nobody_wants_more() {
        let mut count = 0;
        listen(Cursor::new(b"{}\0{}\0{}\0"), 100, |_| {
            count += 1;
            count < 2
        });
        assert_eq!(count, 2);
    }

    #[test]
    fn parts_of_a_message_are_found_by_their_names() {
        let text = br#"{"id":3,"result":{"a":{"b":{"c":"d"}},"data":"aGk=","odd":"\u0061"}}"#;
        let text = [&text[..], b"\0"].concat();
        let message = heard(&text, 1000).remove(0);
        assert_eq!(message.word(&["a", "b", "c"]).as_deref(), Some("d"));
        assert_eq!(message.word(&["a", "x", "c"]), None);
        assert_eq!(message.word(&["a"]), None);
        assert_eq!(message.word(&[]), None);
        assert_eq!(message.bytes("data").as_deref(), Some(&b"hi"[..]));
        assert_eq!(message.bytes("odd"), None);
        let refusal = heard(b"{\"id\":3,\"error\":{\"message\":\"no\"}}\0", 100).remove(0);
        assert!(refusal.is_refusal());
        assert_eq!(refusal.value(&["message"]), None);
    }

    #[test]
    fn base64_is_read_back_to_the_last_byte() {
        for (text, bytes) in [
            ("", &b""[..]),
            ("Zg==", b"f"),
            ("Zm8=", b"fo"),
            ("Zm9v", b"foo"),
            ("Zm9vYmFy", b"foobar"),
            ("+/+/", &[0xfb, 0xff, 0xbf]),
        ] {
            assert_eq!(unpacked(text.as_bytes()).as_deref(), Some(bytes), "{text}");
        }
        for text in [
            "Z",
            "Zg",
            "Zg=",
            "Z===",
            "====",
            "Zm=v",
            "Zm 9",
            "Zm9v\n",
            "Zm9\u{e9}",
        ] {
            assert_eq!(unpacked(text.as_bytes()), None, "{text}");
        }
    }
}
