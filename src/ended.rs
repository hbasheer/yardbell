use crate::config::{Config, Machine};
use crate::dispatch::{Change, Dispatch, Heard};
use crate::journal::{Entry, Journal, Who};
use crate::phone::{Phone, Push};
use crate::sessions::Sessions;
use crate::state::{Left, State};
use crate::stop::Stop;
use crate::turns::{self, Turn};
use std::collections::HashSet;
use std::sync::Arc;

// The sessions whose end is a matter for `Ends`, by their ids.
pub fn followed(changes: &[Change]) -> HashSet<String> {
    let ended = changes.iter().filter(|c| c.state == "ended");
    ended.map(|c| format!("{}:{}", c.machine, c.name)).collect()
}

// Tells the conversation, and the phone once, how a session that Dispatch started came to its end.
#[derive(Clone)]
pub struct Ends {
    pub state: State,
    pub dispatch: Arc<Dispatch>,
    pub sessions: Arc<Sessions>,
    pub phone: Arc<Phone>,
    pub stop: Arc<Stop>,
    pub journal: Journal,
}

impl Ends {
    pub async fn report(&self, cfg: &Config, m: &Machine, change: &Change, lines: u32) {
        let (machine, name) = (change.machine.as_str(), change.name.as_str());
        let plain = self.phone.end_of(&format!("{machine}:{name}"));
        let left = self.state.left(machine, name);
        let turn = self.sessions.last_turn(m, name).await;
        let wanted = self.stop.is_on() || self.state.closed_by_hand(machine, name);
        let lost = !wanted
            && match (&left, &turn) {
                (None, _) if change.look => self.sessions.is_gone(m, name).await,
                (Some(left), Ok(turn)) => self.unanswered(cfg, change, left, turn.as_ref()),
                _ => false,
            };
        if !lost {
            if !change.look {
                let screen = self.sessions.read(m, name, lines).await;
                let heard = Heard {
                    turn: turn.ok().flatten(),
                    screen: screen.unwrap_or_default(),
                };
                self.dispatch.report(change, heard);
            }
            self.phone.inbox.add(plain.as_slice());
            return;
        }
        let screen = left.as_ref().map_or("", |l| l.seen.screen.as_str());
        self.dispatch.report_lost(change, screen);
        let text = format!("{name} on {machine} ended without a result");
        let entry = Entry::by(Who::Yardbell, "session.stuck", text)
            .session(machine, name)
            .conversation(&change.conversation)
            .why("no_result");
        self.journal.record(entry);
        let push = match cfg.phone_notifications.session_stuck {
            true => Some(self.push(cfg, change, left.as_ref())),
            false => plain,
        };
        self.phone.inbox.add(push.as_slice());
    }

    fn unanswered(&self, cfg: &Config, change: &Change, left: &Left, turn: Option<&Turn>) -> bool {
        let reports = cfg.agent(&left.agent).and_then(|a| turns::flag(&a));
        crate::detect::knows_input(&left.agent)
            && self
                .dispatch
                .is_unanswered(change, left, reports.is_some(), turn)
    }

    fn push(&self, cfg: &Config, change: &Change, left: Option<&Left>) -> Push {
        let what = left.map_or(change.name.as_str(), |l| l.folder.as_str());
        let agent = left.and_then(|l| cfg.agent(&l.agent));
        let on = match agent {
            Some(agent) => format!("{} on {}", agent.display(), change.machine),
            None => format!("On {}", change.machine),
        };
        Push {
            title: format!("{what} ended without a result"),
            message: on,
            tags: vec!["warning".into()],
            priority: 4,
            click: crate::phone::base_url(cfg)
                .map(|base| format!("{base}/dispatch?c={}", change.conversation)),
        }
    }
}
