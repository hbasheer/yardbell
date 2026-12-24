use std::collections::HashMap;
use std::sync::Mutex;

// A session leaves the AI only when the person sends it a message: text typed or pasted, then
// Enter. A terminal answers the program's queries by itself the moment it opens, and keys such as
// Ctrl+C, Esc, the arrows or a prompt's answer act without a message, so none of them count.
// Where a message and an answer cannot be told apart, the session stays with the AI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Text { answer: bool },
    Paste { chars: usize, answer: bool },
    Erase,
    Cut,
    Interrupt,
    Escape,
    Enter,
    Answer,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Typed {
    chars: usize,
    answer: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Draft {
    agent: Option<u32>,
    typed: Vec<Typed>,
}

impl Draft {
    // A prompt Yardbell has not seen yet takes a digit, y, n or a alone, so text of only those
    // keys, or of one character, may have been answers and is no message.
    fn is_message(&self) -> bool {
        let chars: usize = self.typed.iter().map(|t| t.chars).sum();
        chars >= 2 && self.typed.iter().any(|t| !t.answer)
    }

    fn sends(&mut self, key: Key) -> bool {
        match key {
            Key::Text { answer } => self.typed.push(Typed { chars: 1, answer }),
            Key::Paste { chars, answer } => self.typed.push(Typed { chars, answer }),
            Key::Erase => {
                self.typed.pop();
            }
            // Each of these may take away any part of what was typed, and an answer means a
            // prompt stood in front of it.
            Key::Cut | Key::Interrupt | Key::Escape | Key::Answer => self.typed.clear(),
            Key::Enter => {
                let sent = self.is_message();
                self.typed.clear();
                return sent;
            }
            Key::Other => {}
        }
        false
    }
}

// What has been typed into each session and not sent yet, from every terminal and message box,
// so text pasted from one and sent from another still counts. It belongs to the agent that was
// running then: a new session under the same name starts with nothing typed.
#[derive(Default)]
pub struct Drafts {
    sessions: Mutex<HashMap<(String, String), Draft>>,
}

impl Drafts {
    // At a prompt any key may be its answer, a line typed after Tab too, so nothing counts there.
    // Text typed before the session was first seen belongs to the agent seen next.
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
        let earlier = all.remove(&id);
        if asking {
            return false;
        }
        let mut draft = earlier
            .filter(|d| d.agent.is_none() || d.agent == agent)
            .unwrap_or_default();
        draft.agent = agent;
        let mut sent = false;
        for key in keys {
            sent |= draft.sends(key);
        }
        if !draft.typed.is_empty() {
            all.insert(id, draft);
        }
        sent
    }

    pub fn forget(&self, machine: &str, session: &str) {
        let id = (machine.to_string(), session.to_string());
        self.sessions.lock().expect("drafts lock").remove(&id);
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

#[derive(Debug, Clone, Copy)]
struct Pasted {
    chars: usize,
    answer: bool,
}

// Reads the bytes a terminal sends. A paste may come over several frames.
#[derive(Debug, Default)]
pub struct Reader {
    seq: Seq,
    paste: Option<Pasted>,
}

const PASTE_START: u32 = 200;
const PASTE_END: u32 = 201;
const DELETE: u32 = 3;

fn answer_key(b: u8) -> bool {
    b.is_ascii_digit() || matches!(b, b'y' | b'Y' | b'n' | b'N' | b'a' | b'A')
}

impl Reader {
    pub fn keys(&mut self, bytes: &[u8]) -> Vec<Key> {
        let mut keys = Vec::new();
        for &b in bytes {
            if let Some(key) = self.byte(b) {
                keys.push(key);
            }
        }
        // xterm.js sends each key's whole sequence in one frame, so a sequence still open when a
        // frame ends was a key of its own: Esc, or Alt with [, ], P and the like.
        if self.paste.is_none() && self.seq != Seq::Ground {
            keys.push(match self.seq {
                Seq::Esc => Key::Escape,
                _ => Key::Other,
            });
            self.seq = Seq::Ground;
        }
        keys
    }

    // Inside a paste every key is part of the pasted text.
    fn key(&mut self, key: Key) -> Option<Key> {
        match &mut self.paste {
            Some(p) => {
                p.chars += 1;
                p.answer &= key == Key::Text { answer: true };
                None
            }
            None => Some(key),
        }
    }

    fn byte(&mut self, b: u8) -> Option<Key> {
        match self.seq {
            Seq::Ground => self.ground(b),
            Seq::Esc if b == 0x1b => self.key(Key::Escape),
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
                if self.seq != Seq::Ground {
                    return None;
                }
                self.key(match b {
                    0x7f | 0x08 | b'd' => Key::Cut,
                    _ => Key::Other,
                })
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
                self.key(Key::Other)
            }
            Seq::Text { esc } => {
                self.seq = match (esc, b) {
                    (_, 0x07) | (true, b'\\') => Seq::Ground,
                    (_, 0x1b) => Seq::Text { esc: true },
                    _ => Seq::Text { esc: false },
                };
                match self.seq {
                    Seq::Ground => self.key(Key::Other),
                    _ => None,
                }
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
            (b'~', PASTE_START, true) if self.paste.is_none() => {
                self.paste = Some(Pasted {
                    chars: 0,
                    answer: true,
                });
                None
            }
            (b'~', PASTE_END, true) => {
                self.paste
                    .take()
                    .filter(|p| p.chars > 0)
                    .map(|p| Key::Paste {
                        chars: p.chars,
                        answer: p.answer,
                    })
            }
            // An X10 mouse report: ESC [ M and three characters for the button and the place.
            (b'M', 0, true) if self.paste.is_none() => {
                self.seq = Seq::MouseBytes(3);
                None
            }
            (b'~', DELETE, true) => self.key(Key::Cut),
            _ => self.key(Key::Other),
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
        if self.paste.is_some() {
            return self.key(Key::Text {
                answer: answer_key(b),
            });
        }
        Some(match b {
            b'\r' => Key::Enter,
            0x7f | 0x08 => Key::Erase,
            0x03 => Key::Interrupt,
            // Claude Code clears its input on Ctrl+L, Ctrl+S and Ctrl+_, and Ctrl+G hands it to an
            // editor, so what was typed may be gone.
            0x04 | 0x07 | 0x0b | 0x0c | 0x13 | 0x15 | 0x17 | 0x1f => Key::Cut,
            0x00..=0x1f => Key::Other,
            _ => Key::Text {
                answer: answer_key(b),
            },
        })
    }
}

fn is_continuation(b: u8) -> bool {
    (0x80..=0xbf).contains(&b)
}

pub fn text_keys(text: &str, enter: bool) -> impl Iterator<Item = Key> {
    let pasted = Key::Paste {
        chars: text.chars().count(),
        answer: text.bytes().all(answer_key),
    };
    std::iter::once(pasted).chain(enter.then_some(Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: Key = Key::Text { answer: false };

    fn read(frames: &[&str]) -> Vec<Key> {
        let mut reader = Reader::default();
        frames
            .iter()
            .flat_map(|f| reader.keys(f.as_bytes()))
            .collect()
    }

    // The way xterm.js sends typing: each key in a frame of its own.
    fn keyed(text: &str) -> Vec<String> {
        text.chars().map(String::from).collect()
    }

    fn frames(parts: &[&[&str]]) -> Vec<String> {
        parts
            .iter()
            .flat_map(|p| p.iter().map(|s| s.to_string()))
            .collect()
    }

    fn sends(frames: &[String]) -> bool {
        sends_at(frames, |_| false)
    }

    fn sends_at(frames: &[String], asking: impl Fn(usize) -> bool) -> bool {
        let drafts = Drafts::default();
        let mut reader = Reader::default();
        let mut sent = false;
        for (i, f) in frames.iter().enumerate() {
            sent |= drafts.sent(
                "hp",
                "hp-app",
                Some(9),
                reader.keys(f.as_bytes()),
                asking(i),
            );
        }
        sent
    }

    fn then_enter(mut frames: Vec<String>) -> Vec<String> {
        frames.push("\r".into());
        frames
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
        assert!(!sends(&then_enter(frames(&[&OPENING]))));
    }

    #[test]
    fn focus_and_mouse_reports_are_no_message() {
        let reports = [
            "\x1b[I",
            "\x1b[O",
            "\x1b[<0;12;5M",
            "\x1b[<0;12;5m",
            "\x1b[M #!",
        ];
        assert_eq!(read(&reports), vec![Key::Other; 5]);
        assert!(!sends(&then_enter(frames(&[&reports]))));
    }

    #[test]
    fn keys_that_act_alone_are_no_message() {
        for key in ["\x03", "\x1b", "\x1b[A", "\x1bOB", "\t", "\x1b\r", "\x04"] {
            assert!(!sends(&then_enter(frames(&[&[key]]))), "{key:?} then Enter");
        }
        assert_eq!(read(&["\x03"]), vec![Key::Interrupt]);
        assert_eq!(read(&["\x1b"]), vec![Key::Escape]);
    }

    #[test]
    fn enter_with_nothing_typed_is_no_message() {
        assert!(!sends(&frames(&[&["\r"]])));
        assert!(!sends(&frames(&[&["\r", "\r"]])));
    }

    #[test]
    fn text_without_enter_is_no_message() {
        assert!(!sends(&keyed("fix it")));
    }

    #[test]
    fn typed_text_sent_with_enter_is_a_message() {
        assert!(sends(&then_enter(keyed("fix it"))));
        assert!(sends(&then_enter(keyed("héllo"))));
        assert!(sends(&then_enter(keyed("ok"))));
    }

    #[test]
    fn what_a_prompt_could_take_as_its_answer_is_no_message() {
        for text in ["1", "y", "k", "12", "yn", "3a"] {
            assert!(!sends(&then_enter(keyed(text))), "{text:?} then Enter");
        }
        assert!(sends(&then_enter(keyed("no"))));
        assert!(sends(&then_enter(keyed("1 more"))));
    }

    #[test]
    fn pasted_text_sent_with_enter_is_a_message() {
        let paste = "\x1b[200~fix\nthe\x1b[Atest\x1b[201~";
        assert_eq!(
            read(&[paste]),
            vec![Key::Paste {
                chars: 12,
                answer: false
            }]
        );
        assert!(sends(&then_enter(frames(&[&[paste]]))));
        assert!(
            !sends(&frames(&[&["\x1b[200~fix it\r\x1b[201~"]])),
            "a pasted line break sends nothing"
        );
        assert!(
            sends(&frames(&[&["\x1b[200~fix", " it\x1b", "[201~", "\r"]])),
            "a paste over several frames"
        );
        assert!(!sends(&frames(&[&["\x1b[200~123\x1b[201~", "\r"]])));
    }

    #[test]
    fn text_erased_before_enter_is_no_message() {
        let erase = |n: usize| vec!["\x7f".to_string(); n];
        assert!(!sends(&then_enter([keyed("ab"), erase(2)].concat())));
        assert!(sends(&then_enter([keyed("abc"), erase(1)].concat())));
        assert!(
            !sends(&frames(&[&[
                "\x1b[200~fix the login test\x1b[201~",
                "\x7f",
                "\r"
            ]])),
            "one Backspace takes away a whole paste"
        );
    }

    #[test]
    fn keys_that_may_delete_any_part_of_the_text_leave_no_message() {
        let cuts: [(&str, &[&str]); 13] = [
            ("Ctrl+C", &["\x03"]),
            ("Ctrl+L", &["\x0c"]),
            ("Ctrl+S", &["\x13"]),
            ("Ctrl+_", &["\x1f"]),
            ("Ctrl+G", &["\x07"]),
            ("Ctrl+U", &["\x15"]),
            ("Ctrl+W", &["\x17"]),
            ("Ctrl+K", &["\x1b[H", "\x0b"]),
            ("Ctrl+D", &["\x1b[H", "\x04"]),
            ("Alt+Backspace", &["\x1b\x7f"]),
            ("Alt+D", &["\x1b[H", "\x1bd"]),
            ("Left, Delete", &["\x1b[D", "\x1b[3~"]),
            ("Esc Esc", &["\x1b", "\x1b"]),
        ];
        for (what, cut) in cuts {
            let typed = keyed("fix it");
            assert!(
                !sends(&then_enter([typed, frames(&[cut])].concat())),
                "{what}"
            );
        }
        let after = [keyed("fix teh"), frames(&[&["\x17"]]), keyed("the")].concat();
        assert!(sends(&then_enter(after)), "text typed after the cut counts");
    }

    #[test]
    fn alt_with_a_sequence_letter_is_a_key_and_what_follows_counts() {
        for intro in [
            "\x1b]", "\x1bP", "\x1b_", "\x1b^", "\x1bX", "\x1b[", "\x1bO",
        ] {
            assert_eq!(read(&[intro]), vec![Key::Other], "{intro:?}");
            let message = [frames(&[&[intro]]), keyed("go on")].concat();
            assert!(sends(&then_enter(message)), "{intro:?} then a message");
        }
    }

    #[test]
    fn a_second_esc_starts_a_sequence_of_its_own() {
        assert_eq!(read(&["\x1b\x1b[Z"]), vec![Key::Escape, Key::Other]);
        assert_eq!(read(&["\x1b\x1b"]), vec![Key::Escape, Key::Escape]);
        assert!(!sends(&frames(&[&["\x1b\x1b[Z", "\r"]])));
        let message = [frames(&[&["\x1b\x1b[Z"]]), keyed("go on")].concat();
        assert!(sends(&then_enter(message)));
    }

    #[test]
    fn nothing_counts_at_a_prompt() {
        let at_prompt = |_| true;
        assert!(!sends_at(&then_enter(keyed("y")), at_prompt));
        assert!(!sends_at(&frames(&[&["\x1b[B", "\r"]]), at_prompt));
        let amend = then_enter([frames(&[&["\t"]]), keyed("use the other test")].concat());
        assert!(!sends_at(&amend, at_prompt), "a line typed after Tab");
    }

    #[test]
    fn text_typed_before_a_prompt_is_gone_once_it_shows() {
        let note = then_enter(keyed("note"));
        assert!(!sends_at(&note, |i| i == 4), "Enter on the prompt's option");
        let digit = vec!["1".to_string(), "\r".to_string(), "\r".to_string()];
        assert!(
            !sends_at(&digit, |i| i == 1),
            "a digit just before the poll saw the prompt"
        );
        assert!(
            sends_at(&then_enter(keyed("go on")), |i| i == 0),
            "what is typed once it asks no more"
        );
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
            "a session no longer seen"
        );
    }

    #[test]
    fn text_typed_before_a_session_is_first_seen_belongs_to_it() {
        let drafts = Drafts::default();
        for key in keyed("fix it") {
            let keys = Reader::default().keys(key.as_bytes());
            assert!(!drafts.sent("hp", "hp-app", None, keys, false));
        }
        assert!(drafts.sent("hp", "hp-app", Some(9), [Key::Enter], false));
    }

    #[test]
    fn an_answer_from_the_phone_sets_aside_what_was_typed() {
        let drafts = Drafts::default();
        assert!(!drafts.sent("hp", "hp-app", Some(9), [TEXT, TEXT, TEXT], false));
        assert!(!drafts.sent("hp", "hp-app", Some(9), [Key::Answer], false));
        assert!(!drafts.sent("hp", "hp-app", Some(9), [Key::Enter], false));
    }
}
