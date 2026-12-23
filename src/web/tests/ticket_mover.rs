use super::activity::{logged, one};
use super::followups::run_lists;
use super::*;
use crate::pipeline::forge::Forge;
use crate::pipeline::record::{Fate, PullRef, RunState};
use crate::pipeline::run::{Live, World};
use std::collections::BTreeMap;
use std::sync::Mutex;

const STATES: [(&str, &str); 6] = [
    ("Todo", "unstarted"),
    ("In Progress", "started"),
    ("Ready for Review", "started"),
    ("Ready For Deploy", "started"),
    ("Done", "completed"),
    ("Canceled", "canceled"),
];
const PULL: &str = "https://github.com/acme/app/pull/12";

// Stands in for Linear: who each ticket is assigned to, and the state it is in.
#[derive(Default)]
struct Board {
    tickets: BTreeMap<String, (String, String)>,
    moves: Vec<String>,
    asked: Vec<String>,
    fails: bool,
}

fn state(name: &str) -> Value {
    let at = STATES.iter().position(|s| s.0 == name).unwrap();
    json!({ "id": name, "name": name, "type": STATES[at].1, "position": at })
}

impl Board {
    fn answer(&mut self, body: &Value) -> Value {
        let id = body["variables"]["id"].as_str().unwrap().to_string();
        self.asked.push(id.clone());
        if self.fails {
            return json!({ "errors": [{ "message": "try again later" }] });
        }
        let Some((who, now)) = self.tickets.get_mut(&id) else {
            return json!({ "errors": [{ "message": "Entity not found: Issue" }] });
        };
        if let Some(to) = body["variables"]["state"].as_str() {
            *now = to.to_string();
            self.moves.push(format!("{id} to {to}"));
            return json!({ "data": { "issueUpdate": { "success": true } } });
        }
        let states: Vec<Value> = STATES.iter().map(|s| state(s.0)).collect();
        json!({ "data": { "viewer": { "id": "me" }, "issue": {
            "id": id,
            "identifier": id,
            "assignee": (!who.is_empty()).then(|| json!({ "id": who })),
            "state": state(now),
            "team": { "name": "Commslayer", "states": { "nodes": states } },
        } } })
    }
}

struct Mover {
    r: Rig,
    c: String,
    forge: Arc<Forge>,
    board: Arc<Mutex<Board>>,
}

async fn mover(tickets: &[(&str, &str, &str)]) -> Mover {
    let r = rig();
    let c = cookie(&r.app).await;
    let mut board = Board::default();
    for (id, who, now) in tickets {
        let at = (who.to_string(), now.to_string());
        board.tickets.insert(id.to_string(), at);
    }
    let board = Arc::new(Mutex::new(board));
    let answers = board.clone();
    let app = axum::Router::new().fallback(move |Json(body): Json<Value>| {
        let reply = answers.lock().unwrap().answer(&body).to_string();
        async move { reply }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let url = format!("http://{addr}/graphql");
    r.app
        .pipelines
        .use_linear(crate::pipeline::linear::Linear::with_url(&url));
    let mut secrets = r.app.secrets().unwrap();
    secrets
        .set("linear", "lin_api_test_key", chrono::Utc::now())
        .unwrap();
    secrets.save().unwrap();
    let ssh = Ssh::new(r._dir.path().join("state"));
    let forge = Arc::new(Forge::new(r.fake.clone(), ssh));
    Mover { r, c, forge, board }
}

// With the switch on since before anything in the test happened.
async fn moving(tickets: &[(&str, &str, &str)]) -> Mover {
    let m = mover(tickets).await;
    m.settings(json!({ "move_tickets": true })).await;
    assert!(m.round(0).await.is_empty());
    m
}

impl Mover {
    async fn settings(&self, change: Value) -> (StatusCode, Value) {
        step_post(&self.r, &self.c, "/api/settings/linear", change).await
    }

    async fn shown(&self) -> Value {
        let req = Request::get("/api/settings")
            .header(header::COOKIE, &self.c)
            .body(Body::empty())
            .unwrap();
        let (_, _, text) = send(&self.r.app, req).await;
        serde_json::from_str::<Value>(&text).unwrap()["linear"].clone()
    }

    // What moved in Linear in the round of this minute.
    async fn round(&self, minute: i64) -> Vec<String> {
        let now = chrono::Local::now().timestamp() + minute * 60;
        crate::web::ticket_mover::round(&self.r.app, &self.forge, now).await;
        std::mem::take(&mut self.board.lock().unwrap().moves)
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.board.lock().unwrap().asked)
    }

    fn put(&self, ticket: &str, state: &str) {
        let mut board = self.board.lock().unwrap();
        board.tickets.get_mut(ticket).unwrap().1 = state.into();
    }

    fn works_on(&self, ticket: &str) -> String {
        let id = run_lists(&self.r, &[]);
        self.change(&id, |run| {
            run.subject.ticket.as_mut().unwrap().id = ticket.into();
            run.state_of("implement").session = "hp-12".into();
        });
        id
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut crate::pipeline::record::Run)) {
        let mut run = self.r.app.pipelines.run(id).unwrap();
        change(&mut run);
        self.r.app.pipelines.put(run);
    }

    // The session hp-eng-1301 shows this pull request on its branch.
    fn shows(&self, state: &str, draft: bool) {
        let pull = crate::pulls::PullView {
            forge: "github".into(),
            url: PULL.into(),
            state: state.into(),
            draft,
            ..merge_request("abc")
        };
        let key = ("hp", "/r/slots/slot2", "eng-1301-inbox");
        let key = (key.0.into(), key.1.into(), key.2.into());
        self.r.app.state.set_pulls([(key, pull)].into());
    }
}

fn opened(run: &mut crate::pipeline::record::Run) {
    run.pull = Some(PullRef {
        url: PULL.into(),
        number: 12,
    });
}

#[tokio::test]
async fn nothing_moves_and_nothing_is_asked_while_the_switch_is_off() {
    let m = mover(&[("COM-12", "me", "Todo")]).await;
    assert_eq!(m.shown().await["move_tickets"], false);
    m.works_on("COM-12");
    assert!(m.round(1).await.is_empty());
    assert!(m.asked().is_empty());
    let (status, body) = m.settings(json!({ "move_tickets": true })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(m.round(2).await.is_empty(), "it was there before");
    assert!(m.asked().is_empty());
}

#[tokio::test]
async fn a_runs_ticket_follows_its_work_once_for_each_moment() {
    let m = moving(&[("COM-12", "", "Todo")]).await;
    let id = m.works_on("COM-12");
    assert_eq!(m.round(1).await, ["COM-12 to In Progress"]);
    m.change(&id, opened);
    for (state, draft, then) in [
        ("open", true, &[][..]),
        ("open", false, &["COM-12 to Ready for Review"]),
        ("merged", false, &["COM-12 to Ready For Deploy"]),
    ] {
        m.shows(state, draft);
        assert_eq!(m.round(2).await, then, "{state}");
        m.asked();
        assert!(m.round(3).await.is_empty());
        assert!(m.asked().is_empty(), "{state} was told already");
    }
}

#[tokio::test]
async fn a_run_moves_its_ticket_once_its_agent_started() {
    let m = moving(&[("COM-12", "", "Todo")]).await;
    let id = m.works_on("COM-12");
    for (minute, runs, why) in [(1, 0, "in line"), (2, 1, "held before its agent")] {
        m.change(&id, |run| {
            let st = run.state_of("implement");
            st.runs = runs;
            st.session.clear();
        });
        assert!(m.round(minute).await.is_empty(), "{why}");
    }
    m.change(&id, |run| {
        run.state_of("implement").session = "hp-12".into()
    });
    assert_eq!(m.round(3).await, ["COM-12 to In Progress"]);
}

#[tokio::test]
async fn a_sessions_ticket_moves_only_when_it_is_assigned_to_the_person() {
    for (who, then) in [
        ("me", &["ENG-1301 to Ready for Review"][..]),
        ("somebody", &[]),
        ("", &[]),
    ] {
        let m = moving(&[("ENG-1301", who, "In Progress")]).await;
        m.shows("open", false);
        assert_eq!(m.round(1).await, then, "{who}");
        m.asked();
        m.round(2).await;
        assert!(m.asked().is_empty(), "{who}");
    }
}

#[tokio::test]
async fn a_branch_that_names_no_ticket_is_left_quietly() {
    let m = moving(&[]).await;
    m.shows("open", false);
    assert!(m.round(1).await.is_empty());
    assert_eq!(m.asked(), ["ENG-1301"]);
    m.shows("merged", false);
    assert!(m.round(2).await.is_empty());
    assert!(m.asked().is_empty());
    assert_eq!(m.shown().await["problem"], "");
}

#[tokio::test]
async fn a_ticket_that_is_over_or_further_stays() {
    for now in ["Done", "Canceled", "Ready For Deploy"] {
        let m = moving(&[("COM-12", "me", now)]).await;
        m.works_on("COM-12");
        assert!(m.round(1).await.is_empty(), "{now}");
    }
}

#[tokio::test]
async fn a_ticket_that_a_person_moved_stays_until_yardbell_starts_new_work_on_it() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    let first = m.works_on("COM-12");
    assert_eq!(m.round(1).await, ["COM-12 to In Progress"]);
    m.put("COM-12", "Todo");
    m.change(&first, opened);
    for (minute, state) in [(2, "open"), (3, "merged")] {
        m.shows(state, false);
        assert!(m.round(minute).await.is_empty(), "{state}");
    }
    m.change(&first, |run| run.state = RunState::Done);
    m.works_on("COM-12");
    assert_eq!(m.round(4).await, ["COM-12 to In Progress"]);
    assert!(m.round(5).await.is_empty(), "the merge was before that");
}

#[tokio::test]
async fn the_run_that_started_last_counts_whatever_the_ids_of_runs_are() {
    let before = [
        ("merged", "COM-12 to Ready For Deploy"),
        ("open", "COM-12 to Ready for Review"),
    ];
    for (pull, moved) in before {
        let m = moving(&[("COM-12", "me", "Todo")]).await;
        let id = m.works_on("COM-12");
        let mut old = m.r.app.pipelines.run(&id).unwrap();
        m.change(&id, |run| run.subject.ticket = None);
        let last = "z".repeat(id.len());
        old.id.clone_from(&last);
        let hour_ago = chrono::Utc::now() - chrono::Duration::hours(1);
        let far_east = chrono::FixedOffset::east_opt(14 * 3600).unwrap();
        old.started = hour_ago.with_timezone(&far_east).to_rfc3339();
        opened(&mut old);
        m.r.app.pipelines.put(old);
        m.shows(pull, false);
        assert_eq!(m.round(1).await, [moved]);
        m.put("COM-12", "Todo");
        m.shows("merged", false);
        m.change(&last, |run| run.state = RunState::Done);
        m.works_on("COM-12");
        assert_eq!(m.round(2).await, ["COM-12 to In Progress"], "{pull}");
        assert!(m.round(3).await.is_empty(), "{pull}: merged before that");
    }
}

#[tokio::test]
async fn what_was_due_during_the_emergency_stop_is_done_after_it() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    m.r.app.stop.set("", chrono::Local::now()).unwrap();
    m.works_on("COM-12");
    assert!(m.round(1).await.is_empty());
    assert!(m.asked().is_empty());
    m.r.app.stop.clear().unwrap();
    assert_eq!(m.round(2).await, ["COM-12 to In Progress"]);
}

#[tokio::test]
async fn an_error_ends_the_round_and_its_ticket_rests() {
    let m = moving(&[("COM-12", "", "Todo"), ("COM-13", "", "Todo")]).await;
    m.works_on("COM-12");
    m.works_on("COM-13");
    m.board.lock().unwrap().fails = true;
    assert!(m.round(1).await.is_empty());
    assert_eq!(m.asked(), ["COM-12"]);
    let problem = m.shown().await["problem"].to_string();
    assert!(problem.contains("try again later"), "{problem}");
    m.board.lock().unwrap().fails = false;
    assert_eq!(m.round(2).await, ["COM-13 to In Progress"]);
    assert_eq!(m.shown().await["problem"], "");
    assert!(m.round(5).await.is_empty());
    assert_eq!(m.round(12).await, ["COM-12 to In Progress"]);
}

#[tokio::test]
async fn one_round_moves_a_few_tickets_and_the_next_one_the_rest() {
    let ids = ["COM-21", "COM-22", "COM-23", "COM-24", "COM-25", "COM-26"];
    let all: Vec<_> = ids.iter().map(|id| (*id, "", "Todo")).collect();
    let m = moving(&all).await;
    ids.iter().for_each(|id| {
        m.works_on(id);
    });
    assert_eq!(m.round(1).await.len(), 4);
    assert_eq!(m.round(2).await.len(), 2);
}

#[tokio::test]
async fn a_state_that_the_team_does_not_have_is_named_in_settings() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    m.settings(json!({ "started": " Doing " })).await;
    m.works_on("COM-12");
    assert!(m.round(1).await.is_empty());
    let shown = m.shown().await;
    assert_eq!(shown["names"]["started"], "Doing");
    let missing = json!([{ "team": "Commslayer", "state": "Doing" }]);
    assert_eq!(shown["missing"], missing, "{shown}");
    m.asked();
    m.round(60).await;
    assert!(m.asked().is_empty(), "it is said once");
    m.settings(json!({ "started": "in progress" })).await;
    assert_eq!(m.shown().await["missing"], json!([]));
    assert_eq!(m.round(61).await, ["COM-12 to In Progress"]);
}

#[tokio::test]
async fn an_empty_name_means_that_moment_does_nothing() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    m.settings(json!({ "started": "" })).await;
    let id = m.works_on("COM-12");
    assert!(m.round(1).await.is_empty());
    assert!(m.asked().is_empty());
    m.change(&id, opened);
    m.shows("open", false);
    assert_eq!(m.round(2).await, ["COM-12 to Ready for Review"]);
}

#[tokio::test]
async fn a_pipelines_own_move_counts_as_yardbells() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    let id = m.works_on("COM-12");
    assert_eq!(m.round(1).await, ["COM-12 to In Progress"]);
    let app = &m.r.app;
    let cfg = app.config().unwrap();
    let live = Live::new(app.clone(), cfg, app.pipelines.linear(), m.forge.clone());
    let mut ticket = app.pipelines.run(&id).unwrap().subject.ticket.unwrap();
    ticket.item_id = "COM-12".into();
    live.move_ticket(&ticket, "Ready for Review").await.unwrap();
    m.change(&id, opened);
    m.shows("merged", false);
    let moved = ["COM-12 to Ready for Review", "COM-12 to Ready For Deploy"];
    assert_eq!(m.round(2).await, moved);
}

#[tokio::test]
async fn a_merge_is_seen_after_the_session_is_gone() {
    for (branch, folder) in [("com-12-login", "/r/app"), ("", "/r/app-com-12")] {
        let m = moving(&[("COM-12", "me", "Todo")]).await;
        let id = m.works_on("COM-12");
        m.change(&id, |run| {
            opened(run);
            run.place.branch = branch.into();
            let st = run.state_of("implement");
            (st.machine, st.path, st.repo) = ("hp".into(), "/r/app-com-12".into(), "/r/app".into());
        });
        m.shows("open", false);
        assert_eq!(m.round(1).await, ["COM-12 to Ready for Review"]);
        m.r.app.state.set_pulls(Default::default());
        let view = format!(
            r#"{{"number":12,"url":"{PULL}","state":"MERGED","headRefOid":"abc","author":{{"login":"me"}}}}"#
        );
        m.r.fake.stub("gh pr view", Output::ok_with(&view));
        assert_eq!(m.round(2).await, ["COM-12 to Ready For Deploy"]);
        assert!(
            ran(&m.r, &format!("cd '{folder}' ")) && ran(&m.r, &format!("gh pr view '{branch}' ")),
            "{:?}",
            m.r.fake.calls()
        );
    }
}

#[tokio::test]
async fn a_name_that_cannot_be_a_state_is_refused() {
    let m = mover(&[]).await;
    let (status, body) = m.settings(json!({ "merged": "Ready\nfor deploy" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(m.shown().await["names"]["merged"], "Ready for deploy");
}

#[tokio::test]
async fn the_log_has_each_move_and_each_ticket_that_was_left() {
    let m = moving(&[("COM-12", "me", "Todo")]).await;
    let id = m.works_on("COM-12");
    m.round(1).await;
    let e = one(&m.r, "linear.moved");
    assert_eq!(
        (e.who, e.text.as_str(), e.ticket.as_str()),
        (Who::Yardbell, "Moved COM-12 to In Progress", "COM-12")
    );
    m.put("COM-12", "Todo");
    m.change(&id, opened);
    for minute in [2, 3] {
        m.shows("open", false);
        m.round(minute).await;
    }
    let e = one(&m.r, "linear.left");
    assert_eq!(
        (e.who, e.text.as_str(), e.ticket.as_str()),
        (
            Who::Yardbell,
            "Did not move COM-12 to Ready for Review",
            "COM-12"
        )
    );
    assert_eq!(e.outside, "someone moved it to Todo");
    let moves = logged(&m.r)
        .iter()
        .filter(|e| e.what == "linear.moved")
        .count();
    assert_eq!(moves, 1);
}

#[tokio::test]
async fn a_to_do_branch_or_run_reaches_nothing_in_linear() {
    let m = moving(&[("TODO-14", "me", "Todo")]).await;
    let id = m.works_on("TODO-14");
    m.change(&id, |run| {
        let ticket = run.subject.ticket.as_mut().unwrap();
        (ticket.source, ticket.item_id) = (crate::todos::SOURCE.into(), "14".into());
        opened(run);
    });
    let pull = crate::pulls::PullView {
        forge: "github".into(),
        url: "https://github.com/acme/app/pull/13".into(),
        state: "open".into(),
        ..merge_request("abc")
    };
    let branch = "todo-14-fix-com-12";
    let mut snap = m.r.app.state.snapshot("hp").unwrap();
    snap.sessions[0].branch = branch.into();
    m.r.app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
    let key = ("hp".into(), "/r/slots/slot2".into(), branch.into());
    m.r.app.state.set_pulls([(key, pull)].into());
    let mut cfg = m.r.app.config().unwrap();
    cfg.ticket_pattern = r"(?i)com-\d+".into();
    cfg.save(&m.r._dir.path().join("yardbell.yml")).unwrap();
    assert!(m.round(1).await.is_empty());
    assert!(m.asked().is_empty());
}

#[tokio::test]
async fn a_to_do_ticket_is_read_and_waited_on_from_the_list_not_linear() {
    let m = mover(&[]).await;
    let app = &m.r.app;
    let cfg = app.config().unwrap();
    let live = Live::new(app.clone(), cfg, app.pipelines.linear(), m.forge.clone());
    let item = app
        .todos
        .add(
            None,
            "Fix the login",
            "It loops.",
            crate::todos::By::You,
            chrono::Local::now(),
        )
        .unwrap();
    let label = crate::todos::label(item.id);
    let ticket = crate::pipeline::record::TicketRef {
        source: crate::todos::SOURCE.into(),
        item_id: item.id.to_string(),
        id: label.clone(),
        title: item.title.clone(),
        description: item.notes.clone(),
        ..Default::default()
    };
    let (text, closed) = live.ticket(&ticket).await.unwrap();
    assert_eq!((text.description.as_str(), closed), ("It loops.", false));
    let run = crate::pipeline::record::Run::default();
    assert_eq!(live.fate(&run, &label).await, Fate::Open);
    app.todos.done(item.id, chrono::Local::now()).unwrap();
    assert_eq!(live.fate(&run, &label).await, Fate::Done);
    app.todos.delete(item.id).unwrap();
    assert!(
        matches!(live.fate(&run, &label).await, Fate::Gone(why) if why.contains(&label)),
        "a deleted item is gone"
    );
    assert!(m.asked().is_empty());
}

#[tokio::test]
async fn a_run_started_from_an_item_reaches_nothing_in_linear() {
    let m = moving(&[("TODO-1", "me", "Todo")]).await;
    let app = &m.r.app;
    app.settings
        .change(|cfg| {
            cfg.projects.add("hp", "/r/slots/slot2");
            Ok(())
        })
        .unwrap();
    let template = json!({ "template": "Implement my tickets" });
    let (status, def) = step_post(&m.r, &m.c, "/api/pipelines", template).await;
    assert_eq!(status, StatusCode::OK, "{def}");
    let item = json!({ "project": "hp:/r/slots/slot2", "title": "Fix the inbox" });
    let (status, body) = step_post(&m.r, &m.c, "/api/todos/add", item).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let start = json!({ "id": body["item"]["id"], "pipeline": def["id"] });
    let (status, body) = step_post(&m.r, &m.c, "/api/todos/run", start).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["run"]["id"].as_str().unwrap().to_string();
    let branch = app.pipelines.run(&id).unwrap().place.branch;
    assert_eq!(branch, "todo-1-fix-the-inbox");

    m.change(&id, |run| {
        run.step = "linear-move".into();
        let st = run.state_of("implement");
        (st.session, st.machine, st.path) =
            ("hp-eng-1301".into(), "hp".into(), "/r/slots/slot2".into());
        opened(run);
    });
    let mut snap = app.state.snapshot("hp").unwrap();
    snap.sessions[0].branch = branch.clone();
    app.state.update(MachineStatus {
        name: "hp".into(),
        up: true,
        reason: None,
        snapshot: Some(snap),
        checked_at: chrono::Local::now(),
    });
    let pull = crate::pulls::PullView {
        forge: "github".into(),
        url: PULL.into(),
        state: "open".into(),
        ..merge_request("abc")
    };
    let key = ("hp".into(), "/r/slots/slot2".into(), branch);
    app.state.set_pulls([(key, pull)].into());
    for minute in 1..4 {
        assert!(m.round(minute).await.is_empty());
    }

    let cfg = app.config().unwrap();
    let live = Live::new(app.clone(), cfg, app.pipelines.linear(), m.forge.clone());
    let run = app.pipelines.run(&id).unwrap();
    let effect = crate::pipeline::record::Effect::Linear {
        step: "linear-move".into(),
    };
    let seen = crate::pipeline::run::act(&live, &Default::default(), &run, &effect).await;
    assert!(
        matches!(&seen[..], [crate::pipeline::record::Seen::Ended { result, .. }] if result.report.contains("nothing in Linear")),
        "{seen:?}"
    );
    assert!(m.asked().is_empty(), "Linear was never asked");
}
