use super::store::write_private;
use super::Dispatch;
use serde_json::json;
use std::path::{Path, PathBuf};

pub const CONVERSATION_HEADER: &str = "x-yardbell-conversation";

pub(super) fn yardbell_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

impl Dispatch {
    pub(super) fn mcp_config_file(&self, id: &str) -> PathBuf {
        self.shared.dir.join("mcp").join(format!("{id}.json"))
    }

    // The user's integrations are left out on purpose: given to the agent itself, their tools would
    // run past the approval and rules. The conversation header tells Yardbell's MCP server which
    // conversation a proposal belongs to.
    pub(super) fn write_mcp_config(&self, port: u16, id: &str) -> Result<PathBuf, String> {
        let config = json!({ "mcpServers": { "yardbell": {
            "type": "http",
            "url": yardbell_url(port),
            "timeout": crate::mcp_integrations::LONGEST.as_secs() * 1000,
            "headers": {
                "Authorization": format!("Bearer {}", self.token),
                CONVERSATION_HEADER: id,
            },
        }}});
        let path = self.mcp_config_file(id);
        write_private(&path, config.to_string().as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    // What the relay reads. The agent is given only the path, so the token is not in what it is
    // started with or told.
    pub(super) fn write_relay_file(&self, port: u16, id: &str) -> Result<PathBuf, String> {
        let path = self.shared.dir.join("mcp").join(format!("{id}.relay"));
        let line = serde_json::to_vec(&super::relay::Line::new(port, &self.token, id));
        write_private(&path, &line.unwrap_or_default())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    pub(super) fn relay_to(&self, file: &Path) -> Vec<String> {
        let mut argv = self.relay.clone();
        argv.push(file.display().to_string());
        argv
    }

    // What any of the agents was given to reach Yardbell in this conversation.
    pub(super) fn forget_turn_files(&self, id: &str) {
        let mcp = self.shared.dir.join("mcp");
        for kind in ["json", "token", "prompt", "relay"] {
            let _ = std::fs::remove_file(mcp.join(format!("{id}.{kind}")));
        }
        for kept in ["gemini", "agents"] {
            let _ = std::fs::remove_dir_all(self.shared.dir.join(kept).join(id));
        }
    }
}

// Earlier versions wrote the user's keys into these files. The token in them is a new one at every
// start, so none of them is of use any more.
pub(super) fn remove_left_over(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join("mcp"));
    let _ = std::fs::remove_file(dir.join("mcp.json"));
    let _ = std::fs::remove_dir_all(dir.join("gemini"));
}
