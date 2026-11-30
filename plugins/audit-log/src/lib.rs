//! Core plugin `audit-log`: appends every agent event of every run to a file
//! as one JSON line (the event's serialized form, e.g.
//! `{"type":"tool_execution_end",...}`). Streaming deltas (`message_update`)
//! are left out to keep the file small.
//!
//! Configuration: `AUDIT_LOG_PATH` (required), the file to append to.

use giggle_harness::{AgentEvent, BoxFuture, Plugin};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

const PATH_VAR: &str = "AUDIT_LOG_PATH";

/// The plugin constructor the compiler calls.
pub fn plugin() -> Result<Arc<dyn Plugin>, String> {
    let path = std::env::var(PATH_VAR)
        .ok()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| format!("missing required environment variable {PATH_VAR}"))?;
    Ok(Arc::new(AuditLog::open(Path::new(&path))?))
}

pub struct AuditLog {
    file: Mutex<File>,
}

impl AuditLog {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|err| format!("cannot open {}: {err}", path.display()))?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }
}

impl Plugin for AuditLog {
    fn name(&self) -> &str {
        "audit-log"
    }

    fn on_event(&self, event: AgentEvent) -> BoxFuture<()> {
        if !matches!(event, AgentEvent::MessageUpdate { .. })
            && let Ok(mut line) = serde_json::to_string(&event)
        {
            line.push('\n');
            let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(err) = file.write_all(line.as_bytes()) {
                eprintln!("audit-log: write failed: {err}");
            }
        }
        Box::pin(async {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_one_json_line_per_event() {
        let dir = std::env::temp_dir().join(format!("audit-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        let _ = std::fs::remove_file(&path);
        let log = AuditLog::open(&path).unwrap();
        log.on_event(AgentEvent::AgentStart).await;
        log.on_event(AgentEvent::TurnStart).await;
        let text = std::fs::read_to_string(&path).unwrap();
        let types: Vec<String> = text
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["type"].to_string())
            .collect();
        assert_eq!(types, ["\"agent_start\"", "\"turn_start\""]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
