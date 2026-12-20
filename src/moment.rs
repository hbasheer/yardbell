// Whether an agent can take a message that no person sends. What Yardbell types on its own must
// never land on top of a person's words, in a question, or in a shell the agent left behind, so
// one look reads all of that at the same moment, and the send checks it again as it types.

use crate::detect::{self, Input, ScreenState};
use crate::dispatch::parse_result;
use crate::shell::quote;
use crate::turns::{self, Turn};

// No screen holds this byte, and in a turn's JSON it is written as an escape.
const PART: char = '\x1e';
const HANDS_OFF_SECONDS: i64 = 30;
const MOVED: &str = "moved";

#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    Working,
    Idle,
    Hands,
    Away,
    Asks,
    Stopped,
    Typed,
    Unseen,
    TurnUnknown,
    Running(Vec<String>),
}

impl Hold {
    // What can keep a message back for long, said after "Yardbell has not sent this yet:".
    pub fn why(&self) -> Option<String> {
        let why = match self {
            Hold::Working | Hold::Idle | Hold::Hands => return None,
            Hold::Away => "another program is open in its terminal",
            Hold::Asks => "the session asks you something",
            Hold::Stopped => "the session stopped on an error",
            Hold::Typed => "its input box holds text that was not sent",
            Hold::Unseen => "Yardbell cannot see its input box",
            Hold::TurnUnknown => "Yardbell cannot tell if its turn has ended",
            Hold::Running(on) => {
                let on = on.first().map_or("a command", String::as_str);
                return Some(format!("the session waits for {on}"));
            }
        };
        Some(why.into())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub screen: String,
    pid: u32,
    now: i64,
    // When a person last pressed a key in a terminal that shows the session.
    key: String,
    front: bool,
    title: String,
    turn: Option<Turn>,
    letters: String,
    seen: String,
}

fn target(name: &str) -> String {
    quote(&format!("={name}:"))
}

fn last_key(name: &str) -> String {
    format!(
        "tmux list-clients -t {} -F '#{{client_activity}}' 2>/dev/null | sort -n | tail -n 1",
        quote(&format!("={name}"))
    )
}

// Printed by the same shell words both times, so the two sums are equal when the screens are.
fn sum_of_screen(name: &str) -> String {
    format!(
        "s=$(tmux capture-pane -p -e -t {}) || exit 1; c=$(printf '%s' \"$s\" | cksum)",
        target(name)
    )
}

// The screen of an agent at work changes every second, but its letters seldom do.
fn letters_of_screen(name: &str) -> String {
    format!(
        "l=$(tmux capture-pane -p -t {} | LC_ALL=C tr -cd 'A-Za-z' | cksum)",
        target(name)
    )
}

// The letters are read before the screen, so what came between the two shows on the screen.
pub fn look_command(name: &str, pid: u32) -> String {
    let at = target(name);
    let key = last_key(name);
    format!(
        "{}; {}; date +%s; printf '\\036'; {key}; printf '\\036'; \
         ps -o stat= -p {pid} 2>/dev/null; printf '\\036'; \
         ps -o tty= -p {pid} 2>/dev/null; printf '\\036'; \
         tmux display -p -t {at} '#{{pane_tty}}'; printf '\\036'; \
         tmux -u display -p -t {at} '#{{pane_title}}'; printf '\\036'; \
         {}; printf '\\036%s\\036%s\\036%s' \"$l\" \"$c\" \"$s\"",
        letters_of_screen(name),
        sum_of_screen(name),
        turns::read_command(name),
    )
}

pub fn parse(pid: u32, out: &str) -> Option<Look> {
    let parts: Vec<&str> = out.split(PART).collect();
    let [now, key, stat, tty, pane, title, turn, letters, seen, screen] = parts.as_slice() else {
        return None;
    };
    let (stat, tty, pane) = (stat.trim(), tty.trim(), pane.trim());
    let own_terminal = !tty.is_empty() && (pane == tty || pane.strip_prefix("/dev/") == Some(tty));
    Some(Look {
        screen: screen.to_string(),
        pid,
        now: now.trim().parse().ok()?,
        key: key.trim().to_string(),
        front: own_terminal && stat.contains('+') && !stat.starts_with(['T', 't', 'Z']),
        title: title.trim().to_string(),
        turn: turns::parse(turn),
        letters: letters.trim().to_string(),
        seen: seen.trim().to_string(),
    })
}

pub fn asks(said: &str) -> bool {
    let said = parse_result(said).map_or_else(|| said.to_string(), |result| result.summary);
    said.lines()
        .rev()
        .map(|line| line.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '?'))
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.ends_with('?'))
}

impl Look {
    // What the agent said last, or else all that its screen shows.
    pub fn last_words(&self) -> String {
        match &self.turn {
            Some(turn) if !turn.text.trim().is_empty() => turn.text.clone(),
            _ => self.plain(),
        }
    }

    pub fn plain(&self) -> String {
        detect::plain(&self.screen)
    }

    fn doing(&self, agent: &str) -> Result<ScreenState, Hold> {
        if !self.front {
            return Err(Hold::Away);
        }
        let key: Option<i64> = self.key.parse().ok();
        if key.is_some_and(|at| self.now - at < HANDS_OFF_SECONDS) {
            return Err(Hold::Hands);
        }
        match detect::detect(agent, &self.plain(), &self.title) {
            Some(ScreenState::Blocked) => Err(Hold::Asks),
            Some(state) => Ok(state),
            None => Err(Hold::Unseen),
        }
    }

    fn empty_box(&self, agent: &str) -> Result<(), Hold> {
        if detect::stopped(agent, &self.plain()).is_some() {
            return Err(Hold::Stopped);
        }
        match detect::input(agent, &self.screen) {
            Input::Empty => Ok(()),
            Input::Typed => Err(Hold::Typed),
            Input::Unseen => Err(Hold::Unseen),
        }
    }

    pub fn is_asking(&self, agent: &str) -> bool {
        let state = detect::detect(agent, &self.plain(), &self.title);
        self.front && state == Some(ScreenState::Blocked)
    }

    // Its turn has ended and it waits for the next message, from anyone.
    pub fn takes_a_task(&self, agent: &str) -> Result<(), Hold> {
        self.takes_what_was_asked(agent)?;
        let turn = self.turn.as_ref().ok_or(Hold::TurnUnknown)?;
        if asks(&turn.text) {
            return Err(Hold::Asks);
        }
        Ok(())
    }

    // The same for a message that a person asked for, who can see how the session ended its turn.
    pub fn takes_what_was_asked(&self, agent: &str) -> Result<(), Hold> {
        if self.doing(agent)? == ScreenState::Working {
            return Err(Hold::Working);
        }
        self.empty_box(agent)?;
        match &self.turn {
            Some(turn) if turn.paused() => Err(Hold::Running(turn.waits_for())),
            _ => Ok(()),
        }
    }

    // It is in the middle of a turn. Claude Code removes its report of the last turn when a new
    // one begins, so a report there means that this turn is over, whatever the screen shows.
    pub fn takes_a_nudge(&self, agent: &str) -> Result<(), Hold> {
        let over = agent != "codex" && self.turn.as_ref().is_some_and(|t| !t.paused());
        if self.doing(agent)? != ScreenState::Working || over {
            return Err(Hold::Idle);
        }
        self.empty_box(agent)
    }
}

// The wait before Enter is longer than for a person's message: this text can hold a long log.
pub fn send_script(name: &str, look: &Look, same_screen: bool) -> String {
    let at = target(name);
    let key = last_key(name);
    let (read, sum, seen) = match same_screen {
        true => (sum_of_screen(name), "$c", &look.seen),
        false => (letters_of_screen(name), "$l", &look.letters),
    };
    format!(
        "{read}; [ \"{sum}\" = {} ] || {{ echo {MOVED}; exit 0; }}; k=$({key}); [ \"$k\" = {} ] || {{ echo {MOVED}; exit 0; }}; \
         case \"$(ps -o stat= -p {} 2>/dev/null)\" in *+*) ;; *) echo {MOVED}; exit 0 ;; esac; \
         {}; sleep 1; tmux send-keys -t {at} Enter </dev/null",
        quote(seen),
        quote(&look.key),
        look.pid,
        crate::sessions::paste_script(name, false),
    )
}

// Keys that pick a choice, without Enter. A person's own keys a moment ago do not hold them back.
pub fn keys_script(name: &str, look: &Look, keys: &str) -> String {
    format!(
        "{}; [ \"$c\" = {} ] || {{ echo {MOVED}; exit 0; }}; tmux send-keys -t {} -l {} </dev/null",
        sum_of_screen(name),
        quote(&look.seen),
        target(name),
        quote(keys),
    )
}

pub fn was_sent(out: &str) -> bool {
    out.trim() != MOVED
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    const RULE: &str = "────────────────────────────────────────";
    pub const NOW: i64 = 1_800_000_000;

    pub fn idle_screen(inside: &str) -> String {
        format!("● Done. The redirect is fixed.\n\n{RULE}\n❯ {inside}\n{RULE}\n  ? for shortcuts\n")
    }

    pub fn working_screen(inside: &str) -> String {
        format!(
            "● Let me run the tests.\n\n✻ Thinking… (12s · ↓ 1.2k tokens · esc to interrupt)\n\n{RULE}\n❯ {inside}\n{RULE}\n  ⏵⏵ auto mode on · esc to interrupt\n"
        )
    }

    pub fn said(text: &str) -> String {
        json!({
            "hook_event_name": "Stop",
            "last_assistant_message": text,
            "background_tasks": [],
            "session_crons": [],
        })
        .to_string()
    }

    // What the look prints for a Claude Code session, with one part changed.
    pub struct Printed {
        pub key: String,
        pub stat: &'static str,
        pub pane: &'static str,
        pub title: &'static str,
        pub turn: String,
        pub screen: String,
    }

    impl Default for Printed {
        fn default() -> Printed {
            Printed {
                key: String::new(),
                stat: "Ssl+",
                pane: "/dev/pts/3",
                title: "✳ Fix the redirect",
                turn: said("Done. The redirect is fixed."),
                screen: idle_screen(""),
            }
        }
    }

    impl Printed {
        pub fn out(&self) -> String {
            [
                &format!("{NOW}\n"),
                &self.key,
                self.stat,
                "pts/3\n",
                self.pane,
                self.title,
                &self.turn,
                "67 89",
                "123 45",
                &self.screen,
            ]
            .join("\x1e")
        }

        fn look(&self) -> Look {
            parse(7, &self.out()).unwrap()
        }

        fn task(&self) -> Result<(), Hold> {
            self.look().takes_a_task("claude")
        }

        fn nudge(&self) -> Result<(), Hold> {
            self.look().takes_a_nudge("claude")
        }
    }

    fn working() -> Printed {
        Printed {
            turn: String::new(),
            screen: working_screen(""),
            ..Printed::default()
        }
    }

    #[test]
    fn an_idle_session_with_an_empty_box_takes_a_task() {
        assert_eq!(Printed::default().task(), Ok(()));
        let seen_by_a_person = Printed {
            key: (NOW - 31).to_string(),
            ..Printed::default()
        };
        assert_eq!(seen_by_a_person.task(), Ok(()), "nobody typed for a while");
    }

    #[test]
    fn a_session_in_a_turn_takes_a_nudge_and_no_task() {
        assert_eq!(working().nudge(), Ok(()));
        assert_eq!(working().task(), Err(Hold::Working));
        assert_eq!(Printed::default().nudge(), Err(Hold::Idle));
        let over = Printed {
            screen: working_screen(""),
            ..Printed::default()
        };
        assert_eq!(over.nudge(), Err(Hold::Idle), "its turn has ended");
    }

    #[test]
    fn a_title_that_says_working_is_believed() {
        let busy = Printed {
            title: "⠋ Fix the redirect",
            ..Printed::default()
        };
        assert_eq!(busy.task(), Err(Hold::Working));
    }

    #[test]
    fn text_a_person_left_in_the_box_holds_both() {
        let typed = Printed {
            screen: idle_screen("wait, use the other"),
            ..Printed::default()
        };
        assert_eq!(typed.task(), Err(Hold::Typed));
        let typed = Printed {
            screen: working_screen("wait, use the other"),
            ..working()
        };
        assert_eq!(typed.nudge(), Err(Hold::Typed));
    }

    #[test]
    fn a_key_pressed_a_moment_ago_holds_both() {
        for ago in [0, 29] {
            let key = (NOW - ago).to_string();
            let at = |p: Printed| Printed {
                key: key.clone(),
                ..p
            };
            assert_eq!(at(Printed::default()).task(), Err(Hold::Hands));
            assert_eq!(at(working()).nudge(), Err(Hold::Hands));
        }
    }

    #[test]
    fn a_question_holds_both() {
        let asks = format!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel\n{RULE}\n");
        let asked = |p: Printed| Printed {
            screen: asks.clone(),
            ..p
        };
        assert_ne!(asked(Printed::default()).task(), Ok(()));
        assert_ne!(asked(working()).nudge(), Ok(()));
    }

    #[test]
    fn a_last_message_that_ends_with_a_question_holds_a_task() {
        for text in [
            "The test needs a key. Which one should I use?",
            "I can do both.\n\n**Should I push it?**\n",
            "YARDBELL RESULT\nstatus: failed\nsummary: No key. Which one?\nEND RESULT",
        ] {
            let asks = Printed {
                turn: said(text),
                ..Printed::default()
            };
            assert_eq!(asks.task(), Err(Hold::Asks), "{text}");
        }
        let answered = Printed {
            turn: said("Why did it fail? The key was missing. I added it."),
            ..Printed::default()
        };
        assert_eq!(answered.task(), Ok(()));
    }

    #[test]
    fn something_the_agent_left_running_holds_a_task() {
        let turn = json!({
            "hook_event_name": "Stop",
            "last_assistant_message": "The tests run.",
            "background_tasks": [{ "status": "running", "command": "cargo test" }],
        });
        let waits = Printed {
            turn: turn.to_string(),
            ..Printed::default()
        };
        let hold = waits.task().unwrap_err();
        assert_eq!(hold, Hold::Running(vec!["cargo test".into()]));
        assert_eq!(hold.why().unwrap(), "the session waits for cargo test");
    }

    #[test]
    fn a_turn_nobody_reported_as_ended_holds_a_task() {
        let cut = Printed {
            turn: String::new(),
            ..Printed::default()
        };
        assert_eq!(cut.task(), Err(Hold::TurnUnknown));
    }

    #[test]
    fn a_usage_limit_holds_both() {
        let line = "You've hit your session limit · resets 8:40pm (Africa/Cairo)";
        let stopped = Printed {
            screen: format!(
                "● Working on it.\n  ⎿  {line}\n\n{RULE}\n❯ \n{RULE}\n  ? for shortcuts\n"
            ),
            ..Printed::default()
        };
        assert_eq!(stopped.task(), Err(Hold::Stopped));
    }

    #[test]
    fn text_never_goes_to_a_shell_or_another_pane() {
        for stat in ["", "Ss", "T", "T+", "Tl+", "Z+"] {
            let away = |p: Printed| Printed { stat, ..p };
            assert_eq!(away(Printed::default()).task(), Err(Hold::Away), "{stat}");
            assert_eq!(away(working()).nudge(), Err(Hold::Away), "{stat}");
        }
        let split = Printed {
            pane: "/dev/pts/4",
            ..Printed::default()
        };
        assert_eq!(split.task(), Err(Hold::Away), "another pane has the focus");
    }

    #[test]
    fn a_screen_it_cannot_read_holds_both() {
        for screen in ["", "dev@hp:~$ "] {
            let unseen = |p: Printed| Printed {
                screen: screen.into(),
                ..p
            };
            assert_eq!(unseen(Printed::default()).task(), Err(Hold::Unseen));
            assert_ne!(unseen(working()).nudge(), Ok(()));
        }
        assert_eq!(
            Printed::default().look().takes_a_task("gemini"),
            Err(Hold::Unseen),
            "only agents whose box it can read"
        );
        assert_eq!(parse(7, "no such session"), None);
        assert_eq!(parse(7, ""), None);
    }

    #[test]
    fn codex_keeps_its_old_report_while_it_works() {
        let codex = Printed {
            turn: json!({ "type": "agent-turn-complete", "last-assistant-message": "Done." })
                .to_string(),
            title: "app",
            screen: "• Running the tests (12s • esc to interrupt)\n\n› \x1b[2mAsk Codex to do anything\x1b[0m\n\n  \x1b[2m100% context left\x1b[0m\n".into(),
            ..Printed::default()
        };
        assert_eq!(codex.look().takes_a_nudge("codex"), Ok(()));
        assert_eq!(codex.look().takes_a_task("codex"), Err(Hold::Working));
    }

    struct Tmux {
        dir: tempfile::TempDir,
    }

    impl Drop for Tmux {
        fn drop(&mut self) {
            self.run(&["kill-server"]);
        }
    }

    impl Tmux {
        // A private server, with a program that draws an agent's box and writes down its input.
        fn with_agent() -> Option<(Tmux, u32)> {
            let there = std::process::Command::new("tmux").arg("-V").output();
            there.ok()?;
            let t = Tmux {
                dir: tempfile::tempdir().unwrap(),
            };
            let program = format!(
                "stty -echo -icanon; printf '%s\\n' {}; exec cat > {}",
                quote(&idle_screen("")),
                quote(&t.got_file()),
            );
            let args = ["-f", "/dev/null", "new", "-d", "-s", "hp-app"];
            let size = ["-x", "80", "-y", "20", "sh", "-c", &program];
            assert!(t.run(&[&args[..], &size[..]].concat()).status.success());
            let pid = t.run(&["display", "-p", "-t", "=hp-app:", "#{pane_pid}"]);
            let pid = String::from_utf8(pid.stdout).unwrap().trim().parse();
            std::thread::sleep(std::time::Duration::from_millis(400));
            Some((t, pid.unwrap()))
        }

        fn got_file(&self) -> String {
            self.dir.path().join("got.txt").display().to_string()
        }

        fn got(&self) -> String {
            std::fs::read_to_string(self.got_file()).unwrap_or_default()
        }

        // The pane writes what it was sent a moment after tmux took it.
        fn got_in_time(&self, text: &str) -> String {
            for _ in 0..60 {
                if self.got() == text {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            self.got()
        }

        fn socket(&self) -> String {
            self.dir.path().join("tmux.sock").display().to_string()
        }

        fn run(&self, args: &[&str]) -> std::process::Output {
            std::process::Command::new("tmux")
                .args(["-S", &self.socket()])
                .args(args)
                .env_remove("TMUX")
                .env_remove("TMUX_PANE")
                .output()
                .unwrap()
        }

        fn sh(&self, script: &str, input: &str) -> String {
            use std::io::Write;
            let mut child = std::process::Command::new("sh")
                .args([
                    "-c",
                    &script.replace("tmux ", &format!("tmux -S {} ", self.socket())),
                ])
                .env_remove("TMUX")
                .env_remove("TMUX_PANE")
                .env("HOME", self.dir.path())
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{script}");
            String::from_utf8(out.stdout).unwrap()
        }

        fn draw(&self, screen: &str) {
            let tty = self.run(&["display", "-p", "-t", "=hp-app:", "#{pane_tty}"]);
            let tty = String::from_utf8(tty.stdout).unwrap();
            std::fs::write(tty.trim(), format!("\x1b[H\x1b[2J{screen}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
        }

        fn look(&self, pid: u32) -> Look {
            let turns = self.dir.path().join(".cache/yardbell/turns");
            std::fs::create_dir_all(&turns).unwrap();
            std::fs::write(turns.join("hp-app.json"), said("Done.")).unwrap();
            parse(pid, &self.sh(&look_command("hp-app", pid), "")).unwrap()
        }
    }

    #[test]
    fn a_real_pane_takes_the_text_only_while_it_stays_as_it_was_seen() {
        let Some((t, pid)) = Tmux::with_agent() else {
            return;
        };
        let look = t.look(pid);
        assert_eq!(look.takes_a_task("claude"), Ok(()), "{look:?}");

        t.run(&["send-keys", "-t", "=hp-app:", "x"]);
        let sends = send_script("hp-app", &look, true);
        assert!(was_sent(&t.sh(&sends, "fix the tests\nand push")));
        let sent = "xfix the tests\nand push\n";
        assert_eq!(t.got_in_time(sent), sent, "and Enter sends it");
    }

    #[test]
    fn the_regular_check_and_a_look_see_the_same_screen() {
        let Some((t, pid)) = Tmux::with_agent() else {
            return;
        };
        t.draw("\x1b[2m✻ Thinking… (12s)\x1b[0m\n\n\x1b[1m❯\x1b[0m \n  é 日本 → ok\n");
        let regular = t.sh("LC_ALL=C tmux capture-pane -p -t hp-app", "");
        assert!(regular.contains("日本"), "{regular}");
        assert_eq!(
            crate::snapshot::still(&regular),
            crate::snapshot::still(&t.look(pid).plain())
        );
    }

    #[test]
    fn a_nudge_goes_past_a_timer_but_not_onto_other_words() {
        let Some((t, pid)) = Tmux::with_agent() else {
            return;
        };
        let working = working_screen("");
        t.draw(&working);
        let look = t.look(pid);
        t.draw(&working.replace("✻ Thinking… (12s", "· Thinking… (13s"));
        let sends = send_script("hp-app", &look, false);
        assert!(was_sent(&t.sh(&sends, "go on")), "only its timer went on");
        assert_eq!(t.got_in_time("go on\n"), "go on\n");

        t.draw("Do you want to run this?\n❯ 1. Yes\n  2. No\n");
        assert!(!was_sent(&t.sh(&sends, "go on")), "it asks now");
        assert_eq!(t.got(), "go on\n", "nothing more reached it");
    }

    #[test]
    fn a_choice_is_typed_only_on_the_screen_that_was_read() {
        let Some((t, pid)) = Tmux::with_agent() else {
            return;
        };
        let asks = "Do you want to run this?\n❯ 1. Yes\n  2. No\n";
        t.draw(asks);
        let types = keys_script("hp-app", &t.look(pid), "1");
        assert!(was_sent(&t.sh(&types, "")));
        assert_eq!(t.got_in_time("1"), "1", "without Enter");
        t.draw(&asks.replace("run", "delete"));
        assert!(!was_sent(&t.sh(&types, "")));
        assert_eq!(t.got(), "1", "nothing more reached it");
    }

    #[test]
    fn a_pane_that_changed_since_the_look_gets_nothing() {
        let Some((t, pid)) = Tmux::with_agent() else {
            return;
        };
        let look = t.look(pid);
        t.run(&["resize-window", "-t", "=hp-app:", "-x", "30"]);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let out = t.sh(&send_script("hp-app", &look, true), "fix the tests");
        assert!(!was_sent(&out));
        assert_eq!(t.got(), "", "nothing reached the program");

        let gone = Look {
            pid: 1,
            ..t.look(pid)
        };
        let out = t.sh(&send_script("hp-app", &gone, true), "fix the tests");
        assert!(!was_sent(&out), "the agent no longer reads its terminal");
        let pressed = Look {
            key: "17".into(),
            ..t.look(pid)
        };
        let out = t.sh(&send_script("hp-app", &pressed, false), "fix the tests");
        assert!(!was_sent(&out), "someone pressed a key since");
        assert_eq!(t.got(), "");
    }
}
