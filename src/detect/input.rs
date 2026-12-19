// Yardbell's own, like prompt.rs: whether someone left text in an agent's input box, read from a
// screen captured with its styles. An empty box can show a faint hint, and only its style tells
// that hint from words a person typed.

use super::prompt::{agent_of, Agent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Empty,
    Typed,
    Unseen,
}

#[derive(Debug, Clone, Copy, Default)]
struct Style {
    faint: bool,
    inverse: bool,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    c: char,
    style: Style,
}

impl Style {
    fn set(&mut self, codes: &str) {
        let codes: Vec<&str> = codes.split(';').collect();
        let mut at = 0;
        while at < codes.len() {
            match codes[at] {
                "" | "0" => *self = Style::default(),
                "2" => self.faint = true,
                "7" => self.inverse = true,
                "22" => self.faint = false,
                "27" => self.inverse = false,
                // A color's own numbers follow it, and a 2 or 7 among them is not a style.
                "38" | "48" | "58" => {
                    at += match codes.get(at + 1) {
                        Some(&"5") => 2,
                        Some(&"2") => 4,
                        _ => 0,
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
}

fn rows(screen: &str) -> Vec<Vec<Cell>> {
    let mut rows = vec![Vec::new()];
    let mut style = Style::default();
    let mut chars = screen.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => rows.push(Vec::new()),
            '\x1b' => match chars.next() {
                Some('[') => {
                    let mut codes = String::new();
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            if c == 'm' {
                                style.set(&codes);
                            }
                            break;
                        }
                        codes.push(c);
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            c if c.is_control() => {}
            c => rows.last_mut().expect("a row").push(Cell { c, style }),
        }
    }
    rows
}

fn text(row: &[Cell]) -> String {
    row.iter().map(|cell| cell.c).collect()
}

pub fn plain(screen: &str) -> String {
    let rows: Vec<String> = rows(screen).iter().map(|row| text(row)).collect();
    rows.join("\n")
}

pub fn knows_input(agent: &str) -> bool {
    agent_of(agent).is_some()
}

pub fn input(agent: &str, screen: &str) -> Input {
    let rows = rows(screen);
    let plain: Vec<String> = rows.iter().map(|row| text(row)).collect();
    let lines: Vec<&str> = plain.iter().map(String::as_str).collect();
    match agent_of(agent) {
        Some(Agent::Claude) => claude(&rows, &lines),
        Some(Agent::Codex) => codex(&rows, &lines),
        None => Input::Unseen,
    }
}

fn claude(rows: &[Vec<Cell>], lines: &[&str]) -> Input {
    let Some(top) = super::prompt_box_top(lines) else {
        return Input::Unseen;
    };
    let body: Vec<Cell> = rows[top + 1..]
        .iter()
        .zip(&lines[top + 1..])
        .take_while(|(_, line)| !super::is_horizontal_rule(line))
        .flat_map(|(row, _)| row.iter().copied())
        .filter(|cell| !cell.c.is_whitespace())
        .collect();
    match body.split_first() {
        Some((mark, rest)) if mark.c == '❯' => match rest {
            [] => Input::Empty,
            rest => hint_or_typed(rest),
        },
        _ => Input::Unseen,
    }
}

// Codex always shows a hint in an empty box, so a bare mark is not a state it has. It draws
// sparkles, which are braille, over the spaces there.
fn codex(rows: &[Vec<Cell>], lines: &[&str]) -> Input {
    let Some(at) = super::current_prompt_index(lines) else {
        return Input::Unseen;
    };
    let body: Vec<Cell> = rows[at..]
        .iter()
        .take_while(|row| row.iter().any(|cell| !cell.c.is_whitespace()))
        .flatten()
        .copied()
        .filter(|cell| !cell.c.is_whitespace() && !('\u{2800}'..='\u{28ff}').contains(&cell.c))
        .collect();
    match &body[1..] {
        [] => Input::Unseen,
        rest => hint_or_typed(rest),
    }
}

// The cursor sits on the first letter of a hint, so that one letter is inverse and not faint.
// A picture or a long paste stands in the box as a name in brackets, whatever its style.
fn hint_or_typed(cells: &[Cell]) -> Input {
    let rest = match cells {
        [first, rest @ ..] if first.style.inverse => rest,
        all => all,
    };
    let words = text(cells);
    let stands_for_more = ["[Pasted", "[Image"].iter().any(|w| words.contains(w));
    if rest.is_empty() || stands_for_more || !rest.iter().all(|cell| cell.style.faint) {
        return Input::Typed;
    }
    Input::Empty
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "\x1b[38;5;246m────────────────────────────────────────\x1b[39m";

    fn claude_box(inside: &str) -> String {
        format!(
            "● Done. The redirect is fixed.\n\n{RULE}\n{inside}\n{RULE}\n  \x1b[2m? for shortcuts\x1b[0m\n"
        )
    }

    fn claude(inside: &str) -> Input {
        input("claude", &claude_box(inside))
    }

    fn codex(composer: &str) -> Input {
        let screen = format!(
            "• Done. The redirect is fixed.\n\n{composer}\n\n  \x1b[2m100% context left\x1b[0m\n"
        );
        input("codex", &screen)
    }

    #[test]
    fn an_empty_box_is_empty_also_with_the_cursor_in_it() {
        assert_eq!(claude("❯ "), Input::Empty);
        assert_eq!(claude("❯\u{a0}\x1b[7m \x1b[27m"), Input::Empty);
        assert_eq!(
            input("claude-code", &claude_box("\x1b[1m❯\x1b[0m ")),
            Input::Empty
        );
    }

    #[test]
    fn the_faint_hint_is_not_text_a_person_typed() {
        assert_eq!(
            claude("❯ \x1b[7mT\x1b[27m\x1b[2mry \"fix lint errors\"\x1b[22m"),
            Input::Empty
        );
        assert_eq!(
            claude("❯ \x1b[7mT\x1b[0;2mry \"fix lint errors\"\x1b[0m"),
            Input::Empty,
            "as tmux 3.4 writes the same styles"
        );
        assert_eq!(claude("❯ \x1b[2mfix the tests\x1b[0m"), Input::Empty);
        for hint in ["Ask Codex to do anything", "Ask\x1b[0m⠂\x1b[2mCodex"] {
            assert_eq!(
                codex(&format!("\x1b[1m›\x1b[0m \x1b[2m{hint}\x1b[0m")),
                Input::Empty,
                "{hint}"
            );
        }
    }

    #[test]
    fn words_a_person_typed_are_text() {
        assert_eq!(claude("❯ wait, use the other"), Input::Typed);
        assert_eq!(
            claude("❯ wait, use the other\x1b[7m \x1b[27m"),
            Input::Typed
        );
        assert_eq!(codex("› wait, use the other"), Input::Typed);
        assert_eq!(
            claude("❯ \n  second line only"),
            Input::Typed,
            "an empty first line"
        );
        assert_eq!(
            claude("❯ \x1b[2mfaint\x1b[0m and not"),
            Input::Typed,
            "a hint is faint to its end"
        );
    }

    #[test]
    fn one_letter_under_the_cursor_is_text() {
        assert_eq!(claude("❯ \x1b[7my\x1b[27m"), Input::Typed);
    }

    #[test]
    fn a_picture_or_a_long_paste_is_text_whatever_its_style() {
        assert_eq!(
            claude("❯ \x1b[2m[Pasted text #1 +20 lines]\x1b[0m"),
            Input::Typed
        );
        assert_eq!(claude("❯ \x1b[2m[Image #1]\x1b[0m"), Input::Typed);
        assert_eq!(
            codex("› \x1b[2m[Pasted Content 2048 chars]\x1b[0m"),
            Input::Typed
        );
    }

    #[test]
    fn a_color_number_is_not_a_style() {
        for color in ["38;5;2", "38;2;2;2;2", "48;5;7", "38:2::2:2:2"] {
            assert_eq!(
                claude(&format!("❯ \x1b[{color}mstop that\x1b[0m")),
                Input::Typed,
                "{color}"
            );
        }
    }

    #[test]
    fn a_style_carries_over_to_the_next_line_until_it_ends() {
        assert_eq!(
            claude("❯ \x1b[2mfix the tests\n  and the docs\x1b[0m"),
            Input::Empty
        );
        assert_eq!(
            claude("❯ \x1b[2mfix the tests\x1b[0m\n  and the docs"),
            Input::Typed
        );
    }

    #[test]
    fn a_screen_without_a_box_it_knows_is_unseen() {
        let question = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n";
        assert_eq!(input("claude", question), Input::Unseen);
        assert_eq!(claude("! ls"), Input::Unseen, "a shell command line");
        assert_eq!(input("claude", "dev@hp:~$ "), Input::Unseen);
        assert_eq!(input("codex", "dev@hp:~$ "), Input::Unseen);
        assert_eq!(codex("› "), Input::Unseen);
        assert_eq!(input("codex", ""), Input::Unseen);
        assert_eq!(input("gemini", &claude_box("❯ ")), Input::Unseen);
    }

    #[test]
    fn links_and_other_codes_leave_only_the_words() {
        let screen = "\x1b]8;;https://x.test/\x1b\\#12\x1b]8;;\x1b\\ is \x1b[1;32mopen\x1b[0m\x1b(B\n\x1b]0;title\x07next";
        assert_eq!(plain(screen), "#12 is openB\nnext");
    }
}
