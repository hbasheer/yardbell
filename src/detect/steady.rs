// Yardbell's own, like prompt.rs: an agent's screen without the parts that move while nothing
// happens, so a tool call that hangs does not hide behind a ticking timer.

use regex::Regex;
use std::sync::OnceLock;

// Spinners turn, the bullet beside a running tool blinks, and timers and token counts go on.
const MOVES: &str = r"(?ix)
    [\x{2800}-\x{28ff}\x{1f311}-\x{1f318}·✢✳✶✻✽∗*●⏺•◦◐◓◑◒⬡⬢]
  | \b\d{1,2}:\d{2}(:\d{2})?\b
  | \b[\d.,]+\s?[km]?\s?tokens?\b
  | \b\d+(\.\d+)?\s?(ms|s|secs?|seconds?|m|mins?|minutes?|h|hours?)\b
";

pub fn steady(screen: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let moves = RE.get_or_init(|| Regex::new(MOVES).expect("a pattern that compiles"));
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let lines = moves.replace_all(screen, " ");
    let kept: Vec<String> = lines.lines().map(words).filter(|l| !l.is_empty()).collect();
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude(glyph: &str, time: &str, tokens: &str) -> String {
        format!(
            "{glyph} I will run the tests.\n\n● Bash(cargo test)\n  ⎿  Running… ({time})\n\n\
             {glyph} Thinking… ({time} · ↓ {tokens} tokens · esc to interrupt)\n\n❯ \n"
        )
    }

    #[test]
    fn a_spinner_a_timer_and_a_token_count_are_no_movement() {
        let first = steady(&claude("✻", "58s", "1.2k"));
        for (glyph, time, tokens) in [
            ("✢", "1m 2s", "12.4k"),
            ("·", "1h 0m 3s", "980"),
            ("⠋", "2h 03m 12s", "1,204"),
            ("●", "0.4s", "1.1M"),
            (" ", "12 min", "3"),
        ] {
            assert_eq!(steady(&claude(glyph, time, tokens)), first);
        }
        let codex = |bullet: &str, time: &str| {
            steady(&format!(
                "{bullet} Working ({time} • esc to interrupt)\n\n› \n"
            ))
        };
        assert_eq!(codex("•", "9s"), codex("◦", "10m 00s"));
        assert_eq!(steady("Started 14:05:33\n"), steady("Started 9:41\n"));
    }

    #[test]
    fn what_an_agent_or_its_command_prints_is_movement() {
        let before = steady(&claude("✻", "58s", "1.2k"));
        let other = |from: &str, to: &str| steady(&claude("✻", "58s", "1.2k").replace(from, to));
        assert_ne!(other("cargo test", "cargo build"), before);
        assert_ne!(other("Thinking", "Writing"), before);
        assert_ne!(other("Running…", "test login ... ok"), before);
        assert_ne!(steady("12 of 300 passed"), steady("13 of 300 passed"));
        assert_ne!(
            steady("Compiling serde v1.0.1"),
            steady("Compiling serde v1.0.2")
        );
    }
}
