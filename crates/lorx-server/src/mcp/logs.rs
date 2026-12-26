//! Bounded log reads for MCP: keep a tail so a huge job log cannot fill an agent's context.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::state::AppState;

/// Default lines returned from the end of a job log.
pub const DEFAULT_TAIL: u64 = 200;
/// Hard cap on lines per job in one tool call.
pub const MAX_TAIL: u64 = 1_000;
/// Hard cap on log text bytes in one tool call, across jobs.
pub const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LogLineOut {
    pub seq: i64,
    pub line: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct JobLogOut {
    pub job_id: String,
    pub key: String,
    pub finished: bool,
    pub lines: Vec<LogLineOut>,
    pub truncated: bool,
    pub total_lines: u64,
}

/// Reads a job's log, keeping the last `tail` lines and at most `max_bytes` of text.
pub async fn tail_job_log(
    state: &AppState,
    job_id: &str,
    key: &str,
    finished: bool,
    tail: u64,
    max_bytes: usize,
) -> Result<JobLogOut, lorx_db::Error> {
    let tail = tail.clamp(1, MAX_TAIL);
    let (rows, total) = state.store.log_tail(job_id, tail).await?;
    let mut truncated = total > rows.len() as u64;
    let mut lines: Vec<LogLineOut> = rows
        .into_iter()
        .map(|(seq, line, at)| LogLineOut { seq, line, at })
        .collect();
    trim_bytes(&mut lines, max_bytes, &mut truncated);
    Ok(JobLogOut {
        job_id: job_id.to_owned(),
        key: key.to_owned(),
        finished,
        lines,
        truncated,
        total_lines: total,
    })
}

fn trim_bytes(lines: &mut Vec<LogLineOut>, max_bytes: usize, truncated: &mut bool) {
    let mut bytes: usize = lines.iter().map(|l| l.line.len()).sum();
    while bytes > max_bytes && !lines.is_empty() {
        let dropped = lines.remove(0);
        bytes = bytes.saturating_sub(dropped.line.len());
        *truncated = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_bytes_drops_oldest_lines_first() {
        let mut lines = vec![
            LogLineOut {
                seq: 1,
                line: "aaaa".into(),
                at: Utc::now(),
            },
            LogLineOut {
                seq: 2,
                line: "bbbb".into(),
                at: Utc::now(),
            },
            LogLineOut {
                seq: 3,
                line: "cccc".into(),
                at: Utc::now(),
            },
        ];
        let mut truncated = false;
        trim_bytes(&mut lines, 8, &mut truncated);
        assert!(truncated);
        assert_eq!(lines.iter().map(|l| l.seq).collect::<Vec<_>>(), vec![2, 3]);
    }
}
