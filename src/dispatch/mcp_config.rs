use super::store::write_private;
use super::Dispatch;
use serde_json::json;
use std::path::{Path, PathBuf};

pub(super) fn yardbell_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

impl Dispatch {
    pub(super) fn mcp_config_file(&self, id: &str) -> PathBuf {
        self.shared.dir.join("mcp").join(format!("{id}.json"))
    }

    // The user's integrations are left out on purpose: given to the agent itself, their tools would
    // run past the approval and rules. The token tells Yardbell's MCP server which conversation a
    // proposal belongs to.
    pub(super) fn write_mcp_config(
        &self,
        port: u16,
        id: &str,
        token: &str,
    ) -> Result<PathBuf, String> {
        let config = json!({ "mcpServers": { "yardbell": {
            "type": "http",
            "url": yardbell_url(port),
            "timeout": crate::mcp_integrations::LONGEST.as_secs() * 1000,
            "headers": {
                "Authorization": format!("Bearer {token}"),
            },
        }}});
        let path = self.mcp_config_file(id);
        write_private(&path, config.to_string().as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(path)
    }

    // What the relay reads. The agent is given only the path, so the token is not in what it is
    // started with or told.
    pub(super) fn write_relay_file(
        &self,
        port: u16,
        id: &str,
        token: &str,
    ) -> Result<PathBuf, String> {
        let path = self.shared.dir.join("mcp").join(format!("{id}.relay"));
        let line = serde_json::to_vec(&super::relay::Line::new(port, token));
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
        forget_token(&self.shared.dir, id);
        for kept in ["gemini", "agents"] {
            let _ = std::fs::remove_dir_all(self.shared.dir.join(kept).join(id));
        }
    }
}

// The files that hold a turn's token, whichever agent it ran on.
pub(super) fn forget_token(dir: &Path, id: &str) {
    for kind in ["json", "token", "prompt", "relay"] {
        let _ = std::fs::remove_file(dir.join("mcp").join(format!("{id}.{kind}")));
    }
    let _ = std::fs::remove_file(super::backend::gemini::settings_file(dir, id));
}

// Removes them however the turn ends, also when its agent never starts.
pub(super) struct TokenFiles {
    pub(super) dir: PathBuf,
    pub(super) id: String,
}

impl Drop for TokenFiles {
    fn drop(&mut self) {
        forget_token(&self.dir, &self.id);
    }
}

// Earlier versions wrote the user's keys into these files. The token in them ended with its turn,
// so none of them is of use any more.
pub(super) fn remove_left_over(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join("mcp"));
    let _ = std::fs::remove_file(dir.join("mcp.json"));
    let _ = std::fs::remove_dir_all(dir.join("gemini"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agents_token_file_goes_and_other_conversations_keep_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let of = |id: &str| {
            let mcp = ["json", "token", "prompt", "relay"].map(|kind| format!("mcp/{id}.{kind}"));
            let mut files: Vec<PathBuf> = mcp.iter().map(|f| dir.path().join(f)).collect();
            files.push(super::super::backend::gemini::settings_file(dir.path(), id));
            files
        };
        let (mine, theirs) = (of("mine"), of("theirs"));
        for file in mine.iter().chain(&theirs) {
            write_private(file, b"yb_x").unwrap();
        }
        drop(TokenFiles {
            dir: dir.path().into(),
            id: "mine".into(),
        });
        assert!(mine.iter().all(|f| !f.exists()));
        assert!(theirs.iter().all(|f| f.exists()));
    }
}
