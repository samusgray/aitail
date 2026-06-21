pub mod claude;
pub mod codex;
pub mod common_jsonl;

pub(crate) use claude::iso_to_millis as claude_ts;

use crate::event::{Record, SessionId, Source};
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct SessionMeta {
    pub id: SessionId,
    pub source: Source,
    pub path: PathBuf,
    pub cwd: String,
    pub last_modified: SystemTime,
    pub size: u64,
}

pub trait Adapter: Send + Sync {
    fn source(&self) -> Source;
    fn discover(&self) -> Vec<SessionMeta>;
    fn parse(&self, line: &str, session_id: &SessionId) -> Vec<Record>;
}
