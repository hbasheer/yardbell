use crate::deploy_steps::find::Fact;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Risk {
    pub level: Level,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    pub files: Vec<(String, u32)>,
    pub hidden: bool,
    // The diff itself is not kept, only what in it may need a deploy step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
}

impl Changes {
    // A file that moved counts under both names, so moving it out of a watched folder still shows.
    pub fn add(&mut self, path: String, was: Option<String>, lines: u32) {
        let was = was.filter(|w| !w.is_empty() && *w != path);
        self.files.push((path, lines));
        self.files.extend(was.map(|w| (w, 0)));
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HighRule {
    pub reason: String,
    pub patterns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiskRules {
    pub high: Vec<HighRule>,
    pub big_lines: u32,
}

pub const BIG_LINES: u32 = 600;
pub const PER_PAGE: usize = 100;
pub const PAGES: u32 = 10;

const HIGH: [(&str, &[&str]); 8] = [
    (
        "migration",
        &[
            "db/migrate/*",
            "db/clickhouse/*",
            "db/schema.rb",
            "db/structure.sql",
            "*/migrations/*",
        ],
    ),
    (
        "routes and config",
        &[
            "config/routes.rb",
            "config/routes/*",
            "config/initializers/*",
            "config/*.yml",
        ],
    ),
    (
        "dependencies",
        &[
            "Gemfile",
            "Gemfile.lock",
            "package.json",
            "*/package.json",
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "pyproject.toml",
            "uv.lock",
            "requirements*.txt",
            "go.mod",
            "go.sum",
            "Cargo.toml",
            "*/Cargo.toml",
            "Cargo.lock",
        ],
    ),
    (
        "CI and containers",
        &[
            ".gitlab-ci.yml",
            ".gitlab/*",
            ".github/workflows/*",
            "Dockerfile",
            "*/Dockerfile",
            "docker-compose*.yml",
            "compose*.yml",
        ],
    ),
    (
        "agent settings",
        &[
            ".claude/*",
            "CLAUDE.md",
            "*/CLAUDE.md",
            "AGENTS.md",
            ".mcp.json",
        ],
    ),
    (
        "auth and secrets",
        &[
            "*auth*",
            "*session*",
            "*password*",
            "*secret*",
            "*token*",
            "*credential*",
            "*oauth*",
        ],
    ),
    (
        "billing",
        &[
            "*billing*",
            "*subscription*",
            "*payment*",
            "*stripe*",
            "*invoice*",
        ],
    ),
    ("webhooks", &["*webhook*"]),
];

const NOT_CODE: [&str; 17] = [
    "spec/*",
    "*/spec/*",
    "test/*",
    "tests/*",
    "*/test/*",
    "*/tests/*",
    "*_test.*",
    "*.test.*",
    "*_spec.rb",
    "docs/*",
    "*.md",
    "config/locales/*",
    "*.lock",
    "*-lock.json",
    "*-lock.yaml",
    "*.snap",
    "*.svg",
];

impl Default for RiskRules {
    fn default() -> Self {
        let strings = |list: &[&str]| list.iter().map(|p| p.to_string()).collect();
        RiskRules {
            high: HIGH
                .iter()
                .map(|(reason, patterns)| HighRule {
                    reason: reason.to_string(),
                    patterns: strings(patterns),
                    except: match *reason {
                        "auth and secrets" => strings(&["*author*"]),
                        _ => Vec::new(),
                    },
                })
                .collect(),
            big_lines: BIG_LINES,
        }
    }
}

impl RiskRules {
    pub fn validate(&self) -> Result<(), String> {
        if self.big_lines < 1 {
            return Err("pull_requests.risk.big_lines must be at least 1".into());
        }
        for (i, rule) in self.high.iter().enumerate() {
            let n = i + 1;
            let reason = rule.reason.trim();
            if reason.is_empty() {
                return Err(format!("pull_requests.risk.high rule {n} needs a reason"));
            }
            if rule.patterns.is_empty() {
                return Err(format!(
                    "pull_requests.risk.high rule {n} ({reason}) needs at least one pattern"
                ));
            }
            if rule
                .patterns
                .iter()
                .chain(&rule.except)
                .any(|p| p.trim().is_empty())
            {
                return Err(format!(
                    "pull_requests.risk.high rule {n} ({reason}) has an empty pattern"
                ));
            }
        }
        Ok(())
    }
}

// Shell-style: * also crosses folders, and case does not matter.
pub fn matches(pattern: &str, path: &str) -> bool {
    let mut re = String::from("(?is)^");
    for c in pattern.chars() {
        match c {
            '*' => re.push_str(".*"),
            '?' => re.push('.'),
            c => re.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
        }
    }
    re.push('$');
    regex::Regex::new(&re).is_ok_and(|re| re.is_match(path))
}

fn is_code(path: &str) -> bool {
    !NOT_CODE.iter().any(|p| matches(p, path))
}

fn listed(hits: &[&str]) -> String {
    let shown = hits[..hits.len().min(3)].join(", ");
    match hits.len() {
        n if n > 3 => format!("{shown} and {} more", n - 3),
        _ => shown,
    }
}

pub fn classify(changes: &Changes, rules: &RiskRules) -> Risk {
    let mut reasons = Vec::new();
    for rule in &rules.high {
        let hits: Vec<&str> = changes
            .files
            .iter()
            .map(|(path, _)| path.as_str())
            .filter(|path| rule.patterns.iter().any(|p| matches(p, path)))
            .filter(|path| !rule.except.iter().any(|p| matches(p, path)))
            .collect();
        if !hits.is_empty() {
            reasons.push(format!("{}: {}", rule.reason, listed(&hits)));
        }
    }
    if !reasons.is_empty() {
        return Risk {
            level: Level::High,
            reasons,
        };
    }
    let code: u32 = changes
        .files
        .iter()
        .filter(|(path, _)| is_code(path))
        .map(|(_, lines)| lines)
        .sum();
    if code > rules.big_lines {
        reasons.push(format!(
            "big change: {code} changed lines of code (more than {})",
            rules.big_lines
        ));
    }
    if changes.hidden {
        reasons.push("some changes are too large for the forge to show".into());
    }
    Risk {
        level: if reasons.is_empty() {
            Level::Low
        } else {
            Level::Medium
        },
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(paths: &[&str]) -> Changes {
        Changes {
            files: paths.iter().map(|p| (p.to_string(), 10)).collect(),
            hidden: false,
            ..Default::default()
        }
    }

    fn of(paths: &[&str]) -> Risk {
        classify(&files(paths), &RiskRules::default())
    }

    #[test]
    fn sensitive_files_are_high_with_their_reason() {
        for (path, reason) in [
            ("db/migrate/20261219_add_x.rb", "migration"),
            ("config/routes.rb", "routes and config"),
            ("web/package.json", "dependencies"),
            ("Cargo.toml", "dependencies"),
            (".github/workflows/ci.yml", "CI and containers"),
            ("Dockerfile", "CI and containers"),
            ("CLAUDE.md", "agent settings"),
            ("app/models/session_token.rb", "auth and secrets"),
            ("app/services/stripe_invoice.rb", "billing"),
            ("app/controllers/webhooks_controller.rb", "webhooks"),
        ] {
            let risk = of(&[path, "app/views/home.html.erb"]);
            assert_eq!(risk.level, Level::High, "{path}");
            assert_eq!(risk.reasons, vec![format!("{reason}: {path}")], "{path}");
        }
    }

    #[test]
    fn an_author_file_is_not_auth() {
        assert_eq!(of(&["app/models/author.rb"]).level, Level::Low);
    }

    #[test]
    fn patterns_ignore_case() {
        assert_eq!(of(&["DB/Migrate/1_x.rb"]).level, Level::High);
    }

    #[test]
    fn a_line_break_in_a_name_hides_nothing() {
        assert_eq!(of(&["app/auth\nhelper.rb"]).level, Level::High);
    }

    #[test]
    fn a_long_list_shows_three_and_counts_the_rest() {
        let risk = of(&[
            "a/auth1.rb",
            "a/auth2.rb",
            "a/auth3.rb",
            "a/auth4.rb",
            "a/auth5.rb",
        ]);
        assert_eq!(
            risk.reasons,
            vec!["auth and secrets: a/auth1.rb, a/auth2.rb, a/auth3.rb and 2 more".to_string()]
        );
    }

    #[test]
    fn a_big_change_counts_code_only() {
        let rules = RiskRules::default();
        let changes = Changes {
            files: vec![
                ("app/models/order.rb".into(), 400),
                ("app/models/line.rb".into(), 250),
                ("spec/models/order_spec.rb".into(), 900),
                ("docs/orders.md".into(), 300),
            ],
            hidden: false,
            ..Default::default()
        };
        assert_eq!(
            classify(&changes, &rules),
            Risk {
                level: Level::Medium,
                reasons: vec!["big change: 650 changed lines of code (more than 600)".into()],
            }
        );
        let small = Changes {
            files: vec![("app/models/order.rb".into(), 600)],
            hidden: false,
            ..Default::default()
        };
        assert_eq!(classify(&small, &rules).level, Level::Low);
    }

    #[test]
    fn hidden_diffs_are_medium() {
        let changes = Changes {
            hidden: true,
            ..files(&["app/models/order.rb"])
        };
        assert_eq!(
            classify(&changes, &RiskRules::default()),
            Risk {
                level: Level::Medium,
                reasons: vec!["some changes are too large for the forge to show".into()],
            }
        );
    }

    #[test]
    fn plain_code_is_low() {
        assert_eq!(
            of(&["app/models/order.rb", "spec/models/order_spec.rb"]),
            Risk {
                level: Level::Low,
                reasons: vec![],
            }
        );
    }

    #[test]
    fn edited_rules_decide() {
        let rules = RiskRules {
            high: vec![HighRule {
                reason: "payments".into(),
                patterns: vec!["lib/pay/*".into()],
                except: vec![],
            }],
            big_lines: 50,
        };
        let pay = classify(&files(&["lib/pay/card.rb"]), &rules);
        assert_eq!(pay.level, Level::High);
        let migration = classify(&files(&["db/migrate/1_x.rb"]), &rules);
        assert_eq!(migration.level, Level::Low, "only the listed rules count");
        let big = Changes {
            files: vec![("lib/x.rb".into(), 51)],
            hidden: false,
            ..Default::default()
        };
        assert_eq!(classify(&big, &rules).level, Level::Medium);
    }
}
