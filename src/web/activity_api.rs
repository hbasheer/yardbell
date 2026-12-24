use super::{ApiError, AppState};
use crate::config::ActivityLog;
use crate::journal::numbers::{numbers as counted, suggestions};
use crate::journal::read::{is_month, time};
use crate::journal::shipped::{day_from, Wanted};
use crate::journal::{actor, stamp, Cursor, Delete, Deleted, Filter, Journal, Month, Who};
use crate::mcp_read::{saved_values, sweep};
use axum::body::Body;
use axum::extract::{Query, State as AxState};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::mpsc;

const PAGE: usize = 50;
const CHUNK: usize = 64 * 1024;
const CHUNKS_AHEAD: usize = 8;
const KEEP_CHECK: std::time::Duration = std::time::Duration::from_secs(60 * 60);

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/activity", get(log))
        .route("/api/activity/tickets", get(tickets))
        .route("/api/activity/places", get(places))
        .route("/api/activity/open", get(super::open_api::open))
        .route("/api/activity/shipped", get(shipped))
        .route("/api/activity/numbers", get(numbers))
        .route("/api/activity/months", get(months))
        .route("/api/activity/delete", post(delete_before))
        .route("/api/activity/delete-all", post(delete_all))
        .route("/api/activity/export", get(export))
}

#[derive(Deserialize)]
struct LogQuery {
    #[serde(default)]
    who: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    place: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    all: String,
    #[serde(default)]
    cursor: String,
}

impl LogQuery {
    // The settings say what is shown until somebody picks a kind or asks for everything.
    fn filter(&self, shown: &ActivityLog) -> Result<Filter, ApiError> {
        let kind = word("kind", &self.kind).map_err(bad)?;
        let all = self.all == "1";
        Ok(Filter {
            who: word("person or part", &self.who).map_err(bad)?,
            without: match kind.is_some() || all {
                true => Vec::new(),
                false => shown.hidden(),
            },
            kind,
            place: self.place.trim().to_string(),
            text: self.q.clone(),
            all: all || shown.small,
            ..Filter::default()
        })
    }
}

#[derive(Deserialize)]
struct TicketsQuery {
    days: i64,
    #[serde(flatten)]
    log: LogQuery,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ShippedQuery {
    before: String,
    q: String,
    repo: String,
    steps: String,
    unreleased: String,
}

fn on(flag: &str) -> bool {
    matches!(flag, "1" | "true")
}

#[derive(Deserialize)]
struct NumbersQuery {
    days: i64,
}

#[derive(Deserialize)]
struct DeleteBefore {
    #[serde(default)]
    before: String,
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default)]
    range: String,
    #[serde(flatten)]
    log: LogQuery,
}

fn bad(message: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message)
}

// One of the words the log itself uses, or nothing for an empty one.
pub(crate) fn word<T: DeserializeOwned>(name: &str, text: &str) -> Result<Option<T>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    serde_json::from_value(Value::String(text.to_string()))
        .map(Some)
        .map_err(|_| format!("{text:?} is not a {name} of the log"))
}

// Reading the files blocks, so it stays off the threads that answer everybody else.
pub(crate) async fn reading<T: Send + 'static>(
    read: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))
}

async fn log(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<LogQuery>,
) -> Result<Response, ApiError> {
    let filter = q.filter(&app.config()?.activity_log)?;
    let hidden = filter.without.clone();
    let cursor = match q.cursor.as_str() {
        "" => None,
        text => Some(
            Cursor::parse(text)
                .ok_or_else(|| bad(format!("{text:?} is not a place in the log")))?,
        ),
    };
    let journal = app.journal.clone();
    let (number, page) = reading(move || {
        journal.flush();
        // Taken before any file is read, so lines a delete takes during the read come with the
        // old number, and the page drops them once it sees the new one.
        let number = journal.delete_number();
        (number, journal.page(&filter, cursor.as_ref(), PAGE))
    })
    .await?;
    let mut answer = sweep(json!(page), &saved_values(&app));
    answer["problem"] = json!(app.journal.problem());
    answer["hidden"] = json!(hidden);
    answer["delete_number"] = json!(number);
    Ok(Json(answer).into_response())
}

async fn tickets(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<TicketsQuery>,
) -> Result<Response, ApiError> {
    if !matches!(q.days, 7 | 30 | 90) {
        return Err(bad("the log by ticket is for 7, 30 or 90 days".into()));
    }
    let cfg = app.config()?;
    let filter = q.log.filter(&cfg.activity_log)?;
    let hidden = filter.without.clone();
    let journal = app.journal.clone();
    let (number, groups) = reading(move || {
        journal.flush();
        let number = journal.delete_number();
        let from = Local::now() - Duration::days(q.days);
        let groups = journal.tickets(&filter, from, cfg.ticket_regex().as_ref());
        (number, groups)
    })
    .await?;
    let mut answer = sweep(json!(groups), &saved_values(&app));
    answer["problem"] = json!(app.journal.problem());
    answer["hidden"] = json!(hidden);
    answer["delete_number"] = json!(number);
    Ok(Json(answer).into_response())
}

async fn places(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let machines: Vec<String> = app.config()?.machines.into_iter().map(|m| m.name).collect();
    let journal = app.journal.clone();
    let repositories = reading(move || journal.places()).await?;
    Ok(Json(json!({ "machines": machines, "repositories": repositories })).into_response())
}

async fn shipped(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<ShippedQuery>,
) -> Result<Response, ApiError> {
    let end = match q.before.as_str() {
        "" => Local::now(),
        text => time(text)
            .ok_or_else(|| bad(format!("{text:?} is not a time")))?
            .with_timezone(&Local),
    };
    let wanted = Wanted {
        words: q.q,
        repo: q.repo.trim().to_string(),
        unreleased: on(&q.unreleased),
    };
    let journal = app.journal.clone();
    let (number, mut shipped, mut repos) = reading(move || {
        journal.flush();
        let number = journal.delete_number();
        (number, journal.shipped(end), journal.shipped_repos())
    })
    .await?;
    let steps = on(&q.steps);
    shipped.pulls.retain(|p| {
        wanted.keeps(p) && (!steps || super::deploy_steps_api::has_steps(&app, &p.pull.url))
    });
    let asked = &wanted.repo;
    if !asked.is_empty() && !repos.iter().any(|r| r.eq_ignore_ascii_case(asked)) {
        repos.push(asked.clone());
        repos.sort();
    }
    let mut answer = json!(shipped);
    super::deploy_steps_api::on_shipped(&app, &mut answer);
    answer["repos"] = json!(repos);
    answer["delete_number"] = json!(number);
    Ok(Json(answer).into_response())
}

async fn numbers(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<NumbersQuery>,
) -> Result<Response, ApiError> {
    if !matches!(q.days, 7 | 30) {
        return Err(bad("the numbers are for 7 or 30 days".into()));
    }
    let merges_by_itself = app.config()?.pull_requests.auto_merge_low;
    let journal = app.journal.clone();
    let answer = reading(move || numbers_of(&journal, q.days, merges_by_itself)).await?;
    Ok(Json(answer).into_response())
}

pub(crate) fn numbers_of(journal: &Journal, days: i64, merges_by_itself: bool) -> Value {
    journal.flush();
    let number = journal.delete_number();
    let now = Local::now();
    let from = now - Duration::days(days);
    let month = journal.since(now - Duration::days(30));
    let first = month.partition_point(|e| time(&e.at).is_some_and(|at| at < from));
    let begins = journal.begins().filter(|at| *at > from);
    let mut answer = json!(counted(&month[first..], from));
    answer["begins"] = json!(begins.map(stamp));
    answer["suggestions"] = json!(suggestions(&month, merges_by_itself));
    answer["delete_number"] = json!(number);
    answer
}

async fn months(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let journal = app.journal.clone();
    let months = reading(move || {
        journal.flush();
        journal.months()
    })
    .await?;
    let before = offered(&months, Local::now());
    Ok(Json(json!({ "months": months, "before": before })).into_response())
}

fn first_day(month: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()
}

fn offered(months: &[Month], now: DateTime<Local>) -> Vec<String> {
    // A month that cannot be read may hold entries, so it counts as one that has some.
    let mut held = months.iter().filter(|m| m.bytes > 0 || m.unread);
    let oldest = held.find_map(|m| first_day(&m.month));
    let next = |day: &NaiveDate| day.checked_add_months(Months::new(1));
    let this_month = now.format("%Y-%m").to_string();
    let mut offered: Vec<String> = std::iter::successors(oldest.as_ref().and_then(next), next)
        .map(|day| day.format("%Y-%m").to_string())
        .take_while(|month| *month <= this_month)
        .collect();
    offered.reverse();
    offered
}

fn month_asked(text: &str) -> Result<String, ApiError> {
    match is_month(text) && first_day(text).is_some() {
        true => Ok(text.to_string()),
        false => Err(bad(format!(
            "{text:?} is not a month, write it like 2026-12"
        ))),
    }
}

pub(super) async fn deleting(app: &AppState, delete: Delete) -> Result<Deleted, ApiError> {
    let journal = app.journal.clone();
    reading(move || journal.delete(delete))
        .await?
        .map_err(ApiError::internal)
}

pub(crate) fn start_loop(app: Arc<AppState>) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(KEEP_CHECK);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if let Err(e) = expire(&app, Local::now()).await {
                tracing::warn!(error = %e, "the activity log's old months were not deleted");
            }
        }
    });
}

pub(crate) async fn expire(app: &AppState, now: DateTime<Local>) -> Result<Deleted, String> {
    let kept_for = app
        .config()
        .ok()
        .and_then(|cfg| cfg.activity_log.keep_months);
    let Some(months) = kept_for else {
        let delete_number = app.journal.delete_number();
        return Ok(Deleted {
            delete_number,
            ..Deleted::default()
        });
    };
    let journal = app.journal.clone();
    let delete = Delete::kept_for(months, now, Who::Yardbell);
    reading(move || journal.delete(delete))
        .await
        .map_err(|e| e.1)?
}

fn delete_answer(deleted: Deleted) -> Response {
    let mut answer = json!(deleted);
    answer["ok"] = json!(true);
    Json(answer).into_response()
}

async fn delete_before(
    AxState(app): AxState<Arc<AppState>>,
    Json(asked): Json<DeleteBefore>,
) -> Result<Response, ApiError> {
    let month = month_asked(&asked.before)?;
    let deleted = deleting(&app, Delete::before(month, actor())).await?;
    Ok(delete_answer(deleted))
}

async fn delete_all(AxState(app): AxState<Arc<AppState>>) -> Result<Response, ApiError> {
    let deleted = deleting(&app, Delete::whole(actor())).await?;
    Ok(delete_answer(deleted))
}

fn exported_from(range: &str, now: DateTime<Local>) -> Result<Option<DateTime<Local>>, ApiError> {
    match range {
        "7" => Ok(Some(day_from(now, -6))),
        "30" => Ok(Some(day_from(now, -29))),
        "year" => Ok(Some(day_from(now, -i64::from(now.ordinal0())))),
        "all" => Ok(None),
        _ => Err(bad(format!(
            "{range:?} is not a range to export, the ranges are 7, 30, year and all"
        ))),
    }
}

// A slow download holds the walk back, so the log never gathers in memory, and a closed one ends
// it.
fn export_lines(
    app: &AppState,
    from: Option<DateTime<Local>>,
    filter: &Filter,
    chunks: mpsc::Sender<Vec<u8>>,
) {
    app.journal.flush();
    let saved = saved_values(app);
    let mut chunk = Vec::with_capacity(CHUNK);
    for entry in app.journal.forward(from, None).filter(|e| filter.holds(e)) {
        let line = sweep(json!(entry), &saved);
        chunk.extend_from_slice(format!("{line}\n").as_bytes());
        if chunk.len() >= CHUNK {
            let full = std::mem::replace(&mut chunk, Vec::with_capacity(CHUNK));
            if chunks.blocking_send(full).is_err() {
                return;
            }
        }
    }
    if !chunk.is_empty() {
        let _ = chunks.blocking_send(chunk);
    }
}

async fn export(
    AxState(app): AxState<Arc<AppState>>,
    Query(q): Query<ExportQuery>,
) -> Result<Response, ApiError> {
    let now = Local::now();
    let from = exported_from(&q.range, now)?;
    let filter = Filter {
        all: true,
        ..q.log.filter(&ActivityLog::default())?
    };
    let (chunks, sent) = mpsc::channel(CHUNKS_AHEAD);
    tokio::task::spawn_blocking(move || export_lines(&app, from, &filter, chunks));
    let body = futures::stream::unfold(sent, |mut sent| async move {
        let chunk = sent.recv().await?;
        Some((Ok::<_, Infallible>(chunk), sent))
    });
    let file = now.format("yardbell-activity-%Y-%m-%d.jsonl");
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-ndjson".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file}\""),
            ),
            (header::CACHE_CONTROL, "no-store".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        Body::from_stream(body),
    )
        .into_response())
}
