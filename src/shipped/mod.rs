mod says;
#[cfg(test)]
mod tests;

pub use says::sentence;

use crate::config::{Config, Machine};
use crate::deploy_steps::capture::pull_work;
use crate::deploy_steps::{pull_url, DeploySteps, Stage};
use crate::journal::pulls as lines;
use crate::journal::read::time;
use crate::journal::{stamp, Entry, PullNote};
use crate::pipeline::record::{PrRef, Run};
use crate::pulls::merged::{Live, Merge};
use crate::pulls::risk::Level;
use crate::pulls::{accesses_for, Ci, GitLabAccess, Mergeable, PullView};
use crate::secrets::Secrets;
use crate::snapshot::Activity;
use crate::web::AppState;
use chrono::{DateTime, Duration, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::task::JoinHandle;

const ROUND: std::time::Duration = std::time::Duration::from_secs(60);
// A merge that nobody found by then is not looked for any longer, and neither is its release.
const DAYS: i64 = 30;
const ASKED_PER_ROUND: usize = 5;
const HEARD_PER_ROUND: usize = 3;
// A pull request with deploy steps to do is asked about this often, so they come due soon after
// its merge.
const STEPS_MINUTES: i64 = 5;

// What is kept of a pull request when its session and its folder may be gone, so that its merge
// and the release that has it can still be found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pull: PullNote,
    machine: String,
    session: String,
    branch: String,
    state: String,
    review: String,
    ci: Ci,
    ready: bool,
    head: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    risk: Option<Level>,
    // The last time a session was on its branch, give or take a few minutes.
    seen: String,
    // When it went from open to merged before the eyes of Yardbell.
    noticed: String,
    // The last time its forge was asked: whether it was merged, then whether it was released.
    asked: String,
    // One sentence on what it changes, and the commit it was said about.
    says: String,
    says_of: String,
    merged: String,
    commit: String,
    logged: bool,
    release: String,
    looked: String,
    // The head its deploy steps were read at. Pulls drops its own record of one without a session
    // at its next round, and on a restart, so without this a merged head is read at every ask.
    steps_read: String,
}

// An open pull request that no session works on any more. What its checks and its reviewers said
// is not known any longer.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub pull: PullNote,
    pub machine: String,
    pub branch: String,
    pub seen: String,
}

// A pull request with a session on its branch, as it was read last.
#[derive(Debug, Clone, Default)]
struct Sight {
    machine: String,
    session: String,
    branch: String,
    idle: bool,
    created: String,
    approvers: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Steps {
    pub to_do: bool,
    pub before: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ask {
    Merge,
    Live,
}

// Nothing is left to wait for but somebody's yes.
fn ready(p: &PullView) -> bool {
    p.state == "open"
        && !p.draft
        && matches!(p.ci, Ci::Passing | Ci::None)
        && p.mergeable != Mergeable::Conflicting
        && p.review != "changes_requested"
}

fn within(at: &str, now: DateTime<Local>, age: Duration) -> bool {
    time(at).is_some_and(|at| now.fixed_offset() - at < age)
}

// Soon at first, then rarely: what has not happened after a day can wait a few hours more.
fn due(asked: &str, since: &str, first: Duration, now: DateTime<Local>) -> bool {
    let young = time(since).is_some_and(|since| now.fixed_offset() - since < Duration::days(1));
    every(
        asked,
        since,
        first,
        Duration::hours(if young { 1 } else { 6 }),
        now,
    )
}

fn every(asked: &str, since: &str, first: Duration, then: Duration, now: DateTime<Local>) -> bool {
    let (now, since) = (now.fixed_offset(), time(since));
    let Some(asked) = time(asked).filter(|asked| since.is_none_or(|since| *asked >= since)) else {
        return since.is_none_or(|since| now - since >= first);
    };
    now - asked >= then
}

impl Known {
    // One that a run opened, which may never have had a session on its branch.
    fn of_run(run: &Run) -> Option<Known> {
        let pull = PullNote::at(&run.pull.as_ref()?.url)?;
        let last = run.history.last().map_or(&run.started, |e| &e.at);
        Some(Known {
            pull,
            machine: run.place.machine.clone(),
            branch: run.place.branch.clone(),
            state: "open".into(),
            seen: last.clone(),
            ..Known::default()
        })
    }

    // What changed since it was seen last, in the words of the log.
    fn see(&mut self, p: &PullView, at: &Sight, now: DateTime<Local>) -> Vec<Entry> {
        let before = std::mem::take(self);
        let was_open = before.state == "open";
        let new = before.state.is_empty() && within(&at.created, now, Duration::hours(1));
        let merged = p.state == "merged" && before.state != "merged";
        *self = Known {
            pull: p.into(),
            machine: at.machine.clone(),
            session: match at.session.as_str() {
                "" => before.session.clone(),
                session => session.to_string(),
            },
            branch: at.branch.clone(),
            state: p.state.clone(),
            review: p.review.clone(),
            ci: p.ci,
            ready: ready(p),
            head: p.head.clone(),
            risk: p.risk.as_ref().map(|r| r.level).or(before.risk),
            seen: match within(&before.seen, now, Duration::minutes(5)) {
                true => before.seen.clone(),
                false => stamp(now),
            },
            noticed: match merged && was_open {
                true => stamp(now),
                false => before.noticed.clone(),
            },
            ..before.clone()
        };
        let entries = match p.state.as_str() {
            "open" if was_open || new => self.went_on(&before, new, at),
            "closed" if was_open => vec![lines::closed(&self.pull)],
            _ => Vec::new(),
        };
        entries.into_iter().map(|e| self.at(e)).collect()
    }

    fn went_on(&self, before: &Known, new: bool, at: &Sight) -> Vec<Entry> {
        let pull = &self.pull;
        let moved = self.head != before.head;
        let settled = matches!(self.ci, Ci::Passing | Ci::Failing);
        let checked = !new && settled && (moved || self.ci != before.ci);
        let reviewed = !new && self.review != before.review;
        [
            new.then(|| lines::opened(pull)),
            checked.then(|| lines::checked(pull, self.ci == Ci::Passing)),
            (reviewed && self.review == "approved").then(|| lines::approved(pull, &at.approvers)),
            (reviewed && self.review == "changes_requested").then(|| lines::sent_back(pull)),
            (self.ready && (moved || !before.ready)).then(|| lines::ready(pull)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn at(&self, entry: Entry) -> Entry {
        Entry {
            risk: self.risk,
            ..entry
                .session(&self.machine, &self.session)
                .branch(&self.branch)
                .commit(&self.head)
        }
    }

    #[cfg(test)]
    fn asks(&self, here: bool, now: DateTime<Local>) -> Option<Ask> {
        self.asks_with(here, Steps::default(), now)
    }

    // Nobody else looks at an open one without a session. A merged one is asked about until its
    // forge has told when it was merged, and then until a release has it. Deploy steps to do keep
    // it asked about every few minutes, closed too and past the 30 days, so a merge or a reopen
    // is learned soon.
    fn asks_with(&self, here: bool, steps: Steps, now: DateTime<Local>) -> Option<Ask> {
        let minutes = Duration::minutes;
        let soon = |since: &str, first: Duration| match steps.to_do {
            true => {
                let often = minutes(STEPS_MINUTES);
                every(&self.asked, since, first.min(often), often, now)
            }
            false => due(&self.asked, since, first, now),
        };
        let (ask, then) = match self.state.as_str() {
            "open" => (Ask::Merge, !here && soon(&self.seen, minutes(10))),
            "closed" if steps.to_do => (Ask::Merge, !here && soon(&self.seen, minutes(10))),
            "merged" if self.merged.is_empty() => (Ask::Merge, soon(&self.noticed, minutes(1))),
            "merged" => (
                Ask::Live,
                !self.commit.is_empty()
                    && self.release.is_empty()
                    && (steps.before || within(&self.merged, now, Duration::days(DAYS)))
                    && due(&self.asked, &self.merged, minutes(10), now),
            ),
            _ => return None,
        };
        then.then_some(ask)
    }

    fn steps_of(&self, store: &DeploySteps) -> Steps {
        let Some(list) = store.list_of(&pull_url(&self.pull.url)) else {
            return Steps::default();
        };
        Steps {
            to_do: list.needs_you(),
            before: list.counts().1 > 0,
        }
    }

    fn still_wanted(&self, now: DateTime<Local>) -> bool {
        let days = Duration::days(DAYS);
        within(&self.seen, now, days) || within(&self.merged, now, days)
    }

    fn learned(&mut self, merge: Merge) {
        if !merge.title.is_empty() {
            self.pull.title = merge.title;
        }
        if !merge.head.is_empty() {
            self.head = merge.head;
        }
        self.state = merge.state;
        if self.state == "merged" {
            self.merged = merge.at;
            self.commit = merge.commit;
            self.asked = String::new();
        }
    }
}

// The pull requests Yardbell has seen, by address, in a file of its own.
pub struct Shipped {
    file: PathBuf,
    written: Vec<u8>,
    known: BTreeMap<String, Known>,
}

fn read_known(file: &Path) -> Result<BTreeMap<String, Known>, String> {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.to_string()),
    }
}

impl Shipped {
    pub fn load(file: PathBuf) -> Shipped {
        let known = read_known(&file).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read {}; merges without a session are looked for afresh", file.display());
            BTreeMap::new()
        });
        Shipped {
            file,
            written: Vec::new(),
            known,
        }
    }

    fn save(&mut self) {
        let bytes = serde_json::to_vec_pretty(&self.known).unwrap_or_default();
        if self.written == bytes {
            return;
        }
        match crate::dispatch::write_private(&self.file, &bytes) {
            Ok(()) => self.written = bytes,
            Err(e) => tracing::warn!(error = %e, "could not save {}", self.file.display()),
        }
    }

    pub fn start_loop(mut self, app: Arc<AppState>) -> JoinHandle<()> {
        self.tell_left(&app, Local::now());
        tokio::spawn(async move {
            // By then the machines and their pull requests have been read once.
            let first = tokio::time::Instant::now() + ROUND;
            let mut every = tokio::time::interval_at(first, ROUND);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                self.round(&app, Local::now()).await;
            }
        })
    }

    pub async fn round(&mut self, app: &AppState, now: DateTime<Local>) {
        let Ok(cfg) = app.config() else {
            return;
        };
        if !cfg.pull_requests.enabled {
            return;
        }
        let sights = sights(app, &cfg);
        for (url, (pull, at)) in &sights {
            let known = self.known.entry(url.clone()).or_default();
            for entry in known.see(pull, at, now) {
                let opened = entry.what == "pull.opened";
                // A run that opened it has said so.
                if !opened || !logged(app, url, &["pull.opened"], now - Duration::hours(2)).await {
                    app.journal.record(entry);
                }
            }
        }
        for known in app.pipelines.runs().iter().filter_map(Known::of_run) {
            self.known.entry(known.pull.url.clone()).or_insert(known);
        }
        let store = &app.deploy_steps;
        self.known.retain(|url, k| {
            sights.contains_key(url) || k.still_wanted(now) || k.steps_of(store).to_do
        });
        if !app.stop.is_on() {
            self.hear(app, &cfg, &sights).await;
            self.ask(app, &cfg, &sights, now).await;
        }
        self.settle(app, now);
        self.tell_left(app, now);
        self.save();
    }

    fn tell_left(&self, app: &AppState, now: DateTime<Local>) {
        // A merge whose line a delete took is not asked about, so its record may still say open.
        let deleted = |url: &str| app.journal.merge_deleted(url, now);
        let open = self
            .known
            .iter()
            .filter(|(url, k)| k.state == "open" && !deleted(url));
        let left = open.map(|(_, k)| Left {
            pull: k.pull.clone(),
            machine: k.machine.clone(),
            branch: k.branch.clone(),
            seen: k.seen.clone(),
        });
        app.state.set_left_pulls(left.collect());
        let fates = self.known.iter().map(|(url, k)| {
            let fate = match deleted(url) {
                true => "merged".to_string(),
                false => k.state.clone(),
            };
            (url.clone(), fate)
        });
        app.state.set_pull_fates(fates.collect());
    }

    // A merge whose line a delete took is never asked about, so its record may still say open.
    fn settle(&self, app: &AppState, now: DateTime<Local>) {
        let store = &app.deploy_steps;
        for (url, known) in &self.known {
            let Some(list) = store.list_of(&pull_url(url)) else {
                continue;
            };
            let merged = known.state == "merged" || app.journal.merge_deleted(url, now);
            let settled = match known.state.as_str() {
                _ if merged => match list.merged.is_empty() {
                    true => store.merged(url, &known.merged, now),
                    false => Ok(()),
                },
                "closed" if list.closed.is_empty() && list.merged.is_empty() => {
                    store.closed(url, now)
                }
                "open" if list.stage() == Stage::SetAside => store.reopened(url, now),
                _ => Ok(()),
            };
            if let Err(e) = settled {
                tracing::warn!("{}", e.message());
            }
        }
        self.to_new_pulls_of_closed_ones(store, now);
    }

    fn to_new_pulls_of_closed_ones(&self, store: &DeploySteps, now: DateTime<Local>) {
        let place = |url: &str| {
            PrRef::parse(url).map(|pr| (pr.host.to_lowercase(), pr.project.to_lowercase()))
        };
        for (url, known) in &self.known {
            let aside = store.list_of(&pull_url(url));
            let Some(list) = aside.filter(|l| l.stage() == Stage::SetAside && l.needs_you()) else {
                continue;
            };
            let branch = match known.branch.as_str() {
                "" => list.work.branch.as_str(),
                branch => branch,
            };
            let mut open = self.known.iter().filter(|(other, k)| {
                k.state == "open"
                    && *other != url
                    && !branch.is_empty()
                    && k.branch == branch
                    && place(other).is_some_and(|at| place(url) == Some(at))
            });
            let Some((new, k)) = open.next() else {
                continue;
            };
            let work = pull_work(new, &k.pull.title, &k.branch, None);
            if let Err(e) = store.joined(&list.key, &pull_url(new), &work, now) {
                tracing::warn!("{}", e.message());
            }
        }
    }

    // What the session said last is read once for each commit, when its agent is done with it.
    async fn hear(&mut self, app: &AppState, cfg: &Config, sights: &Sights) {
        let mut heard = 0;
        for (url, (pull, at)) in sights {
            let Some(known) = self.known.get_mut(url).filter(|k| k.says_of != pull.head) else {
                continue;
            };
            let Some(m) = cfg.machine(&at.machine).filter(|_| at.idle) else {
                continue;
            };
            let turn = app.sessions.turn(m, &at.session).await;
            if let Some(said) = turn.and_then(|t| sentence(&t.text)) {
                known.says = said;
            }
            known.says_of = pull.head.clone();
            heard += 1;
            if heard == HEARD_PER_ROUND {
                return;
            }
        }
    }

    async fn ask(&mut self, app: &AppState, cfg: &Config, sights: &Sights, now: DateTime<Local>) {
        let asking = self.known.iter().filter_map(|(url, known)| {
            let steps = known.steps_of(&app.deploy_steps);
            let ask = known.asks_with(sights.contains_key(url), steps, now)?;
            // A delete took its merge line, and what the forge says would log the merge again.
            if app.journal.merge_deleted(url, now) {
                return None;
            }
            let m = asking_machine(app, cfg, &known.machine)?;
            Some((ask, m, PrRef::parse(url)?, url.clone()))
        });
        let asking: Vec<_> = asking.take(ASKED_PER_ROUND).collect();
        if asking.is_empty() {
            return;
        }
        let secrets = Secrets::for_config(&app.cfg_path).map_err(|e| e.to_string());
        let hosts = match cfg.pull_requests.use_gitlab {
            true => accesses_for(cfg, &secrets),
            false => Vec::new(),
        };
        let forge = Forge { app, cfg, hosts };
        for (ask, m, pr, url) in asking {
            let Some(known) = self.known.get_mut(&url) else {
                continue;
            };
            known.asked = stamp(now);
            match ask {
                Ask::Merge => forge.ask_merge(m, &pr, known, now).await,
                Ask::Live => forge.ask_live(m, &pr, known, now).await,
            }
            forge.read_steps(m, &pr, &url, known, now).await;
        }
    }
}

// Its own machine, or another one while that is off: the address is enough to ask.
fn asking_machine<'a>(app: &AppState, cfg: &'a Config, name: &str) -> Option<&'a Machine> {
    let up = |m: &&Machine| app.state.status(&m.name).is_some_and(|s| s.up);
    let own = cfg.machine(name).filter(up);
    own.or_else(|| cfg.machines.iter().find(up))
}

struct Forge<'a> {
    app: &'a AppState,
    cfg: &'a Config,
    hosts: Vec<GitLabAccess>,
}

impl Forge<'_> {
    async fn ask_merge(&self, m: &Machine, pr: &PrRef, known: &mut Known, now: DateTime<Local>) {
        let was_open = known.state == "open";
        match self.app.pulls.merge_of(self.cfg, &self.hosts, m, pr).await {
            Ok(merge) => known.learned(merge),
            Err(why) => tracing::debug!("whether {} was merged could not be read: {why}", pr.url),
        }
        if known.state == "closed" && was_open {
            let closed = known.at(lines::closed(&known.pull));
            self.app.journal.record(closed);
        }
        // One that was merged before the eyes of Yardbell is logged even when its forge does not
        // tell more about it.
        if known.state == "merged" && !(known.merged.is_empty() && known.noticed.is_empty()) {
            tell(self.app, known, now).await;
        }
    }

    async fn ask_live(&self, m: &Machine, pr: &PrRef, known: &mut Known, now: DateTime<Local>) {
        let merge = Merge {
            at: known.merged.clone(),
            commit: known.commit.clone(),
            ..Merge::default()
        };
        let pulls = &self.app.pulls;
        let found = pulls.release_with(self.cfg, &self.hosts, m, pr, &merge, &known.looked);
        match found.await {
            Ok(Live::In(release)) => {
                let live = lines::live(&known.pull, &known.merged, &release);
                self.app
                    .journal
                    .record(known.at(live).commit(&known.commit));
                self.tell_live(&known.pull.url, &release, now);
                known.release = release;
            }
            Ok(Live::NotYet(looked)) => known.looked = looked,
            Err(why) => tracing::debug!("the releases for {} could not be read: {why}", pr.url),
        }
    }

    // A head pushed after its session ended, or merged before a round read it, is read once by
    // the address of its pull request.
    async fn read_steps(
        &self,
        m: &Machine,
        pr: &PrRef,
        url: &str,
        known: &mut Known,
        now: DateTime<Local>,
    ) {
        let pulls = &self.app.pulls;
        let young = within(&known.merged, now, Duration::days(1));
        let unread =
            known.steps_read != known.head && pulls.steps_unread(self.cfg, url, &known.head);
        if known.state != "merged" || known.head.is_empty() || !young || !unread {
            return;
        }
        let found = match pulls.found_at(self.cfg, &self.hosts, m, pr).await {
            Ok(found) => found,
            Err(why) => return tracing::debug!("the deploy steps of {url} were not read: {why}"),
        };
        let tickets = self.cfg.ticket_regex();
        let work = pull_work(url, &known.pull.title, &known.branch, tickets.as_ref());
        let store = &self.app.deploy_steps;
        match store.suggested(&pull_url(url), &work, &found, &known.head, now) {
            Ok(_) => {
                pulls.note_steps_read(url, &known.head);
                known.steps_read = known.head.clone();
            }
            Err(e) => tracing::warn!("{}", e.message()),
        }
    }

    fn tell_live(&self, url: &str, release: &str, now: DateTime<Local>) {
        if !self.cfg.phone_notifications.deploy_steps {
            return;
        }
        let list = match self.app.deploy_steps.take_live_alert(url, release, now) {
            Ok(Some(list)) => list,
            Ok(None) => return,
            Err(e) => return tracing::warn!("{}", e.message()),
        };
        let saved = crate::mcp_read::saved_values(self.app);
        let base = crate::phone::base_url(self.cfg);
        let push = crate::phone::steps::live(&list, release, &saved, base.as_deref());
        self.app.phone.inbox.add(push.as_slice());
    }
}

const MERGES: [&str; 2] = ["pull.merged", "pull.auto_merged"];

// A merge by a tap or a rule in Yardbell is in the log already, then only what the forge knows is
// added.
async fn tell(app: &AppState, known: &mut Known, now: DateTime<Local>) {
    let at = time(&known.merged).map_or(now, |at| at.with_timezone(&Local));
    if now - at >= Duration::days(DAYS) {
        return;
    }
    if !known.logged && !logged(app, &known.pull.url, &MERGES, at - Duration::hours(1)).await {
        let approved = known.review == "approved";
        let merged = lines::merged_outside(&known.pull, approved, &known.merged, now);
        let old = now - at >= Duration::days(1);
        app.journal.record(known.at(merged).quiet(old));
    }
    known.logged = true;
    if known.merged.is_empty() {
        return;
    }
    let runs = app.pipelines.runs();
    let run = runs.iter().find(|r| r.pull_url() == Some(&known.pull.url));
    let changes = run.and_then(|r| sentence(&crate::journal::runs::changes(r)));
    let landed = lines::landed(&known.pull, &known.merged, &known.commit)
        .outside(changes.as_ref().unwrap_or(&known.says).as_str());
    let landed = known.at(landed).commit(&known.commit);
    app.journal.record(match run {
        Some(run) => landed.run(&run.id, &run.pipeline),
        None => landed,
    });
}

// Whether the log has one of these entries for the pull request already.
async fn logged(
    app: &AppState,
    url: &str,
    what: &'static [&'static str],
    from: DateTime<Local>,
) -> bool {
    let (journal, url) = (app.journal.clone(), url.to_string());
    tokio::task::spawn_blocking(move || {
        journal.flush();
        journal.since(from).iter().any(|e| {
            what.contains(&e.what.as_str()) && e.pull.as_ref().is_some_and(|p| p.url == url)
        })
    })
    .await
    .unwrap_or(false)
}

type Sights = BTreeMap<String, (PullView, Sight)>;

fn sights(app: &AppState, cfg: &Config) -> Sights {
    let targets = crate::pulls::targets(cfg, &app.state);
    let mut sights = Sights::new();
    for (key, pull) in app.state.pulls() {
        let target = targets.iter().find(|t| t.key() == key);
        let session = target.and_then(|t| t.sessions.first().cloned());
        let idle = app.state.snapshot(&key.0).is_some_and(|snap| {
            snap.sessions
                .iter()
                .any(|s| session.is_some() && s.tmux == session && s.activity == Activity::Idle)
        });
        let told = sights.get(&pull.url);
        if told.is_some_and(|(_, at)| !at.session.is_empty()) {
            continue;
        }
        let whole = app.pulls.pull(&key);
        let at = Sight {
            session: session.unwrap_or_default(),
            idle,
            created: whole.as_ref().map_or(String::new(), |p| p.created.clone()),
            approvers: whole.map_or(Vec::new(), |p| p.approvers),
            machine: key.0,
            branch: key.2,
        };
        sights.insert(pull.url.clone(), (pull, at));
    }
    sights
}
