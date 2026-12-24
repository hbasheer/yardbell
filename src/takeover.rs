use std::collections::HashMap;
use std::sync::Mutex;

// A session leaves the AI only when the person sends it a message: text typed or pasted, then
// Enter. A terminal answers the program's queries by itself the moment it opens, and keys such as
// Ctrl+C, Esc, the arrows or a prompt's answer act without a message, so none of them count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Text,
    Erase,
    ClearLine,
    Interrupt,
    Escape,
    Enter,
    Answer,
    Other,
}

fn step(drafted: usize, key: Key) -> (usize, bool) {
    match key {
        Key::Text => (drafted + 1, false),
        Key::Erase => (drafted.saturating_sub(1), false),
        Key::ClearLine | Key::Interrupt => (0, false),
        Key::Enter => (0, drafted > 0),
        Key::Escape | Key::Answer | Key::Other => (drafted, false),
    }
}

// What has been typed into each session and not sent yet, from every terminal and message box,
// so text pasted from one and sent from another still counts. It belongs to the agent that was
// running then: a new session under the same name starts with nothing typed.
#[derive(Default)]
pub struct Drafts {
    sessions: Mutex<HashMap<(String, String), Draft>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Draft {
    agent: Option<u32>,
    chars: usize,
}

impl Drafts {
    // At a prompt that waits for a choice, a key pressed with nothing typed is its answer, as with
    // "y" then Enter at a yes or no question. Only the first key of a frame can be one, since a
    // person presses one key at a time.
    pub fn sent(
        &self,
        machine: &str,
        session: &str,
        agent: Option<u32>,
        keys: impl IntoIterator<Item = Key>,
        asking: bool,
    ) -> bool {
        let id = (machine.to_string(), session.to_string());
        let mut all = self.sessions.lock().expect("drafts lock");
        let mut drafted = all
            .get(&id)
            .filter(|d| d.agent == agent)
            .map_or(0, |d| d.chars);
        let mut sent = false;
        let mut keys = keys.into_iter().peekable();
        let answer = (drafted == 0 && asking && keys.peek() == Some(&Key::Text))
            .then(|| keys.next().map(|_| Key::Answer))
            .flatten();
        for key in answer.into_iter().chain(keys) {
            let (next, now) = step(drafted, key);
            drafted = next;
            sent |= now;
        }
        match drafted {
            0 => all.remove(&id),
            chars => all.insert(id, Draft { agent, chars }),
        };
        sent
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Seq {
    #[default]
    Ground,
    Esc,
    Csi {
        param: u32,
        plain: bool,
    },
    Ss3,
    Text {
        esc: bool,
    },
    MouseBytes(u8),
}

// Reads the bytes a terminal sends, which may split a sequence over several frames.
#[derive(Debug, Default)]
pub struct Reader {
    seq: Seq,
    pasting: bool,
}

const PASTE_START: u32 = 200;
const PASTE_END: u32 = 201;

impl Reader {
    pub fn keys(&mut self, bytes: &[u8]) -> Vec<Key> {
        let mut keys = Vec::new();
        for &b in bytes {
            if let Some(key) = self.byte(b) {
                keys.push(key);
            }
        }
        // xterm.js sends each key's whole sequence in one frame, so an ESC that ends a frame is
        // the Esc key, not the start of a sequence.
        if self.seq == Seq::Esc && !self.pasting {
            self.seq = Seq::Ground;
            keys.push(Key::Escape);
        }
        keys
    }

    fn pasted_or(&self, key: Key) -> Key {
        if self.pasting {
            Key::Text
        } else {
            key
        }
    }

    fn byte(&mut self, b: u8) -> Option<Key> {
        match self.seq {
            Seq::Ground => self.ground(b),
            Seq::Esc => {
                self.seq = match b {
                    b'[' => Seq::Csi {
                        param: 0,
                        plain: true,
                    },
                    b'O' => Seq::Ss3,
                    b']' | b'P' | b'_' | b'^' | b'X' => Seq::Text { esc: false },
                    _ => Seq::Ground,
                };
                match self.seq {
                    Seq::Ground if self.pasting => Some(Key::Text),
                    Seq::Ground => Some(Key::Other),
                    _ => None,
                }
            }
            Seq::Csi { param, plain } => match b {
                b'0'..=b'9' => {
                    self.seq = Seq::Csi {
                        param: param.saturating_mul(10).saturating_add(u32::from(b - b'0')),
                        plain,
                    };
                    None
                }
                0x20..=0x3f => {
                    self.seq = Seq::Csi {
                        param,
                        plain: false,
                    };
                    None
                }
                0x40..=0x7e => {
                    self.seq = Seq::Ground;
                    self.csi(b, param, plain)
                }
                _ => {
                    self.seq = Seq::Ground;
                    self.ground(b)
                }
            },
            Seq::Ss3 => {
                self.seq = Seq::Ground;
                Some(self.pasted_or(Key::Other))
            }
            Seq::Text { esc } => {
                self.seq = match (esc, b) {
                    (_, 0x07) | (true, b'\\') => Seq::Ground,
                    (_, 0x1b) => Seq::Text { esc: true },
                    _ => Seq::Text { esc: false },
                };
                (self.seq == Seq::Ground).then(|| self.pasted_or(Key::Other))
            }
            Seq::MouseBytes(left) => {
                if !is_continuation(b) {
                    self.seq = match left {
                        1 => Seq::Ground,
                        n => Seq::MouseBytes(n - 1),
                    };
                }
                (self.seq == Seq::Ground).then_some(Key::Other)
            }
        }
    }

    fn csi(&mut self, end: u8, param: u32, plain: bool) -> Option<Key> {
        match (end, param, plain) {
            (b'~', PASTE_START, true) => {
                self.pasting = true;
                None
            }
            (b'~', PASTE_END, true) => {
                self.pasting = false;
                None
            }
            // An X10 mouse report: ESC [ M and three characters for the button and the place.
            (b'M', 0, true) if !self.pasting => {
                self.seq = Seq::MouseBytes(3);
                None
            }
            _ => Some(self.pasted_or(Key::Other)),
        }
    }

    fn ground(&mut self, b: u8) -> Option<Key> {
        if b == 0x1b {
            self.seq = Seq::Esc;
            return None;
        }
        if is_continuation(b) {
            return None;
        }
        if self.pasting {
            return Some(Key::Text);
        }
        Some(match b {
            b'\r' => Key::Enter,
            0x7f | 0x08 => Key::Erase,
            0x03 => Key::Interrupt,
            0x15 => Key::ClearLine,
            0x00..=0x1f => Key::Other,
            _ => Key::Text,
        })
    }
}

fn is_continuation(b: u8) -> bool {
    (0x80..=0xbf).contains(&b)
}

pub fn text_keys(text: &str, enter: bool) -> impl Iterator<Item = Key> {
    std::iter::repeat_n(Key::Text, text.chars().count()).chain(enter.then_some(Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(frames: &[&str]) -> Vec<Key> {
        let mut reader = Reader::default();
        frames
            .iter()
            .flat_map(|f| reader.keys(f.as_bytes()))
            .collect()
    }

    fn sends(frames: &[&str]) -> bool {
        sends_asking(frames, false)
    }

    fn sends_asking(frames: &[&str], asking: bool) -> bool {
        let drafts = Drafts::default();
        let mut reader = Reader::default();
        let mut sent = false;
        for f in frames {
            sent |= drafts.sent("hp", "hp-app", Some(9), reader.keys(f.as_bytes()), asking);
        }
        sent
    }

    const OPENING: [&str; 4] = [
        "\x1b[?1;2c",
        "\x1b[>0;276;0c",
        "\x1b]10;rgb:1f1f/2323/2828\x1b\\",
        "\x1b]11;rgb:ffff/ffff/ffff\x1b\\",
    ];

    #[test]
    fn what_a_terminal_answers_by_itself_on_opening_is_no_message() {
        assert_eq!(read(&OPENING), vec![Key::Other; 4]);
        let mut frames = OPENING.to_vec();
        frames.push("\r");
        assert!(!sends(&frames));
    }

    #[test]
    fn focus_and_mouse_reports_are_no_message() {
        let frames = [
            "\x1b[I",
            "\x1b[O",
            "\x1b[<0;12;5M",
            "\x1b[<0;12;5m",
            "\x1b[M #!",
            "\r",
        ];
        assert_eq!(read(&frames[..5]), vec![Key::Other; 5]);
        assert!(!sends(&frames));
    }

    #[test]
    fn keys_that_act_alone_are_no_message() {
        for key in ["\x03", "\x1b", "\x1b[A", "\x1bOB", "\t", "\x1b\r", "\x04"] {
            assert!(!sends(&[key, "\r"]), "{key:?} then Enter");
        }
        assert_eq!(read(&["\x03"]), vec![Key::Interrupt]);
        assert_eq!(read(&["\x1b"]), vec![Key::Escape]);
    }

    #[test]
    fn enter_with_nothing_typed_is_no_message() {
        assert!(!sends(&["\r"]));
        assert!(!sends(&["\r", "\r"]));
    }

    #[test]
    fn text_without_enter_is_no_message() {
        assert!(!sends(&["f", "i", "x", " it"]));
    }

    #[test]
    fn typed_text_sent_with_enter_is_a_message() {
        assert!(sends(&["f", "i", "x", "\r"]));
        assert!(sends(&["fix it\r"]));
        assert!(sends(&["héllo", "\r"]));
    }

    #[test]
    fn pasted_text_sent_with_enter_is_a_message() {
        assert!(sends(&["\x1b[200~fix\nthe\x1b[Atest\x1b[201~", "\r"]));
        assert!(
            !sends(&["\x1b[200~fix it\r\x1b[201~"]),
            "a pasted line break sends nothing"
        );
        assert!(
            sends(&["\x1b[20", "0~fix", " it\x1b[2", "01~", "\r"]),
            "split over frames"
        );
    }

    #[test]
    fn text_erased_or_cleared_before_enter_is_no_message() {
        assert!(!sends(&["a", "b", "\x7f", "\x7f", "\r"]));
        assert!(sends(&["a", "b", "\x7f", "\r"]));
        assert!(!sends(&["fix it", "\x03", "\r"]));
        assert!(!sends(&["fix it", "\x15", "\r"]));
    }

    #[test]
    fn answering_a_prompt_is_no_message() {
        assert!(!sends_asking(&["1"], true));
        assert!(!sends_asking(&["y", "\r"], true));
        assert!(
            !sends_asking(&["\x1b[B", "\r"], true),
            "an option picked with the arrows"
        );
        assert!(sends_asking(&["3", "use the other test\r"], true));
    }

    #[test]
    fn a_draft_is_kept_across_senders_and_per_session() {
        let drafts = Drafts::default();
        let agent = Some(9);
        assert!(!drafts.sent("hp", "hp-app", agent, text_keys("notes", false), false));
        assert!(!drafts.sent("hp", "hp-other", agent, [Key::Enter], false));
        assert!(drafts.sent("hp", "hp-app", agent, [Key::Enter], false));
        assert!(!drafts.sent("hp", "hp-app", agent, [Key::Enter], false));
        assert!(drafts.sent("hp", "hp-app", agent, text_keys("go", true), false));
        assert!(drafts.sessions.lock().unwrap().is_empty());
    }

    #[test]
    fn a_new_session_under_the_same_name_starts_with_nothing_typed() {
        let drafts = Drafts::default();
        assert!(!drafts.sent("hp", "hp-app", Some(9), text_keys("notes", false), false));
        assert!(!drafts.sent("hp", "hp-app", Some(31), [Key::Enter], false));
        assert!(
            !drafts.sent("hp", "hp-app", Some(9), [Key::Enter], false),
            "the old text is gone"
        );
        assert!(!drafts.sent("hp", "hp-app", Some(9), text_keys("notes", false), false));
        assert!(
            !drafts.sent("hp", "hp-app", None, [Key::Enter], false),
            "a session not seen"
        );
    }
}
