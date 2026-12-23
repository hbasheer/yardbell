use crate::journal::count::count;
use crate::journal::stamp;
use crate::mcp::tool;
use crate::mcp_read::{filter_of, log_filters, saved_values, sweep};
use crate::web::activity_api::{numbers_of, reading};
use crate::web::{ApiError, AppState};
use axum::http::StatusCode;
use chrono::Local;
use serde_json::{json, Value};

pub const TOOLS: [&str; 2] = ["count_activity", "read_numbers"];

pub fn tools() -> Vec<Value> {
    vec![
        tool(
            "count_activity",
            "Counts the Activity log over any time in one call, for questions such as how many pull requests merged this year or who approved the most. entries and by_kind, by_who, by_machine, by_repository and by_day count what who, kind, place, text and all hold, as in read_activity; an entry can be of several kinds, and ai in by_who is Yardbell's AI acting in AI places. figures holds the Numbers page's figures with merged_by, approved_by, rejected_by, failed_runs, failed_merges and failed_checks; they count quiet entries too and take only the time and the place. Without from it covers the last 24 hours. It returns no words written by somebody else; unread names months that could not be read.",
            log_filters(),
            &[],
        ),
        tool(
            "read_numbers",
            "The Activity page's Numbers for the last 7 or 30 days, as the user sees them: each figure with what it counts, how approvals were given, what became of follow-ups, the Suggestions with the setting each is about, and begins, when the log begins inside those days.",
            json!({ "days": { "type": "integer", "enum": [7, 30], "description": "7 or 30, default 30" } }),
            &[],
        ),
    ]
}

pub fn owns(name: &str) -> bool {
    TOOLS.contains(&name)
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.to_string())
}

async fn counted(app: &AppState, args: &Value) -> Result<Value, ApiError> {
    let filter = filter_of(args, Local::now())?;
    let (from, to) = (filter.from, filter.to);
    let journal = app.journal.clone();
    let (counts, unread) = reading(move || {
        journal.flush();
        let mut lines = journal.forward(from, to);
        let counts = count(lines.by_ref(), &filter, from.unwrap_or_default());
        (counts, lines.unread)
    })
    .await?;
    let mut answer = json!(counts);
    answer["from"] = json!(from.map(stamp));
    answer["to"] = json!(to.map(stamp));
    answer["unread"] = json!(unread);
    Ok(answer)
}

async fn numbers(app: &AppState, args: &Value) -> Result<Value, ApiError> {
    let days = match &args["days"] {
        Value::Null => 30,
        days => days
            .as_i64()
            .filter(|days| matches!(days, 7 | 30))
            .ok_or_else(|| bad("the numbers are for 7 or 30 days"))?,
    };
    let merges_by_itself = app.config()?.pull_requests.auto_merge_low;
    let journal = app.journal.clone();
    reading(move || numbers_of(&journal, days, merges_by_itself)).await
}

pub async fn read(app: &AppState, name: &str, args: &Value) -> Result<Value, ApiError> {
    let found = match name {
        "count_activity" => counted(app, args).await,
        _ => numbers(app, args).await,
    };
    let saved = saved_values(app);
    found.map(|value| sweep(value, &saved))
}
