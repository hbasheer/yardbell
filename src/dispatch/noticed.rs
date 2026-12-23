use super::{Change, Dispatch, Heard};
use crate::followups::{self, FollowUps, Listed, Source, Work};
use crate::state::{SessionView, StateView};
use std::sync::Arc;

fn work_of(s: &SessionView) -> Work {
    let ticket = match s.ticket.as_str() {
        "-" => String::new(),
        ticket => ticket.to_string(),
    };
    let label = match (ticket.as_str(), s.branch.as_str()) {
        ("", "" | "-") => String::new(),
        ("", branch) => format!("the branch {branch}"),
        (ticket, _) => ticket.to_string(),
    };
    Work {
        label,
        ticket,
        ticket_url: String::new(),
        branch: s.branch.clone(),
        pull: s.pull.as_ref().map(|p| p.url.clone()).unwrap_or_default(),
        machine: s.machine.clone(),
        path: crate::projects::place(s).to_string(),
    }
}

impl Dispatch {
    pub fn follow_ups(&self) -> &Arc<FollowUps> {
        &self.followups
    }

    // A run reads its own sessions, and an agent that asks something has not ended its turn.
    pub(super) fn take_follow_ups(&self, change: &Change, mut heard: Heard) -> Heard {
        if change.review.is_some() || change.state == "blocked" {
            return heard;
        }
        let Some(turn) = heard.turn.as_mut() else {
            return heard;
        };
        turn.text = crate::deploy_steps::parse::without(&turn.text);
        let Some((texts, rest)) = followups::taken(&turn.text) else {
            return heard;
        };
        let Some(from) = self.started_as(change) else {
            return heard;
        };
        let now = chrono::Local::now();
        let listed: Vec<Listed> = texts
            .into_iter()
            .map(|text| Listed {
                text,
                at: now.to_rfc3339(),
            })
            .collect();
        self.followups.note(&from, None, &listed, now);
        turn.text = rest;
        heard
    }

    fn started_as(&self, change: &Change) -> Option<Source> {
        let chats = self.shared.lock();
        let stored = &chats.get(&change.conversation)?.stored;
        let (machine, name) = (change.machine.as_str(), change.name.as_str());
        let by_a_run = stored.events.iter().any(|e| {
            let session = &e["result"]["session"];
            e["by"] == "pipeline" && session["machine"] == machine && session["name"] == name
        });
        let t = stored.sessions.iter().find(|t| t.is(machine, name))?;
        (!by_a_run).then(|| Source::Session {
            conversation: stored.id.clone(),
            machine: t.machine.clone(),
            name: t.name.clone(),
            since: t.since.clone(),
        })
    }

    // A reviewer's session is no work on the ticket, and a run counts its own.
    pub fn started(&self, machine: &str, name: &str) -> bool {
        let chats = self.shared.lock();
        let mut events = chats.values().flat_map(|c| &c.stored.events);
        events.any(|e| {
            let session = &e["result"]["session"];
            e["tool"] == "start_session"
                && e["by"] != "pipeline"
                && e["review"].is_null()
                && session["machine"] == machine
                && session["name"] == name
        })
    }

    // Whether the session follow-ups come from still goes on, as far as its conversation knows.
    pub fn follows(&self, from: &Source) -> bool {
        let Source::Session {
            conversation,
            machine,
            name,
            since,
        } = from
        else {
            return false;
        };
        let chats = self.shared.lock();
        chats.get(conversation).is_some_and(|c| {
            let mut sessions = c.stored.sessions.iter();
            sessions.any(|t| t.is(machine, name) && t.since == *since && t.last != "ended")
        })
    }

    pub fn session_of<'a>(&self, from: &Source, view: &'a StateView) -> Option<&'a SessionView> {
        let Source::Session { machine, name, .. } = from else {
            return None;
        };
        let live = view
            .sessions
            .iter()
            .find(|s| !s.stale && s.machine == *machine && s.tmux.as_ref() == Some(name))?;
        self.follows(from).then_some(live)
    }

    // Notes what the sessions work on now, so it is still known when they are gone.
    pub fn place_follow_ups(&self, view: &StateView) {
        let open = self.followups.all().into_iter().filter(|f| f.open());
        let works: Vec<(Source, Work)> = open
            .filter_map(|f| {
                let work = work_of(self.session_of(&f.from, view)?);
                Some((f.from, work))
            })
            .collect();
        self.followups.place(&works);
    }
}
