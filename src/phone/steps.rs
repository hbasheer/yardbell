use super::Push;
use crate::config::PhoneNotifications;
use crate::deploy_steps::{pull_url, DeploySteps, Key, List, Status, When};
use crate::mcp_read::scrubbed;
use crate::state::StateView;
use chrono::{DateTime, Local};

const TITLE: &str = "Deploy steps to do";

fn now_link(base: Option<&str>) -> Option<String> {
    base.map(|base| format!("{base}/ui/now"))
}

fn priority(list: &List) -> u8 {
    match list.counts().1 {
        0 => 3,
        _ => 4,
    }
}

pub fn from_view(steps: &DeploySteps, view: &StateView, now: DateTime<Local>) {
    for pull in view.sessions.iter().filter_map(|s| s.pull.as_ref()) {
        if pull.state != "merged" {
            continue;
        }
        if let Err(e) = steps.merged(&pull.url, "", now) {
            tracing::warn!("{}", e.message());
        }
    }
}

// A merge the view still shows open is about to show as merged, and that alert carries the list.
pub fn to_tell(steps: &DeploySteps, view: &StateView, now: DateTime<Local>) -> Vec<List> {
    let pulls = view.sessions.iter().filter_map(|s| s.pull.as_ref());
    let open: Vec<Key> = pulls
        .filter(|p| p.state == "open")
        .map(|p| pull_url(&p.url))
        .collect();
    let mut untold = steps.due().into_iter().filter(|l| l.alerted.is_empty());
    if untold.any(|l| open.contains(&l.key)) {
        return Vec::new();
    }
    steps.take_alerts(now).unwrap_or_else(|e| {
        tracing::warn!("{}", e.message());
        Vec::new()
    })
}

pub fn to_do(list: &List) -> Option<String> {
    let (open, before) = list.counts();
    let noun = match open {
        0 => return None,
        1 => "step",
        _ => "steps",
    };
    let mut text = format!("{open} deploy {noun} to do");
    if before > 0 {
        text.push_str(&format!(" ({before} before the deploy)"));
    }
    Some(text)
}

pub fn named(list: &List) -> String {
    let url = match &list.key {
        Key::Pull { url } => url.as_str(),
        _ => "",
    };
    let work = &list.work;
    [work.ticket.as_str(), &work.title, url, &work.branch]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default()
        .to_string()
}

pub(super) fn carry(push: &mut Push, list: &List, base: Option<&str>) -> bool {
    let Some(to_do) = to_do(list) else {
        return false;
    };
    push.message.push_str(&format!(". {to_do}"));
    if list.counts().1 > 0 {
        push.priority = 4;
    }
    push.click = now_link(base);
    true
}

pub fn own(settings: &PhoneNotifications, list: &List, base: Option<&str>) -> Option<Push> {
    let to_do = to_do(list)?;
    let message = match list.merged.is_empty() {
        false if settings.deploy_steps || settings.pull_merged => {
            format!("{} merged: {to_do}.", named(list))
        }
        true if settings.deploy_steps => match list.work.branch.as_str() {
            "" => format!("A session ended: {to_do}."),
            branch => format!("The session on {branch} ended: {to_do}."),
        },
        _ => return None,
    };
    Some(Push {
        title: TITLE.into(),
        message,
        tags: vec!["clipboard".into()],
        priority: priority(list),
        click: now_link(base),
    })
}

pub fn live(list: &List, tag: &str, saved: &[String], base: Option<&str>) -> Option<Push> {
    let mut before = list
        .steps
        .iter()
        .filter(|s| s.status == Status::Open && s.when == When::Before);
    let first = &before.next()?.text;
    let rest = match before.count() {
        0 => "is not done".to_string(),
        more => format!("and {more} more are not done"),
    };
    let message = format!("{} is in {tag} and \"{first}\" {rest}.", named(list));
    Some(Push {
        title: TITLE.into(),
        message: scrubbed(&message, saved),
        tags: vec!["warning".into()],
        priority: 4,
        click: now_link(base),
    })
}
