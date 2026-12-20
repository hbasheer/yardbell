mod diff;
mod evidence;
mod files;
mod mark;
mod pin;
mod scan;

use diff::valid_sha;
pub use diff::{changed_file, changed_files, valid_base, valid_path, Anchor};
pub(crate) use diff::{parse_diff, Line, DIFF, DIFF_BYTES, GIT};
pub use evidence::{gather, valid_file as valid_evidence_file};
pub use files::{file_view, places};
pub use mark::{mark_for, marks, Mark};
pub(in crate::dispatch) use pin::earlier_in;
pub use pin::{read as read_pin, standing as pin_standing, Earlier, Pin};
pub use scan::{prompt as scan_prompt, Kind as ScanKind};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const START: &str = "YARDBELL REVIEW";
const END: &str = "END REVIEW";
pub(crate) const MAX_FINDINGS: usize = 30;
const MAX_TEXT: usize = 600;
const LEVELS: [&str; 3] = ["high", "medium", "low"];
pub(crate) const FINDING_LINES: &str = "\
- high: path/to/file:line: A short title. Problem: what goes wrong, and when. Fix: what to change.
- medium: ...
- low: ...";
const SHOT_TAG: &str = "[screenshot";

// The session a reviewer looks at, so its findings can go back to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewOf {
    pub machine: String,
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub branch: String,
    // The folder under the repository's git dir where this reviewer may save screenshots.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub evidence: String,
    // A scan looks through the whole folder for one kind of problem instead of reviewing a branch.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scan: String,
    // The code it read, noted as it starts. Reviews from before this have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Pin>,
    // Asked to read code that already has a review.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    // The pull or merge request of the reviewed branch, as it stood when the review was asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<ReviewedPull>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewedPull {
    pub forge: String,
    pub number: u64,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
}

impl ReviewedPull {
    pub fn words(&self) -> String {
        crate::pulls::noun_of(&self.forge, self.number)
    }
}

impl ReviewOf {
    pub fn scan_kind(&self) -> Option<ScanKind> {
        ScanKind::parse(&self.scan)
    }
}

// The apps the reviewer can open, offered only when the reviewed folder has one running.
#[derive(Debug, Clone, PartialEq)]
pub struct Screenshots {
    pub folder: String,
    pub apps: Vec<String>,
}

pub fn evidence_folder() -> String {
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(12)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect()
}

pub fn prompt(
    branch: &str,
    pull: Option<&ReviewedPull>,
    focus: &str,
    shots: Option<&Screenshots>,
) -> String {
    let what = if branch.is_empty() {
        "the current branch".to_string()
    } else {
        format!("branch {branch}")
    };
    let scope = match pull.filter(|p| valid_base(&p.base)) {
        Some(p) => {
            let pushed = if valid_sha(&p.head) {
                format!(
                    " Its latest pushed commit is {}; if this folder's HEAD is a different \
commit, say so in the summary.",
                    &p.head[..7]
                )
            } else {
                String::new()
            };
            format!(
                ", which is {} ({}) into {base}: the commits that are not on origin/{base} (or \
{base} when there is no origin/{base}), counted from their merge base, and any uncommitted \
changes.{pushed}",
                p.words(),
                p.url,
                base = p.base
            )
        }
        None => ": the commits that are not on the branch it was made from (usually main, or \
origin/main when this is main) and any uncommitted changes."
            .to_string(),
    };
    let mut text = format!(
        "Review the work on {what} in this folder{scope} Run the project's tests and linters if \
it has them. Do not change, stage or commit any files in the branch."
    );
    let focus = focus.trim();
    if !focus.is_empty() {
        text.push_str(&format!(" Pay special attention to this: {focus}"));
    }
    if let Some(shots) = shots.filter(|s| !s.apps.is_empty()) {
        text.push_str(&format!(
            "\n\nThe app is running at {}. Screenshots are optional: when one shows a problem better \
than words, take it with a headless browser, save it as a PNG in the folder that `git rev-parse \
--git-path yardbell-review/{}` prints (create it; it is inside .git, so the branch does not change), \
and end that finding's line with [screenshot: name.png]. Use short file names of letters, digits, \
dots, dashes and underscores, and at most {} screenshots of up to {} MB each.",
            shots.apps.join(", "),
            shots.folder,
            evidence::MAX_SHOTS,
            evidence::MAX_BYTES / (1024 * 1024)
        ));
    }
    text.push_str(&format!(
        "\n\nWhen you are done, end your reply with this report and nothing after it:\n\n{START}\n\
verdict: ready, or changes needed\nbase: the branch or commit you compared against\n\
summary: one or two sentences: whether it does what it should, and what the tests and linters said\n\
problem: one sentence: what was wrong or missing before this change, and for whom\n\
now: one sentence: what people see or can do after it\n\
how: one sentence: how the change does that\n{FINDING_LINES}\n{END}\n\n\
Write problem, now and how for a person who decides about the change without reading its code: plain \
words and no code names. When nobody sees a difference, begin now with \"No visible change:\" and the \
reason.\n\n\
high breaks the feature or production, or someone can misuse it now. medium is a real fault in a \
less common case, a missing test for what changed, or a broken rule of the repository's CLAUDE.md or \
AGENTS.md. low is a small improvement. The verdict is changes needed when there is a high or a medium \
finding, and ready when there are only low ones or none.\n\n\
List only real problems of this change, each with a concrete failure, most serious first, one line \
each. Leave out matters of style and theory. Write \"- none\" when there are none."
    ));
    text
}

// For the session that works on the branch, which knows why the code is as it is and so reads it
// with less care than someone new to it.
pub fn own_prompt(
    branch: &str,
    pull: Option<&ReviewedPull>,
    focus: &str,
    shots: Option<&Screenshots>,
) -> String {
    format!(
        "{}\n\nYou may have written this code yourself, so do not trust what you remember of it. If \
you can start a helper agent with a fresh context, let it do this review: give it this whole \
request and nothing about how or why the code was written, wait for it, and check each of its \
findings against the code before you report it. If you cannot, read the whole diff again as if \
someone else wrote it. Do not fix anything yet: the person reads the report first and chooses what \
to fix.",
        prompt(branch, pull, focus, shots)
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub severity: &'static str,
    pub place: String,
    // The whole finding as it was written, which a phone app from before its parts shows.
    pub text: String,
    pub title: String,
    pub problem: String,
    pub fix: String,
    pub shots: Vec<String>,
}

// What the reviewed change is about, in plain words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Explained {
    pub problem: String,
    pub now: String,
    pub how: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub ready: bool,
    pub summary: String,
    pub base: String,
    pub change: Explained,
    pub findings: Vec<Finding>,
}

fn filled(parts: &[(&str, &String)]) -> Value {
    parts
        .iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(key, text)| (key.to_string(), json!(text)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

impl Report {
    pub fn to_scan_json(&self) -> Value {
        let mut report = self.to_json();
        report["verdict"] = json!(if self.ready { "clean" } else { "issues" });
        if let Some(o) = report.as_object_mut() {
            o.remove("base");
            o.remove("change");
        }
        report
    }

    pub fn to_json(&self) -> Value {
        let mut report = json!({
            "verdict": if self.ready { "ready" } else { "changes" },
            "summary": self.summary,
            "findings": self.findings.iter().map(|f| {
                let mut finding =
                    filled(&[("title", &f.title), ("problem", &f.problem), ("fix", &f.fix)]);
                finding["severity"] = json!(f.severity);
                finding["place"] = json!(f.place);
                finding["text"] = json!(f.text);
                if !f.shots.is_empty() {
                    finding["shots"] = json!(f.shots);
                }
                finding
            }).collect::<Vec<_>>(),
        });
        if valid_base(&self.base) {
            report["base"] = json!(self.base);
        }
        let Explained { problem, now, how } = &self.change;
        let change = filled(&[("problem", problem), ("now", now), ("how", how)]);
        if change != json!({}) {
            report["change"] = change;
        }
        report
    }
}

// What the agent's terminal adds around its reply: Claude Code's reply marker, the frame of the
// input box and the margin.
pub(crate) fn unframed(line: &str) -> &str {
    line.trim()
        .trim_start_matches(|c: char| {
            matches!(c, '⏺' | '●' | '▌' | '▐') || ('\u{2500}'..='\u{257f}').contains(&c)
        })
        .trim_end_matches(|c: char| ('\u{2500}'..='\u{257f}').contains(&c))
        .trim()
}

pub(crate) fn bare(text: &str) -> &str {
    text.trim_matches(|c: char| matches!(c, '*' | '_' | '`' | '#') || c.is_whitespace())
}

pub(crate) fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let line = bare(line);
    let (name, rest) = line.split_once(':')?;
    bare(name)
        .eq_ignore_ascii_case(key)
        .then(|| bare(rest.trim_start_matches(['*', '_'])))
}

pub(crate) fn bullet(line: &str) -> Option<&str> {
    for mark in ["- ", "* ", "• ", "◦ ", "– "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return Some(rest.trim());
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = &line[digits..];
    (digits > 0)
        .then(|| rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")))
        .flatten()
        .map(str::trim)
}

fn severity(word: &str) -> Option<&'static str> {
    match word.to_ascii_lowercase().as_str() {
        "high" | "critical" | "major" | "severe" | "blocker" => Some("high"),
        "medium" | "moderate" | "med" => Some("medium"),
        "low" | "minor" | "nit" | "info" => Some("low"),
        _ => None,
    }
}

fn rank(level: &str) -> usize {
    LEVELS
        .iter()
        .position(|l| *l == level)
        .unwrap_or(LEVELS.len())
}

// How many findings there are of each priority, worst first: "1 high, 2 medium".
pub(crate) fn counted(findings: &[Value]) -> String {
    LEVELS
        .iter()
        .map(|level| (level, findings.iter().filter(|f| f["severity"] == *level)))
        .map(|(level, of)| (level, of.count()))
        .filter(|(_, n)| *n > 0)
        .map(|(level, n)| format!("{n} {level}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn clip(text: &str) -> String {
    clip_at(text, MAX_TEXT)
}

fn clip_at(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max).collect();
    cut.push('…');
    cut
}

// Splits at "Problem:" or "Fix:", written as its own word with a capital.
fn cut<'a>(text: &'a str, label: &str) -> Option<(&'a str, &'a str)> {
    let (at, _) = text.match_indices(label).find(|(at, _)| {
        text[..*at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == '*')
    })?;
    let trim = |part: &'a str| part.trim_matches(|c: char| c == '*' || c.is_whitespace());
    Some((trim(&text[..at]), trim(&text[at + label.len()..])))
}

// "A title. Problem: what goes wrong. Fix: what to change." A finding written another way keeps
// only its text, or its text and a fix.
fn take_parts(finding: &mut Finding) {
    let text = finding.text.clone();
    let (title, rest) = cut(&text, "Problem:").unwrap_or(("", &text));
    let (problem, fix) = cut(rest, "Fix:").unwrap_or((rest, ""));
    if title.is_empty() && fix.is_empty() {
        finding.text = clip(&text);
        return;
    }
    finding.title = clip(title.trim_end_matches('.'));
    finding.problem = clip(problem);
    finding.fix = clip(fix);
    finding.text = clip_at(&text, 3 * MAX_TEXT);
}

fn finding(item: &str) -> Finding {
    let item = item.trim_start_matches(['[', '(', '*', '_']);
    let word: String = item.chars().take_while(char::is_ascii_alphabetic).collect();
    let (level, rest) = match severity(&word) {
        Some(level) => (
            level,
            item[word.len()..].trim_start_matches(|c: char| {
                matches!(c, ']' | ')' | '*' | '_' | ':' | '-' | '–') || c.is_whitespace()
            }),
        ),
        None => ("medium", item),
    };
    let (place, text) = match rest.split_once(": ") {
        Some((head, tail)) if !head.contains(' ') && (head.contains('/') || head.contains('.')) => {
            (head.trim_matches('`').to_string(), tail.trim())
        }
        _ => (String::new(), rest.trim()),
    };
    Finding {
        severity: level,
        place,
        text: text.to_string(),
        title: String::new(),
        problem: String::new(),
        fix: String::new(),
        shots: Vec::new(),
    }
}

// "[screenshot: a.png]" or "[screenshots: a.png, b.png]" anywhere in a finding's text names the
// screenshots that go with it, and is taken out of the text.
fn take_shots(finding: &mut Finding) {
    let mut text = finding.text.clone();
    while let Some(at) = text.to_ascii_lowercase().find(SHOT_TAG) {
        let Some(len) = text[at..].find(']') else {
            break;
        };
        let tag = &text[at + 1..at + len];
        let names = tag.split_once(':').map(|(_, n)| n).unwrap_or_default();
        for name in names.split([',', ' ']).map(|n| n.trim_matches('`')) {
            if !name.is_empty() && !finding.shots.iter().any(|s| s == name) {
                finding.shots.push(name.to_string());
            }
        }
        text.replace_range(at..at + len + 1, "");
    }
    finding.text = text.split_whitespace().collect::<Vec<_>>().join(" ");
}

pub(crate) fn is_marker(line: &str, marker: &str) -> bool {
    bare(bullet(line).unwrap_or(line)).eq_ignore_ascii_case(marker)
}

// The report block a prompt asks for: its markers, and how its verdict reads (true for ready or
// clean, None for anything else).
pub(crate) struct Block {
    pub start: &'static str,
    pub end: &'static str,
    pub verdict: fn(&str) -> Option<bool>,
}

fn review_verdict(text: &str) -> Option<bool> {
    match text.trim_end_matches('.').to_ascii_lowercase().as_str() {
        "ready" => Some(true),
        "changes needed" | "changes requested" | "needs changes" => Some(false),
        _ => None,
    }
}

const REVIEW: Block = Block {
    start: START,
    end: END,
    verdict: review_verdict,
};

// The report the review prompt asks for, the last one on the screen. A screen that only shows the
// prompt (the template's verdict is not a verdict) or a report still being written gives None.
pub fn parse(screen: &str) -> Option<Report> {
    let mut report = parse_block(screen, &REVIEW)?;
    // A reviewer that lists something to fix and still says ready contradicts itself.
    report.ready &= report.findings.iter().all(|f| f.severity == "low");
    Some(report)
}

pub fn parse_scan(screen: &str) -> Option<Report> {
    parse_block(screen, &scan::BLOCK)
}

fn parse_block(screen: &str, block: &Block) -> Option<Report> {
    let lines: Vec<&str> = screen.lines().map(unframed).collect();
    let start = lines.iter().rposition(|l| is_marker(l, block.start))?;
    let end = start
        + lines[start..]
            .iter()
            .position(|l| is_marker(l, block.end))?;
    let mut ready = None;
    let mut base = String::new();
    let mut said: [(&str, String); 4] =
        ["summary", "problem", "now", "how"].map(|key| (key, String::new()));
    let mut open: Option<usize> = None;
    let mut findings: Vec<Finding> = Vec::new();
    for line in lines[start + 1..end].iter().filter(|l| !l.is_empty()) {
        let told = said.iter().enumerate().find_map(|(i, (key, _))| {
            let text = value_of(line, key)?;
            (i == 0 || findings.is_empty()).then(|| (i, text.to_string()))
        });
        if let Some(verdict) = value_of(line, "verdict") {
            ready = Some((block.verdict)(verdict)?);
            open = None;
        } else if let Some((i, text)) = told {
            said[i].1 = text;
            open = Some(i);
        } else if let Some(text) = value_of(line, "base") {
            base = text.trim_matches('`').to_string();
            open = None;
        } else if let Some(item) = bullet(line) {
            open = None;
            if bare(item)
                .trim_end_matches('.')
                .eq_ignore_ascii_case("none")
            {
                continue;
            }
            findings.push(finding(item));
        } else if let Some(i) = open {
            said[i].1 = format!("{} {line}", said[i].1);
        } else if let Some(last) = findings.last_mut() {
            last.text = format!("{} {line}", last.text);
        }
    }
    findings.sort_by_key(|f| rank(f.severity));
    findings.truncate(MAX_FINDINGS);
    for f in &mut findings {
        take_shots(f);
        take_parts(f);
    }
    let [summary, problem, now, how] = said.map(|(_, text)| clip(text.trim()));
    Some(Report {
        ready: ready?,
        summary,
        base,
        change: Explained { problem, now, how },
        findings,
    })
}

// The findings picked on a review card, each with the screenshots kept for it, so the session
// that fixes them can open the same files.
pub fn picked(review: &Value, picks: &[usize]) -> Vec<Value> {
    let all = review["findings"].as_array().cloned().unwrap_or_default();
    picks
        .iter()
        .filter_map(|&i| {
            let mut f = all.get(i)?.clone();
            let shots: Vec<Value> = review["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| e["finding"] == i && e["file"].is_string())
                .filter_map(|e| e.get("source").cloned())
                .collect();
            if !shots.is_empty() {
                f["screenshots"] = json!(shots);
            }
            Some(f)
        })
        .collect()
}

// What found the problems, as the start of the request that sends them to a session.
pub fn found_by(of: &Value) -> String {
    let path = of["path"].as_str().unwrap_or_default();
    match ScanKind::parse(of["scan"].as_str().unwrap_or_default()) {
        Some(kind) if !path.is_empty() => format!("A {} of {path}", kind.name()),
        Some(kind) => format!("A {} of this folder", kind.name()),
        None => "A review of this branch".into(),
    }
}

// One line, so an agent that sends on Enter gets the whole request at once.
pub fn fix_request(source: &str, findings: &[Value]) -> String {
    let mut findings: Vec<&Value> = findings.iter().collect();
    findings.sort_by_key(|f| rank(f["severity"].as_str().unwrap_or("medium")));
    let items: Vec<String> = findings
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let place = f["place"].as_str().unwrap_or_default();
            let at = if place.is_empty() {
                String::new()
            } else {
                format!(" {place}:")
            };
            let shots: Vec<&str> = f["screenshots"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let seen = if shots.is_empty() {
                String::new()
            } else {
                format!(" (screenshot: {})", shots.join(", "))
            };
            format!(
                "{}) {}{at} {}{seen}",
                i + 1,
                f["severity"].as_str().unwrap_or("medium"),
                f["text"].as_str().unwrap_or_default()
            )
        })
        .collect();
    format!(
        "{source} found {}. Fix {}, run the tests, and tell me what you changed. {}",
        if items.len() == 1 {
            "this problem".to_string()
        } else {
            format!("these {} problems", items.len())
        },
        if items.len() == 1 { "it" } else { "them" },
        items.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE_SCREEN: &str = "\
> Review the work on branch eng-1234-checkout in this folder: ...

⏺ Bash(cargo test)
  ⎿  test result: ok. 41 passed; 0 failed

⏺ YARDBELL REVIEW
  verdict: changes needed
  summary: The retry loop never gives up, and the flaky test is
  skipped instead of fixed.
  - high: src/checkout.rs:88: The retry loop has no limit, so a payment
    provider that is down hangs the request forever. Stop after 3 tries.
  - medium: tests/checkout_test.rs:12: The flaky test is marked #[ignore]
    rather than fixed.
  - low: README.md: Mention CHECKOUT_RETRIES.
  END REVIEW

╭──────────────────────────────────────────────────╮
│ >                                                │
╰──────────────────────────────────────────────────╯
  ? for shortcuts";

    #[test]
    fn a_report_is_read_from_a_claude_code_screen() {
        let report = parse(CLAUDE_SCREEN).unwrap();
        assert!(!report.ready);
        assert_eq!(
            report.summary,
            "The retry loop never gives up, and the flaky test is skipped instead of fixed."
        );
        assert_eq!(report.findings.len(), 3);
        assert_eq!(
            report.findings[0],
            Finding {
                severity: "high",
                place: "src/checkout.rs:88".into(),
                text: "The retry loop has no limit, so a payment provider that is down hangs the request forever. Stop after 3 tries.".into(),
                title: String::new(),
                problem: String::new(),
                fix: String::new(),
                shots: vec![],
            }
        );
        assert_eq!(
            report.findings[1].text,
            "The flaky test is marked #[ignore] rather than fixed."
        );
        assert_eq!(
            (
                report.findings[2].severity,
                report.findings[2].place.as_str()
            ),
            ("low", "README.md")
        );
    }

    const EXPLAINED_SCREEN: &str = "\
⏺ YARDBELL REVIEW
  verdict: ready
  base: main
  summary: It works, but an old link still
  opens the account.
  problem: A sign-in link opened an empty page on a phone.
  now: The link opens the page they were on,
  on any device.
  how: The address is kept with the link.
  - low: docs/login.md:3: The note names the old setting. Problem: It was
    renamed here. Fix: Write LOGIN_LINK_TTL.
  - high: src/login.rs:42: An expired link signs the person in. Problem: The
    expiry is read after the session is made. Fix: Read it first.
    [screenshot: login.png]
  - medium: src/login.rs:60: The token is compared as it was typed. **Fix:** Trim it.
  - medium: src/login.rs:70: The quick fix: drop it.
  END REVIEW";

    #[test]
    fn a_report_explains_the_change_and_each_finding() {
        let report = parse(EXPLAINED_SCREEN).unwrap();
        assert_eq!(
            report.summary,
            "It works, but an old link still opens the account."
        );
        assert_eq!(
            report.change,
            Explained {
                problem: "A sign-in link opened an empty page on a phone.".into(),
                now: "The link opens the page they were on, on any device.".into(),
                how: "The address is kept with the link.".into(),
            }
        );
        let json = report.to_json();
        assert_eq!(
            json["findings"][0],
            json!({
                "severity": "high",
                "place": "src/login.rs:42",
                "title": "An expired link signs the person in",
                "problem": "The expiry is read after the session is made.",
                "fix": "Read it first.",
                "text": "An expired link signs the person in. Problem: The expiry is read after the session is made. Fix: Read it first.",
                "shots": ["login.png"],
            })
        );
        assert_eq!(
            json["findings"][1],
            json!({
                "severity": "medium",
                "place": "src/login.rs:60",
                "problem": "The token is compared as it was typed.",
                "fix": "Trim it.",
                "text": "The token is compared as it was typed. **Fix:** Trim it.",
            })
        );
        assert_eq!(
            json["findings"][2],
            json!({ "severity": "medium", "place": "src/login.rs:70", "text": "The quick fix: drop it." })
        );
        assert_eq!(json["change"]["how"], "The address is kept with the link.");
        assert!(report.to_scan_json().get("change").is_none());
        assert!(parse(CLAUDE_SCREEN)
            .unwrap()
            .to_json()
            .get("change")
            .is_none());
    }

    #[test]
    fn findings_come_worst_first_and_decide_about_ready() {
        let report = parse(EXPLAINED_SCREEN).unwrap();
        let levels: Vec<&str> = report.findings.iter().map(|f| f.severity).collect();
        assert_eq!(levels, ["high", "medium", "medium", "low"]);
        assert!(!report.ready, "it said ready with a high finding");
        let findings = report.to_json()["findings"].as_array().unwrap().clone();
        assert_eq!(counted(&findings), "1 high, 2 medium, 1 low");
        assert_eq!(counted(&[]), "");

        let many: String = (0..MAX_FINDINGS)
            .map(|i| format!("- low: a.rs:{i}: Small.\n"))
            .collect();
        let long = format!(
            "YARDBELL REVIEW\nverdict: changes needed\nsummary: Long.\n{many}- high: b.rs:1: Big.\nEND REVIEW"
        );
        let long = parse(&long).unwrap();
        assert_eq!(long.findings.len(), MAX_FINDINGS);
        assert_eq!(
            long.findings[0].place, "b.rs:1",
            "the worst is never left out"
        );
    }

    #[test]
    fn the_prompt_alone_is_not_a_report() {
        let echoed = format!(
            "> {}\n\n⏺ Reading the diff.",
            prompt("eng-1", None, "", None)
        );
        assert_eq!(parse(&echoed), None, "the template's verdict is not one");
        assert_eq!(
            parse(CLAUDE_SCREEN.replace("  END REVIEW", "").as_str()),
            None
        );
        assert_eq!(parse("nothing here"), None);
    }

    #[test]
    fn other_shapes_of_a_report_are_read_too() {
        let screen = "• YARDBELL REVIEW\n**Verdict:** Ready.\n**Summary:** Looks good.\n1. [low] `src/a.rs:3`: Rename x.\n- Nit - spelling in docs\nEND REVIEW";
        let report = parse(screen).unwrap();
        assert!(report.ready);
        assert_eq!(report.summary, "Looks good.");
        assert_eq!(
            report.findings,
            [
                Finding {
                    severity: "low",
                    place: "src/a.rs:3".into(),
                    text: "Rename x.".into(),
                    title: String::new(),
                    problem: String::new(),
                    fix: String::new(),
                    shots: vec![],
                },
                Finding {
                    severity: "low",
                    place: String::new(),
                    text: "spelling in docs".into(),
                    title: String::new(),
                    problem: String::new(),
                    fix: String::new(),
                    shots: vec![],
                },
            ]
        );
        let clean =
            parse("YARDBELL REVIEW\nverdict: ready\nsummary: Fine.\n- none\nEND REVIEW").unwrap();
        assert!(clean.ready && clean.findings.is_empty());
    }

    #[test]
    fn the_prompt_names_the_branch_and_the_focus() {
        let text = prompt("eng-1", None, "  the migration ", None);
        assert!(text.starts_with("Review the work on branch eng-1 in this folder"));
        assert!(text.contains("Pay special attention to this: the migration"));
        assert!(text.contains("\n\nYARDBELL REVIEW\nverdict: ready, or changes needed\n"));
        assert!(prompt("", None, "", None).starts_with("Review the work on the current branch"));
        assert!(text.contains("\nbase: the branch or commit you compared against\n"));
        assert!(text.contains("\nnow: one sentence: what people see or can do after it\n"));
        assert!(text.contains(FINDING_LINES));
        assert!(text.contains("high breaks the feature or production"));
        assert!(text.contains("ready when there are only low ones or none"));
        let own = own_prompt("eng-1", None, "", None);
        assert!(own.starts_with(&prompt("eng-1", None, "", None)));
        assert!(own.contains("helper agent with a fresh context"));
        assert!(parse(&own).is_none(), "the request itself is no report");
        assert!(!text.contains("screenshot"), "no app, no screenshots");
        let shots = Screenshots {
            folder: "abcdef123456".into(),
            apps: vec!["http://localhost:3020 (rails)".into()],
        };
        let text = prompt("eng-1", None, "", Some(&shots));
        assert!(text.contains(
            "The app is running at http://localhost:3020 (rails). Screenshots are optional"
        ));
        assert!(text.contains("`git rev-parse --git-path yardbell-review/abcdef123456`"));
        assert!(text.contains("[screenshot: name.png]"));
        assert!(text.contains("at most 6 screenshots of up to 2 MB each"));
        assert_eq!(parse(&format!("> {text}")), None);
        assert_eq!(evidence_folder().len(), 12);
    }

    #[test]
    fn a_pull_request_names_its_base_and_its_pushed_commit() {
        let mr = ReviewedPull {
            forge: "gitlab".into(),
            number: 12,
            url: "https://git.example.com/a/b/-/merge_requests/12".into(),
            base: "develop".into(),
            head: "0123456789abcdef0123456789abcdef01234567".into(),
        };
        let text = prompt("eng-1", Some(&mr), "", None);
        assert!(text.starts_with(
            "Review the work on branch eng-1 in this folder, which is merge request !12 \
(https://git.example.com/a/b/-/merge_requests/12) into develop: the commits that are not on \
origin/develop (or develop when there is no origin/develop), counted from their merge base"
        ));
        assert!(text.contains("Its latest pushed commit is 0123456;"));
        assert!(!text.contains("usually main"));
        assert_eq!(parse(&format!("> {text}")), None);

        let pr = ReviewedPull {
            forge: "github".into(),
            head: String::new(),
            ..mr.clone()
        };
        let text = prompt("eng-1", Some(&pr), "", None);
        assert!(text.contains("which is pull request #12"));
        assert!(!text.contains("latest pushed commit"));

        let odd = ReviewedPull {
            base: "$(rm -rf ~)".into(),
            ..mr
        };
        assert!(prompt("eng-1", Some(&odd), "", None).contains("usually main"));
    }

    #[test]
    fn a_report_names_its_base_and_screenshots() {
        let screen = "YARDBELL REVIEW\nverdict: changes needed\nbase: `origin/develop`\nsummary: One.\n\
- high: web/login.html:12: The button is under the footer on a phone. [screenshot: login-phone.png]\n\
- medium: a.rs:1: Two views [screenshots: `a.png`, b.png] disagree,\n  see [Screenshot: c.png] too.\n\
- low: b.rs: No picture [screenshot]\nEND REVIEW";
        let report = parse(screen).unwrap();
        assert_eq!(report.base, "origin/develop");
        let f = &report.findings;
        assert_eq!(f[0].text, "The button is under the footer on a phone.");
        assert_eq!(f[0].shots, ["login-phone.png"]);
        assert_eq!(f[1].text, "Two views disagree, see too.");
        assert_eq!(f[1].shots, ["a.png", "b.png", "c.png"]);
        assert_eq!((f[2].text.as_str(), f[2].shots.len()), ("No picture", 0));
        let json = report.to_json();
        assert_eq!(json["base"], "origin/develop");
        assert_eq!(json["findings"][0]["shots"], json!(["login-phone.png"]));
        assert!(json["findings"][2].get("shots").is_none());
        let unsafe_base = parse(&screen.replace("`origin/develop`", "$(rm -rf ~)")).unwrap();
        assert!(unsafe_base.to_json().get("base").is_none());
    }

    #[test]
    fn findings_go_back_as_one_line() {
        let report = parse(CLAUDE_SCREEN).unwrap().to_json();
        let all = report["findings"].as_array().unwrap();
        let text = fix_request("A review of this branch", &all[..2]);
        assert!(!text.contains('\n'));
        assert!(text.starts_with("A review of this branch found these 2 problems. Fix them,"));
        assert!(text.contains("1) high src/checkout.rs:88: The retry loop"));
        assert!(fix_request("A review of this branch", &all[2..])
            .contains("found this problem. Fix it,"));
        let mixed = [all[2].clone(), all[0].clone()];
        let text = fix_request("A review of this branch", &mixed);
        assert!(text.contains("1) high src/checkout.rs:88:") && text.contains("2) low README.md:"));
        let of = json!({ "path": "/r/app", "scan": "security" });
        assert_eq!(found_by(&of), "A security scan of /r/app");
        assert!(fix_request(&found_by(&of), &all[..1])
            .starts_with("A security scan of /r/app found this problem. Fix it,"));
        assert_eq!(found_by(&json!({ "name": "x" })), "A review of this branch");
    }

    #[test]
    fn picked_findings_carry_their_screenshots() {
        let review = json!({
            "findings": [{ "severity": "high", "place": "a.rs:1", "text": "Off." }, { "severity": "low", "place": "", "text": "Nit." }],
            "evidence": [
                { "finding": 0, "name": "a.png", "file": "aaaaaaaaaaaaaaaa.png", "source": "/r/.git/yardbell-review/x/a.png" },
                { "finding": 0, "name": "b.png", "error": "not found in the review folder" },
            ],
        });
        let chosen = picked(&review, &[0, 1, 9]);
        assert_eq!(chosen.len(), 2);
        let text = fix_request("A review of this branch", &chosen);
        assert!(
            text.contains(
                "1) high a.rs:1: Off. (screenshot: /r/.git/yardbell-review/x/a.png) 2) low Nit."
            ),
            "{text}"
        );
    }
}
