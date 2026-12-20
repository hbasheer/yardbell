use super::{ApiError, AppState};
use crate::config::ActivityLog;
use crate::journal::numbers::{numbers as counted, suggestions};
use crate::journal::read::time;
use crate::journal::{stamp, Cursor, Filter};
use axum::extract::{Query, State as AxState};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Duration, Local};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const PAGE: usize = 50;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/activity", get(log))
        .route("/api/activity/tickets", get(tickets))
        .route("/api/activity/places", get(places))
        .route("/api/activity/open", get(super::open_api::open))
        .route("/api/activity/shipped", get(shipped))
        .route("/api/activity/numbers", get(numbers))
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

#[derive(Deserialize)]
struct ShippedQuery {
    #[serde(default)]
    before: String,
}

#[derive(Deserialize)]
struct NumbersQuery {
    days: i64,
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
pub(super) async fn reading<T: Send + 'static>(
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
    let page = reading(move || {
        journal.flush();
        journal.page(&filter, cursor.as_ref(), PAGE)
    })
    .await?;
    let mut answer = json!(page);
    answer["problem"] = json!(app.journal.problem());
    answer["hidden"] = json!(hidden);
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
    let groups = reading(move || {
        journal.flush();
        let from = Local::now() - Duration::days(q.days);
        journal.tickets(&filter, from, cfg.ticket_regex().as_ref())
    })
    .await?;
    let mut answer = json!(groups);
    answer["problem"] = json!(app.journal.problem());
    answer["hidden"] = json!(hidden);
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
    let journal = app.journal.clone();
    let shipped = reading(move || {
        journal.flush();
        journal.shipped(end)
    })
    .await?;
    Ok(Json(shipped).into_response())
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
    let answer = reading(move || {
        journal.flush();
        let now = Local::now();
        let from = now - Duration::days(q.days);
        let month = journal.since(now - Duration::days(30));
        let first = month.partition_point(|e| time(&e.at).is_some_and(|at| at < from));
        let begins = journal.begins().filter(|at| *at > from);
        let mut answer = json!(counted(&month[first..], from));
        answer["begins"] = json!(begins.map(stamp));
        answer["suggestions"] = json!(suggestions(&month, merges_by_itself));
        answer
    })
    .await?;
    Ok(Json(answer).into_response())
}
