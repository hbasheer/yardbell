use super::{Stated, When};
use crate::pipeline::record::PrRef;
use regex::{Captures, Regex};
use std::sync::LazyLock;

const HIDDEN: &str = "(hidden)";
const RUNNERS: [&str; 5] = ["bundle exec ", "bin/rails ", "rails ", "bin/rake ", "rake "];
const GOES_FIRST: [&str; 8] = [
    "secret",
    "credential",
    "environment variable",
    "env var",
    "infrastructure",
    "terraform",
    "bucket",
    "dns",
];
const SAYS: [(&str, When); 2] = [("before:", When::Before), ("after:", When::After)];

static COMMAND: LazyLock<Regex> = LazyLock::new(|| Regex::new("`([^`]*)`").expect("static regex"));
static TASK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[a-z][a-z0-9_]*(:[a-z0-9_]+)+").expect("static regex"));
static ENV_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[A-Z][A-Z0-9]*(_[A-Z0-9]+)+\b").expect("static regex"));
static FLIPPER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Flipper\.[A-Za-z_]+[?!]?\(\s*:([A-Za-z0-9_]+)").expect("static regex")
});
static FLAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:flag|turn\s+(?:on|off))\s+[`'"]?([a-z0-9_]*_[a-z0-9_]*)\b"#)
        .expect("static regex")
});
static WHEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "(?i)(before the deploy|before deploying|before deploy|pre-deploy)|\
         (after the deployment|after the deploy|after deploy|post-deploy|once deployed)",
    )
    .expect("static regex")
});
static NAMED_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\b([A-Z0-9_]*(?:KEY|SECRET|TOKEN|PASSWORD|DSN|PRIVATE)[A-Z0-9_]*)(?:\s*=\s*|:[ \t]*)("[^"]*"|'[^']*'|[^\s$`'"][^\s`]*)"#,
    )
    .expect("static regex")
});
static QUOTED_OR_ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`]*`|\S*://\S*").expect("static regex"));
static LONG_RUN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[A-Za-z0-9_+/=-]{24,}").expect("static regex"));
static LONG_HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[0-9a-fA-F]{32,}").expect("static regex"));

pub fn command_of(text: &str) -> Option<String> {
    let command = COMMAND.captures(text)?[1].trim().to_string();
    (!command.is_empty()).then_some(command)
}

pub fn acts_on(text: &str) -> Option<String> {
    let command = command_of(text);
    if let Some(task) = command
        .as_deref()
        .and_then(task_in)
        .or_else(|| task_in(text))
    {
        return Some(format!("task:{task}"));
    }
    if let Some(key) = ENV_KEY.find(text) {
        return Some(format!("env:{}", key.as_str()));
    }
    if let Some(flag) = flag_in(text) {
        return Some(format!("flag:{flag}"));
    }
    let rest = without_runner(&command?);
    (!rest.is_empty()).then(|| format!("command:{rest}"))
}

fn task_in(text: &str) -> Option<String> {
    text.split_whitespace()
        .filter(|word| !word.contains("://"))
        .find_map(|word| TASK.find(word))
        .map(|m| m.as_str().to_string())
}

fn flag_in(text: &str) -> Option<String> {
    FLIPPER
        .captures(text)
        .or_else(|| FLAG.captures(text))
        .map(|c| c[1].to_lowercase())
}

fn without_runner(command: &str) -> String {
    let command = collapsed(command);
    let mut rest = command.as_str();
    while let Some(shorter) = RUNNERS.iter().find_map(|runner| rest.strip_prefix(runner)) {
        rest = shorter;
    }
    rest.to_string()
}

fn collapsed(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn pull_key(url: &str) -> Option<String> {
    PrRef::parse(url).map(|pr| pr.url.to_lowercase())
}

pub fn same_step(a: &str, b: &str) -> bool {
    match (acts_on(a), acts_on(b)) {
        (Some(a), Some(b)) => a == b,
        _ => plain(a) == plain(b),
    }
}

fn plain(text: &str) -> String {
    collapsed(text)
        .trim_end_matches(['.', '!'])
        .trim_end()
        .to_string()
}

pub fn default_when(text: &str) -> When {
    let lower = text.to_lowercase();
    let env = acts_on(text).is_some_and(|on| on.starts_with("env:"));
    if env || GOES_FIRST.iter().any(|word| lower.contains(word)) {
        When::Before
    } else {
        When::After
    }
}

pub fn when_in(text: &str) -> Option<When> {
    let found = WHEN.captures(text)?;
    Some(if found.get(1).is_some() {
        When::Before
    } else {
        When::After
    })
}

pub fn stated_of(item: &str) -> Stated {
    let item = item.trim();
    for (word, when) in SAYS {
        let says = item
            .get(..word.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(word));
        if says {
            return Stated {
                text: item[word.len()..].trim().to_string(),
                when: Some(when),
            };
        }
    }
    Stated {
        text: item.to_string(),
        when: when_in(item),
    }
}

pub fn masked(text: &str) -> (String, bool) {
    let out = NAMED_VALUE.replace_all(text, "${1}");
    let out = QUOTED_OR_ADDRESS.replace_all(&out, |c: &Captures| crate::mcp_read::mask(&c[0]));
    let out = LONG_RUN.replace_all(&out, |c: &Captures| {
        if looks_random(&c[0]) {
            HIDDEN.to_string()
        } else {
            c[0].to_string()
        }
    });
    let out = LONG_HEX.replace_all(&out, HIDDEN).into_owned();
    let masked = out != text || out.contains(HIDDEN);
    (out, masked)
}

fn looks_random(run: &str) -> bool {
    run.chars().any(|c| c.is_ascii_digit())
        && run.chars().any(|c| c.is_ascii_lowercase())
        && run.chars().any(|c| c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_taken_out_and_the_name_stays() {
        assert_eq!(
            masked("add PAYMENTS_WEBHOOK_SECRET=hook_abc123 to production"),
            (
                "add PAYMENTS_WEBHOOK_SECRET to production".to_string(),
                true
            )
        );
        assert_eq!(
            masked("set ERRORS_DSN: https://abc@o1.ingest.example.io/2 before the deploy"),
            ("set ERRORS_DSN before the deploy".to_string(), true)
        );
        assert_eq!(
            masked("point DATABASE_URL at postgres://app:s3cret@db.internal/app"),
            (
                "point DATABASE_URL at postgres://(hidden)@db.internal/app".to_string(),
                true
            )
        );
        assert_eq!(
            masked("store sk9Lq2Xw7Rt5Yp3Nm8Kb4Vc6Zd1Hf0Jg in the vault"),
            ("store (hidden) in the vault".to_string(), true)
        );
        for kept in [
            "run `bin/rails orders:backfill` once",
            "set API_KEY=$FROM_VAULT",
        ] {
            assert_eq!(masked(kept), (kept.to_string(), false), "{kept}");
        }
    }

    #[test]
    fn a_value_after_a_spaced_equals_sign_is_taken_out() {
        assert_eq!(
            masked("add PAYMENTS_TOKEN = abc123def to production"),
            ("add PAYMENTS_TOKEN to production".to_string(), true)
        );
        assert_eq!(
            masked("export SMTP_PASSWORD=hunter2hunter2"),
            ("export SMTP_PASSWORD".to_string(), true)
        );
    }

    #[test]
    fn what_a_step_acts_on() {
        let cases = [
            (
                "run `bin/rails orders:backfill` once",
                Some("task:orders:backfill"),
            ),
            ("rake orders:backfill", Some("task:orders:backfill")),
            (
                "add PAYMENTS_WEBHOOK_SECRET to production",
                Some("env:PAYMENTS_WEBHOOK_SECRET"),
            ),
            ("Turn on bulk_export", Some("flag:bulk_export")),
            (
                "Remove the flag old_checkout with `Flipper.remove(:old_checkout)`",
                Some("flag:old_checkout"),
            ),
            (
                "run `bin/rails runner 'Order.reindex'`",
                Some("command:runner 'order.reindex'"),
            ),
            ("open https://status.example.com:8080/page", None),
            (
                "call `curl -X POST https://api.example.com:8443/reindex`",
                Some("command:curl -x post https://api.example.com:8443/reindex"),
            ),
        ];
        for (text, want) in cases {
            assert_eq!(acts_on(text).as_deref(), want, "{text}");
        }
    }

    #[test]
    fn one_step_said_many_ways_is_one_step() {
        assert!(same_step(
            "run `bin/rails orders:backfill` once",
            "rake orders:backfill"
        ));
        assert!(same_step(
            "add PAYMENTS_WEBHOOK_SECRET to production",
            "Set PAYMENTS_WEBHOOK_SECRET in the production environment"
        ));
        assert!(same_step(
            "Run `bundle exec bin/rails runner 'Order.reindex'`",
            "run `rails  runner 'order.reindex'` once"
        ));
        assert!(same_step(
            "Tell support about the new export.",
            "tell  support about the new export"
        ));
        assert!(same_step("Ping the team!", "ping the team"));
        assert!(!same_step(
            "add FOO_API_KEY to production",
            "add BAR_API_KEY to production"
        ));
        assert!(!same_step("Turn on bulk_export", "Turn on bulk_import"));
        assert!(!same_step("Tell support", "Tell sales"));
        assert!(!same_step(
            "call `curl -X POST https://api.example.com:8443/reindex`",
            "call `curl -X POST https://api.example.com:8443/warm`"
        ));
    }

    #[test]
    fn before_or_after_from_the_words() {
        let befores = [
            "Do it Before Deploy",
            "run this before deploying",
            "add the key before the deploy",
            "a PRE-DEPLOY check",
        ];
        for text in befores {
            assert_eq!(when_in(text), Some(When::Before), "{text}");
        }
        let afters = [
            "enqueue it after deploy",
            "run it After the deploy",
            "reindex after the deployment",
            "a post-deploy task",
            "run it once deployed",
        ];
        for text in afters {
            assert_eq!(when_in(text), Some(When::After), "{text}");
        }
        assert_eq!(
            when_in("after the deploy, not before deploy"),
            Some(When::After)
        );
        assert_eq!(
            when_in("before the deploy, not after deploy"),
            Some(When::Before)
        );
        assert_eq!(when_in("run the backfill once"), None);
    }

    #[test]
    fn an_env_value_a_secret_or_infrastructure_goes_first() {
        let befores = [
            "add PAYMENTS_WEBHOOK_SECRET to production",
            "remove OLD_MAIL_HOST from production",
            "rotate the signing secret",
            "share the new credentials with ops",
            "set the environment variable for mail",
            "add the env var for mail",
            "apply the infrastructure change",
            "apply the Terraform plan",
            "create the uploads bucket",
            "point the DNS at the new host",
        ];
        for text in befores {
            assert_eq!(default_when(text), When::Before, "{text}");
        }
        let afters = [
            "run `bin/rails orders:backfill` once",
            "Turn on bulk_export",
            "tell support about the new export",
        ];
        for text in afters {
            assert_eq!(default_when(text), When::After, "{text}");
        }
    }

    #[test]
    fn an_agents_item_says_before_or_after_first() {
        let cases = [
            (
                "before: add PAYMENTS_WEBHOOK_SECRET to production",
                "add PAYMENTS_WEBHOOK_SECRET to production",
                Some(When::Before),
            ),
            (
                "After:  run `bin/rails orders:backfill` once",
                "run `bin/rails orders:backfill` once",
                Some(When::After),
            ),
            (
                "after: rotate the key before the deploy",
                "rotate the key before the deploy",
                Some(When::After),
            ),
            (
                "run the backfill after the deploy",
                "run the backfill after the deploy",
                Some(When::After),
            ),
            ("  Turn on bulk_export ", "Turn on bulk_export", None),
        ];
        for (item, text, when) in cases {
            assert_eq!(
                stated_of(item),
                Stated {
                    text: text.to_string(),
                    when
                },
                "{item}"
            );
        }
    }

    #[test]
    fn a_command_is_the_part_in_backticks() {
        assert_eq!(
            command_of("run `bin/rails orders:backfill` once").as_deref(),
            Some("bin/rails orders:backfill")
        );
        assert_eq!(
            command_of("run ` rake a:b ` then `rake c:d`").as_deref(),
            Some("rake a:b")
        );
        assert_eq!(command_of("rake orders:backfill"), None);
        assert_eq!(command_of("an empty `` part"), None);
        assert_eq!(command_of("an unclosed `rake a:b"), None);
    }

    #[test]
    fn a_pull_request_key_is_its_address_in_lower_case() {
        assert_eq!(
            pull_key("https://GitHub.com/Acme/App/pull/7/files").as_deref(),
            Some("https://github.com/acme/app/pull/7")
        );
        assert_eq!(
            pull_key("https://git.example.com/Team/App/-/merge_requests/7#note_1").as_deref(),
            Some("https://git.example.com/team/app/-/merge_requests/7")
        );
        assert_eq!(pull_key("https://github.com/acme/app/issues/7"), None);
        assert_eq!(pull_key("ENG-12"), None);
    }
}
