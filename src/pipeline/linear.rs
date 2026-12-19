use super::prompts::TicketText;
use super::trust;
use crate::triggers::{parse_linear, LinearFilter, LINEAR_API, LINEAR_SECRET};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub linear_id: String,
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub priority: u8,
}

const TIMEOUT: Duration = Duration::from_secs(20);

const TICKET: &str = "query($id: String!) { issue(id: $id) { identifier description \
state { type } inverseRelations(first: 50) { nodes { type issue { identifier state { type } } } } \
creator { name email guest app active } botActor { name } \
externalUserCreator { name } asksExternalUserRequester { name } \
comments(first: 50) { nodes { body createdAt botActor { name } externalUser { name } \
user { name email guest app active } } } \
history(first: 100) { pageInfo { hasNextPage } nodes { updatedDescription toTitle \
botActor { name } actor { name email guest app active } } } } }";
const STANDING: &str = "query($id: String!) { issue(id: $id) { identifier state { type } \
attachments(first: 50) { nodes { url } } } }";
const STATES: &str =
    "query($id: String!) { issue(id: $id) { identifier team { states { nodes { id name } } } } }";
const MOVE: &str = "mutation($id: String!, $state: String!) { issueUpdate(id: $id, \
input: { stateId: $state }) { success } }";

// Linear keeps a ticket's pull requests among its links.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    pub state: String,
    pub links: Vec<String>,
}

fn is_over(state: &Value) -> bool {
    matches!(state["type"].as_str(), Some("completed" | "canceled"))
}

fn blockers(issue: &Value) -> Option<Vec<String>> {
    let nodes = issue["inverseRelations"]["nodes"].as_array()?;
    let mut open: Vec<String> = nodes
        .iter()
        .filter(|r| r["type"] == "blocks" && !is_over(&r["issue"]["state"]))
        .filter_map(|r| r["issue"]["identifier"].as_str())
        .map(str::to_string)
        .collect();
    open.sort();
    open.dedup();
    Some(open)
}

fn refusal(v: &Value) -> Option<String> {
    let first = v["errors"].as_array()?.first()?;
    let said = first["message"].as_str().unwrap_or("an error");
    Some(format!("Linear said: {said}"))
}

fn only_relations_failed(v: &Value) -> bool {
    v["data"]["issue"].is_object()
        && v["errors"].as_array().into_iter().flatten().all(|e| {
            let mut path = e["path"].as_array().into_iter().flatten();
            path.any(|part| part == "inverseRelations")
        })
}

pub struct Linear {
    url: String,
    http: reqwest::Client,
}

impl Default for Linear {
    fn default() -> Self {
        Linear::new()
    }
}

impl Linear {
    // YARDBELL_LINEAR_URL points Yardbell at a stand-in for Linear, for the browser tests.
    pub fn new() -> Linear {
        match std::env::var("YARDBELL_LINEAR_URL") {
            Ok(url) if !url.trim().is_empty() => Linear::with_url(url.trim()),
            _ => Linear::with_url(LINEAR_API),
        }
    }

    pub fn with_url(url: &str) -> Linear {
        Linear {
            url: url.to_string(),
            http: reqwest::Client::new(),
        }
    }

    // Every error starts with "Linear" and never repeats the key.
    async fn call(&self, key: &str, query: &str, variables: Value) -> Result<String, String> {
        let res = self
            .http
            .post(&self.url)
            .header("Authorization", key)
            .timeout(TIMEOUT)
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .map_err(|e| format!("Linear did not answer: {}", e.without_url()))?;
        let status = res.status();
        let body = res
            .text()
            .await
            .map_err(|_| "Linear's answer could not be read".to_string())?;
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(format!(
                "Linear refused the API key in the secret {LINEAR_SECRET}. Replace it under Settings, MCP servers, Secrets"
            ));
        }
        if !status.is_success() && !body.trim_start().starts_with('{') {
            return Err(format!("Linear answered {status}"));
        }
        Ok(body)
    }

    async fn answer(&self, key: &str, query: &str, variables: Value) -> Result<Value, String> {
        let body = self.call(key, query, variables).await?;
        serde_json::from_str(&body).map_err(|_| "Linear's answer was not JSON".to_string())
    }

    async fn data(&self, key: &str, query: &str, variables: Value) -> Result<Value, String> {
        let v = self.answer(key, query, variables).await?;
        refusal(&v).map_or_else(|| Ok(v["data"].clone()), Err)
    }

    pub async fn standing(&self, key: &str, id: &str) -> Result<Option<Standing>, String> {
        let data = match self.data(key, STANDING, json!({ "id": id })).await {
            Err(e) if e.contains("not found") => return Ok(None),
            read => read?,
        };
        let issue = &data["issue"];
        let links = issue["attachments"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["url"].as_str())
            .map(str::to_string)
            .collect();
        Ok(issue["state"]["type"].as_str().map(|state| Standing {
            state: state.to_string(),
            links,
        }))
    }

    pub async fn open(&self, key: &str) -> Result<Vec<Ticket>, String> {
        self.open_where(key, &LinearFilter::default()).await
    }

    pub async fn open_where(
        &self,
        key: &str,
        filter: &LinearFilter,
    ) -> Result<Vec<Ticket>, String> {
        let (query, variables) = filter.request();
        let body = self.call(key, query, variables).await?;
        Ok(parse_linear(&body)?
            .into_iter()
            .map(|t| Ticket {
                linear_id: t.id,
                id: t.ticket,
                title: t.title,
                url: t.url,
                state: t.state,
                priority: t.priority,
            })
            .collect())
    }

    // The ticket's text with only colleagues' comments, why it may come from outside the team,
    // and whether it is closed (done or canceled).
    pub async fn ticket(
        &self,
        key: &str,
        linear_id: &str,
        domains: &[String],
    ) -> Result<(TicketText, bool), String> {
        let v = self.answer(key, TICKET, json!({ "id": linear_id })).await?;
        let problem = refusal(&v);
        if let Some(e) = problem.clone().filter(|_| !only_relations_failed(&v)) {
            return Err(e);
        }
        let issue = &v["data"]["issue"];
        if issue.is_null() {
            return Err(format!("Linear has no ticket {linear_id}"));
        }
        let blockers = blockers(issue);
        let unsure = match &blockers {
            Some(_) => String::new(),
            None => problem.unwrap_or_else(|| "its answer does not say".into()),
        };
        let nodes = issue["comments"]["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let (comments, left_out) = trust::colleagues_comments(&nodes, domains);
        Ok((
            TicketText {
                description: issue["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                comments,
                outside: trust::outside_author(issue, domains).unwrap_or_default(),
                left_out,
                blockers: blockers.unwrap_or_default(),
                unsure,
            },
            is_over(&issue["state"]),
        ))
    }

    pub async fn move_to(&self, key: &str, linear_id: &str, state: &str) -> Result<(), String> {
        let data = self.data(key, STATES, json!({ "id": linear_id })).await?;
        let issue = &data["issue"];
        let name = issue["identifier"].as_str().unwrap_or(linear_id);
        let target = issue["team"]["states"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| {
                s["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(state.trim()))
            })
            .and_then(|s| s["id"].as_str())
            .ok_or_else(|| format!("Linear has no state named {state} for {name}'s team"))?;
        let done = self
            .data(key, MOVE, json!({ "id": linear_id, "state": target }))
            .await?;
        if done["issueUpdate"]["success"].as_bool() != Some(true) {
            return Err(format!("Linear did not move {name} to {state}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::Json;
    use std::sync::{Arc, Mutex};

    const KEY: &str = "lin_api_secret_key";

    async fn fake(moves: Arc<Mutex<Vec<Value>>>) -> String {
        let app = axum::Router::new().route(
            "/graphql",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let moves = moves.clone();
                async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(KEY) {
                        return (StatusCode::UNAUTHORIZED, "nope".to_string());
                    }
                    let query = body["query"].as_str().unwrap_or_default().to_string();
                    let id = body["variables"]["id"].as_str().unwrap_or_default().to_string();
                    let answer = if query.contains("assignedIssues") {
                        json!({"data":{"viewer":{"assignedIssues":{"nodes":[
                            {"id":"u-1","identifier":"COM-1","title":"Fix login","url":"https://linear.app/c/issue/COM-1","state":{"name":"Todo"}},
                            {"id":"u-2","identifier":"COM-2","title":"Docs","url":"https://linear.app/c/issue/COM-2","state":{"name":"In Progress"}}
                        ]}}}})
                    } else if query.contains("issueUpdate") {
                        moves.lock().unwrap().push(body["variables"].clone());
                        json!({"data":{"issueUpdate":{"success":true}}})
                    } else if query.contains("states") {
                        json!({"data":{"issue":{"identifier":"COM-1","team":{"states":{"nodes":[
                            {"id":"s-todo","name":"Todo"},{"id":"s-review","name":"In Review"}
                        ]}}}}})
                    } else if query.contains("attachments") {
                        let kind = match id.as_str() {
                            "COM-5" => "completed",
                            "COM-6" => "canceled",
                            "COM-7" => "started",
                            _ => return (StatusCode::OK, json!({"data": null, "errors": [
                                {"message": "Entity not found: Issue - Could not find referenced Issue.", "path": ["issue"]}
                            ]}).to_string()),
                        };
                        json!({"data":{"issue":{"identifier":id,"state":{"type":kind},"attachments":{"nodes":[
                            {"url":"https://github.com/acme/app/pull/12"},{"url":"https://figma.com/file/1"}
                        ]}}}})
                    } else if query.contains("comments") {
                        let kind = if id == "u-closed" { "completed" } else { "started" };
                        let other = |id: &str, state: &str| json!({"identifier": id, "state": {"type": state}});
                        let relations = json!({"nodes":[
                            {"type":"blocks","issue":other("COM-13","started")},
                            {"type":"blocks","issue":other("COM-12","backlog")},
                            {"type":"blocks","issue":other("COM-11","completed")},
                            {"type":"blocks","issue":other("COM-10","canceled")},
                            {"type":"related","issue":other("COM-9","started")}
                        ]});
                        let relations = match id.as_str() {
                            "u-blocked" => relations,
                            "u-unsure" => Value::Null,
                            _ => json!({"nodes":[]}),
                        };
                        let path = match id.as_str() {
                            "u-unsure" => json!([{"message":"Too complex","path":["issue","inverseRelations"]}]),
                            "u-broken" => json!([{"message":"Too complex","path":["issue","comments"]}]),
                            _ => Value::Null,
                        };
                        let carol = json!({"name":"carol","email":"carol@acme.com","guest":false,"app":false,"active":true});
                        let bot = if id == "u-bot" { json!({"name":"Shop Feedback Bot"}) } else { Value::Null };
                        json!({"errors":path,"data":{"issue":{"identifier":"COM-1","description":"The redirect loops.","state":{"type":kind},
                            "inverseRelations":relations,
                            "creator":carol,"botActor":bot,"externalUserCreator":null,"asksExternalUserRequester":null,
                            "history":{"pageInfo":{"hasNextPage":false},"nodes":[]},
                            "comments":{"nodes":[
                                {"body":"Safari only.","createdAt":"2026-12-01T00:00:00Z","user":carol,"botActor":null,"externalUser":null},
                                {"body":"From a bot.","createdAt":"2026-12-02T00:00:00Z","user":null,"botActor":{"name":"Zapier"},"externalUser":null}
                            ]}}}})
                    } else {
                        return (StatusCode::BAD_REQUEST, "unknown query".to_string());
                    };
                    (StatusCode::OK, answer.to_string())
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{addr}/graphql")
    }

    #[tokio::test]
    async fn open_lists_my_tickets() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let tickets = linear.open(KEY).await.unwrap();
        assert_eq!(tickets.len(), 2);
        assert_eq!(tickets[0].id, "COM-1");
        assert_eq!(tickets[0].linear_id, "u-1");
        assert_eq!(tickets[1].state, "In Progress");
    }

    #[tokio::test]
    async fn a_ticket_with_its_comments() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, closed) = linear.ticket(KEY, "u-1", &[]).await.unwrap();
        assert_eq!(text.description, "The redirect loops.");
        assert_eq!(
            text.comments,
            vec![("carol".to_string(), "Safari only.".to_string())]
        );
        assert_eq!(text.outside, "");
        assert!(!closed);
    }

    #[test]
    fn the_history_read_matches_the_limit_the_rules_name() {
        let read = format!("history(first: {})", trust::HISTORY_MAX);
        assert!(TICKET.contains(&read), "{TICKET}");
    }

    #[tokio::test]
    async fn outside_comments_are_left_out_of_the_text() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, _) = linear.ticket(KEY, "u-1", &[]).await.unwrap();
        assert_eq!(text.left_out, 1);
        assert!(text.comments.iter().all(|(_, body)| body != "From a bot."));
    }

    #[tokio::test]
    async fn a_bots_ticket_says_why() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, _) = linear.ticket(KEY, "u-bot", &[]).await.unwrap();
        assert!(
            text.outside.contains("Shop Feedback Bot"),
            "{}",
            text.outside
        );
    }

    #[tokio::test]
    async fn team_domains_reach_the_rules() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, _) = linear
            .ticket(KEY, "u-1", &["other.com".to_string()])
            .await
            .unwrap();
        assert!(text.outside.contains("carol"), "{}", text.outside);
        assert_eq!(text.comments, vec![]);
    }

    #[tokio::test]
    async fn a_closed_ticket_says_so() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (_, closed) = linear.ticket(KEY, "u-closed", &[]).await.unwrap();
        assert!(closed);
    }

    #[tokio::test]
    async fn a_ticket_names_the_open_tickets_that_block_it() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, _) = linear.ticket(KEY, "u-blocked", &[]).await.unwrap();
        assert_eq!(text.blockers, ["COM-12", "COM-13"]);
        assert_eq!(text.unsure, "");
        let (text, _) = linear.ticket(KEY, "u-1", &[]).await.unwrap();
        assert!(text.blockers.is_empty() && text.unsure.is_empty());
    }

    #[tokio::test]
    async fn relations_that_cannot_be_read_leave_the_ticket_readable() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let (text, _) = linear.ticket(KEY, "u-unsure", &[]).await.unwrap();
        assert_eq!(text.description, "The redirect loops.");
        assert_eq!(text.unsure, "Linear said: Too complex");
        let err = linear.ticket(KEY, "u-broken", &[]).await.unwrap_err();
        assert_eq!(
            err, "Linear said: Too complex",
            "any other error still counts"
        );
    }

    #[tokio::test]
    async fn a_ticket_says_how_it_stands_and_which_links_it_has() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let seven = linear.standing(KEY, "COM-7").await.unwrap().unwrap();
        assert_eq!(seven.state, "started");
        assert!(seven
            .links
            .contains(&"https://github.com/acme/app/pull/12".to_string()));
        assert_eq!(
            linear.standing(KEY, "COM-5").await.unwrap().unwrap().state,
            "completed"
        );
        assert_eq!(linear.standing(KEY, "COM-99").await.unwrap(), None);
        let down = Linear::with_url("http://127.0.0.1:1/graphql");
        assert!(down.standing(KEY, "COM-5").await.is_err());
    }

    #[tokio::test]
    async fn move_finds_the_state_by_name() {
        let moves = Arc::new(Mutex::new(Vec::new()));
        let linear = Linear::with_url(&fake(moves.clone()).await);
        linear.move_to(KEY, "u-1", "in review").await.unwrap();
        let moves = moves.lock().unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0]["id"], "u-1");
        assert_eq!(moves[0]["state"], "s-review");
    }

    #[tokio::test]
    async fn an_unknown_state_is_named() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let err = linear.move_to(KEY, "u-1", "Shipped").await.unwrap_err();
        assert_eq!(err, "Linear has no state named Shipped for COM-1's team");
    }

    #[tokio::test]
    async fn a_bad_key_is_an_error_without_the_key() {
        let linear = Linear::with_url(&fake(Arc::default()).await);
        let wrong = "lin_api_wrong_key_123";
        for err in [
            linear.open(wrong).await.unwrap_err(),
            linear.ticket(wrong, "u-1", &[]).await.unwrap_err(),
            linear.move_to(wrong, "u-1", "Todo").await.unwrap_err(),
        ] {
            assert!(err.starts_with("Linear"), "{err}");
            assert!(!err.contains(wrong), "{err}");
        }
        let down = Linear::with_url("http://127.0.0.1:1/graphql");
        assert!(down.open(KEY).await.unwrap_err().starts_with("Linear"));
    }
}
