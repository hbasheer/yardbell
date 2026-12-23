use super::*;

fn said(found: &[Found]) -> Vec<(&str, When)> {
    found.iter().map(|f| (f.text.as_str(), f.when)).collect()
}

fn patch(lines: &[&str]) -> String {
    lines.join("\n") + "\n"
}

fn commit(sha: &str, message: &str) -> Commit {
    Commit {
        sha: sha.into(),
        message: message.into(),
    }
}

fn change(file: &str, line: u32) -> Origin {
    Origin::Change {
        file: file.into(),
        line,
    }
}

#[test]
fn commit_sentences_that_name_the_deploy_are_suggestions() {
    let commits = [
        commit(
            "4f1c2d9e7a",
            "Store regions\n\nAfter deploy, run `rake accounts:backfill_regions` once. It\ntakes ten minutes.",
        ),
        commit(
            "9b0e11aa52",
            "Mail receipts\n\nBefore deploying, add MAILER_API_KEY to production.\n- post-deploy: remove the old receipts queue",
        ),
        commit(
            "77aa00bb11",
            "Reindex\n\nOnce deployed, run `bin/rails runner 'Inbox.reindex! all'` by hand. Then rest.",
        ),
    ];
    let got = found(&[], &commits, true);
    assert_eq!(
        said(&got),
        [
            (
                "After deploy, run `rake accounts:backfill_regions` once.",
                When::After
            ),
            (
                "Before deploying, add MAILER_API_KEY to production.",
                When::Before
            ),
            ("post-deploy: remove the old receipts queue", When::After),
            (
                "Once deployed, run `bin/rails runner 'Inbox.reindex! all'` by hand.",
                When::After
            ),
        ]
    );
    assert_eq!(
        got[0].from,
        Origin::Commit {
            sha: "4f1c2d9".into()
        }
    );
    assert_eq!(
        got[2].from,
        Origin::Commit {
            sha: "9b0e11a".into()
        }
    );
}

#[test]
fn an_added_comment_or_doc_line_that_names_the_deploy_is_a_suggestion() {
    let job = patch(&[
        "@@ -0,0 +1,8 @@",
        "+# Enqueue manually after deploy, once per",
        "+# account. It is safe to run twice.",
        "+class BackfillRegionsJob < ApplicationJob",
        "+  def perform",
        "+    raise \"Run this after deploy\"",
        "+  end",
        "+end",
        "+// Before deploy, warm the cache.",
    ]);
    let doc = patch(&[
        "@@ -3,2 +3,6 @@",
        " Some context after deploy.",
        "-Old words after deploy.",
        "+## After deploy",
        "+",
        "+Before the deploy, turn off the old webhook. Then wait.",
        "+<!-- post-deploy: tell support -->",
    ]);
    let spec = "@@ -0,0 +1 @@\n+# after deploy this spec runs\n";
    let mut all = facts("app/jobs/backfill_regions_job.rb", &job);
    all.extend(facts("docs/deploy.md", &doc));
    all.extend(facts("spec/jobs/backfill_regions_job_spec.rb", spec));
    assert_eq!(
        all,
        [
            Fact {
                file: "app/jobs/backfill_regions_job.rb".into(),
                line: 1,
                added: true,
                what: What::Said("Enqueue manually after deploy, once per account.".into()),
            },
            Fact {
                file: "app/jobs/backfill_regions_job.rb".into(),
                line: 8,
                added: true,
                what: What::Said("Before deploy, warm the cache.".into()),
            },
            Fact {
                file: "docs/deploy.md".into(),
                line: 6,
                added: true,
                what: What::Said("Before the deploy, turn off the old webhook.".into()),
            },
            Fact {
                file: "docs/deploy.md".into(),
                line: 7,
                added: true,
                what: What::Said("post-deploy: tell support".into()),
            },
        ]
    );
    let got = found(&all, &[], true);
    assert_eq!(
        said(&got),
        [
            (
                "Enqueue manually after deploy, once per account.",
                When::After
            ),
            ("Before deploy, warm the cache.", When::Before),
            ("Before the deploy, turn off the old webhook.", When::Before),
            ("post-deploy: tell support", When::After),
        ]
    );
    assert_eq!(got[0].from, change("app/jobs/backfill_regions_job.rb", 1));
    assert_eq!(got[2].from, change("docs/deploy.md", 6));
}

#[test]
fn a_new_env_key_is_set_in_production_before_the_deploy() {
    let init = patch(&[
        "@@ -1,3 +1,6 @@",
        " Mailer.configure do |c|",
        "-  c.key = ENV[\"OLD_MAILER_KEY\"]",
        "+  c.key = ENV.fetch(\"MAILER_API_KEY\")",
        "+  c.region = ENV.fetch(\"MAILER_REGION\", \"eu\")",
        "+  c.host = ENV[\"MAILER_HOST\"] || \"mail.example.com\"",
        "+  c.env = ENV['RAILS_ENV']",
        " end",
    ]);
    let web = patch(&[
        "@@ -0,0 +1,4 @@",
        "+export const base = import.meta.env.VITE_API_BASE;",
        "+export const dsn = process.env[\"SENTRY_DSN\"];",
        "+export const old = process.env.OLD_MAILER_KEY;",
        "+export const port = process.env.PORT ?? 3000;",
    ]);
    let rust = patch(&[
        "@@ -10,2 +10,4 @@ fn main() {",
        "     let cfg = load();",
        "+    let queue = env::var(\"QUEUE_URL\")?;",
        "+    let level = env::var(\"LOG_LEVEL\").unwrap_or_default();",
        "     run(cfg);",
    ]);
    let test = "@@ -0,0 +1 @@\n+const key = process.env.TEST_ONLY_KEY;\n";
    let mut all = facts("config/initializers/mailer.rb", &init);
    all.extend(facts("web/src/api.ts", &web));
    all.extend(facts("src/main.rs", &rust));
    all.extend(facts("web/src/api.test.ts", test));
    assert!(all.contains(&Fact {
        file: "config/initializers/mailer.rb".into(),
        line: 2,
        added: false,
        what: What::Env("OLD_MAILER_KEY".into()),
    }));
    let got = found(&all, &[], true);
    assert_eq!(
        said(&got),
        [
            ("Set MAILER_API_KEY in production", When::Before),
            ("Set VITE_API_BASE in production", When::Before),
            ("Set SENTRY_DSN in production", When::Before),
            ("Set QUEUE_URL in production", When::Before),
        ]
    );
    assert_eq!(got[0].from, change("config/initializers/mailer.rb", 2));
    assert_eq!(got[3].from, change("src/main.rs", 11));
}

#[test]
fn a_flag_checked_or_no_longer_checked_is_turned_on_or_removed() {
    let controller = patch(&[
        "@@ -4,6 +4,7 @@ class InboxController < ApplicationController",
        "   def index",
        "-    if Flipper.enabled?(:legacy_inbox, current_user)",
        "+    if Flipper.enabled?(:split_inbox, current_user)",
        "+      return render(:split) if Flipper[:inbox_v2].enabled?",
        "     end",
        "-    @old = Flipper.enabled?(\"moved_flag\")",
        "   end",
    ]);
    let model = patch(&[
        "@@ -1,2 +1,3 @@",
        " class Inbox",
        "+  scope :fast, -> { where(fast: true) if Flipper.enabled?(:moved_flag) }",
        " end",
    ]);
    let mut all = facts("app/controllers/inbox_controller.rb", &controller);
    all.extend(facts("app/models/inbox.rb", &model));
    let got = found(&all, &[], true);
    assert_eq!(
        said(&got),
        [
            (
                "Remove the flag legacy_inbox with `Flipper.remove(:legacy_inbox)`",
                When::After
            ),
            ("Turn on split_inbox", When::After),
            ("Turn on inbox_v2", When::After),
        ]
    );
    assert_eq!(
        got[0].from,
        change("app/controllers/inbox_controller.rb", 5)
    );
    assert_eq!(
        got[2].from,
        change("app/controllers/inbox_controller.rb", 6)
    );
}

#[test]
fn a_new_one_off_rake_task_is_run_after_the_deploy() {
    let rake = patch(&[
        "@@ -0,0 +1,27 @@",
        "+namespace :accounts do",
        "+  desc \"Fill in the region of every account\"",
        "+  task backfill_regions: :environment do",
        "+    Account.find_each(&:set_region!)",
        "+  end",
        "+",
        "+  desc \"Count accounts\"",
        "+  task count: :environment do",
        "+    puts Account.count",
        "+  end",
        "+",
        "+  task :prune_stale => :environment do",
        "+    dry = ENV[\"DRY_RUN\"] != \"0\"",
        "+  end",
        "+",
        "+  namespace :inbox do",
        "+    desc \"Repair the unread counters\"",
        "+    task recount: :environment do",
        "+      Inbox.recount!",
        "+    end",
        "+  end",
        "+end",
        "+",
        "+namespace :dev do",
        "+  task fix_seeds: :environment do",
        "+  end",
        "+end",
    ]);
    let rakefile = patch(&[
        "@@ -1,3 +1,6 @@",
        " require_relative \"config/application\"",
        "+",
        "+task :fixed_counts do",
        "+  Counter.reset_all",
        "+end",
        " Rails.application.load_tasks",
    ]);
    let old = patch(&[
        "@@ -8,3 +8,4 @@ namespace :orders do",
        "   task backfill_totals: :environment do",
        "+    Order.find_each(&:total!)",
        "   end",
    ]);
    let mut all = facts("lib/tasks/accounts.rake", &rake);
    let tasks: Vec<(String, bool)> = all
        .iter()
        .filter_map(|f| match &f.what {
            What::Task { name, one_off } => Some((name.clone(), *one_off)),
            _ => None,
        })
        .collect();
    assert_eq!(
        tasks,
        [
            ("accounts:backfill_regions".to_string(), true),
            ("accounts:count".to_string(), false),
            ("accounts:prune_stale".to_string(), true),
            ("accounts:inbox:recount".to_string(), true),
        ]
    );
    all.extend(facts("Rakefile", &rakefile));
    all.extend(facts("lib/tasks/orders.rake", &old));
    let got = found(&all, &[], true);
    assert_eq!(
        said(&got),
        [
            ("Run `rake accounts:backfill_regions`", When::After),
            ("Run `rake accounts:prune_stale`", When::After),
            ("Run `rake accounts:inbox:recount`", When::After),
            ("Run `rake fixed_counts`", When::After),
        ]
    );
    assert_eq!(got[0].from, change("lib/tasks/accounts.rake", 3));
    assert_eq!(got[3].from, change("Rakefile", 3));
}

#[test]
fn every_phrase_in_any_case_names_the_deploy() {
    let phrases = [
        ("before deploy", When::Before),
        ("before deploying", When::Before),
        ("before the deploy", When::Before),
        ("pre-deploy", When::Before),
        ("after deploy", When::After),
        ("after the deploy", When::After),
        ("after the deployment", When::After),
        ("post-deploy", When::After),
        ("once deployed", When::After),
    ];
    for (phrase, when) in phrases {
        let first = phrase[..1].to_uppercase() + &phrase[1..];
        for words in [phrase.to_string(), phrase.to_uppercase(), first] {
            let line = format!("@@ -0,0 +1 @@\n+// Ring it {words}.\n");
            let message = format!("Bell\n\nRing the bell {words}.");
            let got = found(
                &facts("web/src/bell.ts", &line),
                &[commit("abc1234", &message)],
                true,
            );
            let bell = format!("Ring the bell {words}.");
            let it = format!("Ring it {words}.");
            assert_eq!(said(&got), [(bell.as_str(), when), (it.as_str(), when)]);
        }
    }
    let quiet = "@@ -0,0 +1 @@\n+# Deploy the fix before lunch.\n";
    let none = found(
        &facts("app/a.rb", quiet),
        &[commit("abc1234", "Deploy\n\nShip it, then deploy again.")],
        true,
    );
    assert_eq!(none, []);
}

const RAILS: &str = "Run the new migrations with `bin/rails db:migrate`";
const OTHER: &str = "Run the new database migrations";

fn new_file() -> String {
    patch(&[
        "@@ -0,0 +1,3 @@",
        "+class AddRegion < ActiveRecord::Migration[8.0]",
        "+end",
    ])
}

fn of(files: &[&str]) -> Vec<Fact> {
    files.iter().flat_map(|f| facts(f, &new_file())).collect()
}

#[test]
fn a_new_rails_migration_is_run_before_the_deploy() {
    let all = of(&[
        "db/migrate/20261223101500_add_region_to_accounts.rb",
        "db/migrate/20261223101600_index_accounts_on_region.rb",
    ]);
    let got = found(&all, &[], true);
    assert_eq!(said(&got), [(RAILS, When::Before)]);
    assert_eq!(
        got[0].from,
        change("db/migrate/20261223101500_add_region_to_accounts.rb", 1)
    );
    for path in [
        "db/queue_migrate/1_x.rb",
        "engines/billing/db/migrate/1_x.rb",
        "DB/Migrate/1_x.rb",
    ] {
        let got = found(&of(&[path]), &[], true);
        assert_eq!(said(&got), [(RAILS, When::Before)], "{path}");
    }
}

#[test]
fn a_new_migration_elsewhere_is_named_without_a_command() {
    for path in [
        "db/clickhouse/20261223_events.sql",
        "priv/repo/migrations/1_x.exs",
        "migrations/0003_x.sql",
        "app/migrations/0002_x.py",
        "prisma/migrations/20261223_x/migration.sql",
    ] {
        let got = found(&of(&[path]), &[], true);
        assert_eq!(said(&got), [(OTHER, When::Before)], "{path}");
    }
    let both = of(&["db/migrate/1_x.rb", "db/clickhouse/1_x.sql"]);
    assert_eq!(
        said(&found(&both, &[], true)),
        [(RAILS, When::Before), (OTHER, When::Before)]
    );
}

#[test]
fn only_a_new_migration_file_counts() {
    let edited = patch(&[
        "@@ -3,2 +3,3 @@",
        "   def change",
        "+    add_index :accounts, :region",
        "   end",
    ]);
    let deleted = patch(&["@@ -1,2 +0,0 @@", "-class X", "-end"]);
    let mut all = facts("db/migrate/1_x.rb", &edited);
    all.extend(facts("db/migrate/2_y.rb", &deleted));
    all.extend(of(&[
        "db/schema.rb",
        "db/structure.sql",
        "app/migrations/__init__.py",
        "migrations/README.md",
        "app/models/migrations_helper.rb",
        "db/migrate_helper.rb",
        "spec/db/migrate/1_x.rb",
    ]));
    assert_eq!(said(&found(&all, &[], true)), []);
}

#[test]
fn the_migrations_switch_leaves_out_migrations_and_nothing_else() {
    let env = patch(&[
        "@@ -1,1 +1,2 @@",
        " x = 1",
        "+key = ENV.fetch(\"MAIL_API_KEY\")",
    ]);
    let mut all = of(&["db/migrate/1_x.rb"]);
    all.extend(facts("app/mailer.rb", &env));
    assert_eq!(
        said(&found(&all, &[], false)),
        [("Set MAIL_API_KEY in production", When::Before)]
    );
}

#[test]
fn an_agent_that_lists_the_migrate_task_names_the_same_step() {
    assert!(rules::same_step(
        RAILS,
        "run `bin/rails db:migrate` once deployed"
    ));
}

#[test]
fn a_migration_named_like_a_test_still_counts() {
    let got = found(
        &of(&["db/migrate/20261223_add_variant_to_ab_test.rb"]),
        &[],
        true,
    );
    assert_eq!(said(&got), [(RAILS, When::Before)]);
    let got = found(&of(&["app/migrations/0003_add_test.py"]), &[], true);
    assert_eq!(said(&got), [(OTHER, When::Before)]);
}
