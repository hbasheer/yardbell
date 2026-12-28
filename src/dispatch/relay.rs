use super::mcp_config::{yardbell_url, CONVERSATION_HEADER};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tokio::task::JoinSet;

pub const COMMAND: &str = "mcp-relay";
const LONGEST_LINE: usize = 32 * 1024 * 1024;

// What an agent is given is only the path of a file with this in it, which nobody else can read.
#[derive(Serialize, Deserialize)]
pub(super) struct Line {
    url: String,
    token: String,
    conversation: String,
}

impl Line {
    pub(super) fn new(port: u16, token: &str, conversation: &str) -> Line {
        Line {
            url: yardbell_url(port),
            token: token.into(),
            conversation: conversation.into(),
        }
    }
}

// The file named when this program was started as the relay, whatever else it can do.
pub fn asked(args: &[String]) -> Option<&str> {
    match args {
        [_, command, file] if command == COMMAND => Some(file),
        _ => None,
    }
}

pub async fn main(file: &str) -> i32 {
    match run(file).await {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("yardbell {COMMAND}: {e}");
            1
        }
    }
}

async fn run(file: &str) -> Result<(), String> {
    let text = std::fs::read(Path::new(file)).map_err(|_| "this turn of Dispatch has ended")?;
    let line: Line = serde_json::from_slice(&text).map_err(|_| "not a file for the relay")?;
    serve(line, tokio::io::stdin(), tokio::io::stdout()).await;
    Ok(())
}

// Carries an agent's MCP messages from its pipes to Yardbell and back. Calls run side by side,
// since one can wait for minutes while the agent goes on asking.
pub(super) async fn serve<R, W>(line: Line, from: R, to: W)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(crate::mcp_integrations::LONGEST)
        .build()
        .unwrap_or_default();
    let (line, to) = (Arc::new(line), Arc::new(Mutex::new(to)));
    let mut calls = JoinSet::new();
    let mut lines = BufReader::new(from).lines();
    while let Ok(Some(message)) = lines.next_line().await {
        if message.trim().is_empty() || message.len() > LONGEST_LINE {
            continue;
        }
        let (client, line, to) = (client.clone(), line.clone(), to.clone());
        calls.spawn(async move {
            if let Some(answer) = forward(&client, &line, message).await {
                let mut to = to.lock().await;
                let _ = to.write_all(format!("{answer}\n").as_bytes()).await;
                let _ = to.flush().await;
            }
        });
        while calls.try_join_next().is_some() {}
    }
    calls.abort_all();
}

async fn forward(client: &reqwest::Client, line: &Line, message: String) -> Option<Value> {
    let id = serde_json::from_str::<Value>(&message)
        .ok()
        .and_then(|m| m.get("id").cloned());
    let sent = client
        .post(&line.url)
        .bearer_auth(&line.token)
        .header(CONVERSATION_HEADER, &line.conversation)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(message)
        .send()
        .await;
    let answer = match sent {
        Ok(r) if r.status() == reqwest::StatusCode::ACCEPTED => return None,
        Ok(r) => r.json::<Value>().await.ok(),
        Err(_) => None,
    };
    // An answer to a message without an id would be one the agent never asked for.
    let id = id?;
    Some(match answer {
        Some(answer) if answer["jsonrpc"] == "2.0" => answer,
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": "Yardbell could not be reached" },
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    async fn relayed(answer: &'static str, sent: &str) -> (String, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            let mut buf = [0; 4096];
            while !request.contains("}") {
                let n = socket.read(&mut buf).await.unwrap();
                request.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            socket.write_all(answer.as_bytes()).await.unwrap();
            request
        });
        let (mut ours, theirs) = tokio::io::duplex(4096);
        let (from, to) = tokio::io::split(theirs);
        let relay = tokio::spawn(serve(Line::new(port, "tok-1", "conv1"), from, to));
        ours.write_all(format!("{sent}\n").as_bytes())
            .await
            .unwrap();
        let request = seen.await.unwrap();
        let mut said = vec![0; 4096];
        let wait = std::time::Duration::from_millis(500);
        let n = tokio::time::timeout(wait, ours.read(&mut said)).await;
        let said = String::from_utf8_lossy(&said[..n.map_or(0, |n| n.unwrap())]).into_owned();
        relay.abort();
        (request.to_lowercase(), said)
    }

    #[tokio::test]
    async fn a_call_goes_to_yardbell_with_the_token_and_the_conversation() {
        let answer = "HTTP/1.1 200 OK\r\ncontent-length: 36\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}";
        let (request, said) = relayed(answer, r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#).await;
        assert!(request.starts_with("post /mcp"), "{request}");
        assert!(request.contains("authorization: bearer tok-1"));
        assert!(request.contains("x-yardbell-conversation: conv1"));
        let said: Value = serde_json::from_str(&said).unwrap();
        assert_eq!(said, json!({ "jsonrpc": "2.0", "id": 7, "result": {} }));
    }

    #[tokio::test]
    async fn a_notification_gets_no_answer_and_a_bad_answer_names_no_token() {
        let accepted = "HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n";
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(relayed(accepted, note).await.1, "");
        let refused = "HTTP/1.1 401 Unauthorized\r\ncontent-length: 5\r\n\r\ntok-1";
        let said = relayed(refused, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
            .await
            .1;
        assert!(
            said.contains("could not be reached") && !said.contains("tok-1"),
            "{said}"
        );
    }

    #[test]
    fn only_the_relays_own_arguments_start_it() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(asked(&args(&["yardbell", "mcp-relay", "/f"])), Some("/f"));
        assert_eq!(asked(&args(&["yardbell", "serve"])), None);
        assert_eq!(asked(&args(&["yardbell"])), None);
    }
}
