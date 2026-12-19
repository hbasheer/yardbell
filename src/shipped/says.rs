use regex::Regex;
use std::sync::OnceLock;

const LONGEST: usize = 200;
const FEWEST_WORDS: usize = 4;
// Sentences about the pull request, the branch or what happens next, not about the change.
const ASIDE: [&str; 14] = [
    "http",
    "pull request",
    "merge request",
    "the pr ",
    "branch",
    "commit",
    "pushed",
    "let me know",
    "tests pass",
    "checks pass",
    "i'll ",
    "i will ",
    "you can ",
    "do you want",
];

fn links() -> &'static Regex {
    static LINKS: OnceLock<Regex> = OnceLock::new();
    LINKS.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("a valid pattern"))
}

fn bullet() -> &'static Regex {
    static BULLET: OnceLock<Regex> = OnceLock::new();
    BULLET.get_or_init(|| {
        Regex::new(r"^(?:[-*+•]|\d+[.)])\s+(?:\[[ xX]\]\s+)?").expect("a valid pattern")
    })
}

// The first sentence of an agent's answer that says what changed, without Markdown. None when it
// only talks about itself, the pull request or what comes next.
pub fn sentence(text: &str) -> Option<String> {
    let mut code = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code || line.is_empty() || line.starts_with(['#', '|', '>', '<']) {
            continue;
        }
        let line = plain(line);
        if line.ends_with(':') {
            continue;
        }
        if let Some(found) = sentences(&line).into_iter().find(|s| is_about_it(s)) {
            return Some(crate::pulls::clip(found, LONGEST));
        }
    }
    None
}

fn plain(line: &str) -> String {
    let line = links().replace_all(line, "$1");
    let line = bullet().replace(&line, "");
    line.replace(['*', '`'], "").replace("__", "").trim().into()
}

fn sentences(line: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut start = 0;
    for (at, mark) in line.match_indices(['.', '!', '?']) {
        let end = at + mark.len();
        let word = line[start..at].rsplit(' ').next().unwrap_or_default();
        let shortened = matches!(word, "e.g" | "i.e" | "etc" | "vs" | "approx");
        if line[end..].starts_with(' ') && !shortened {
            all.push(line[start..end].trim());
            start = end;
        }
    }
    all.push(line[start..].trim());
    all
}

fn is_about_it(sentence: &str) -> bool {
    let words = sentence.split_whitespace().count();
    let lower = sentence.to_lowercase();
    words >= FEWEST_WORDS && !sentence.ends_with('?') && !ASIDE.iter().any(|a| lower.contains(a))
}

#[cfg(test)]
mod tests {
    use super::sentence;

    fn says(text: &str) -> String {
        sentence(text).unwrap_or_default()
    }

    #[test]
    fn the_first_sentence_about_the_change_is_taken_without_markdown() {
        assert_eq!(
            says("Done. The **daily total** now counts [refunds](https://x.test/1), e.g. partial ones. It also sorts them."),
            "The daily total now counts refunds, e.g. partial ones."
        );
        assert_eq!(
            says("## What changed\n\n- [x] `Orders#index` shows the newest order first\n- Nothing else"),
            "Orders#index shows the newest order first"
        );
        assert_eq!(
            says("1. People land on the page they came from."),
            "People land on the page they came from."
        );
    }

    #[test]
    fn what_an_agent_says_about_itself_or_the_pull_request_is_passed_over() {
        let text = "All done!\n\nI pushed the fix to the branch. Pull request #12 is open: https://github.com/acme/demo/pull/12\n\nHere is what I did:\n```\ngit push origin main now\n```\nThe login keeps the page people came from. All 48 tests pass. Do you want me to merge it?";
        assert_eq!(says(text), "The login keeps the page people came from.");
    }

    #[test]
    fn an_answer_that_says_nothing_about_the_change_gives_nothing() {
        for text in [
            "",
            "Done.",
            "The pull request is open and the checks pass.",
            "Here is the summary of everything:",
            "Shall I go on with the next one?",
        ] {
            assert_eq!(sentence(text), None, "{text}");
        }
    }

    #[test]
    fn a_long_sentence_is_cut() {
        let long = format!("The report {}", "counts more ".repeat(40));
        let said = says(&long);
        assert_eq!(said.chars().count(), 201);
        assert!(said.ends_with('…'), "{said}");
    }
}
