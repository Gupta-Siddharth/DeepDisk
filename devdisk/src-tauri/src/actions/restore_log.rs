/// Restore log — two sources, merged (spec §8):
///   1. DevDisk's own append-only JSONL at ~/.devdisk/restore-log.jsonl
///      (every CleanDriver trash session, with per-path detail)
///   2. `mo history --json` (mole-driven uninstalls / cleans)
///
/// Entries are merged and sorted newest-first.

use crate::mole;
use crate::types::{Action, ExecReport, RestoreActions, RestoreEntry};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

// ── DevDisk's own JSONL session record ────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize)]
struct DevDiskSession {
    command: String, // "clean"
    started_at: String,
    ended_at: String,
    freed_bytes: u64,
    trashed: u32,
    skipped: u32,
    failed: u32,
    paths: Vec<String>,
}

fn log_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Cannot locate home dir")?;
    let dir = home.join(".devdisk");
    std::fs::create_dir_all(&dir).context("Cannot create ~/.devdisk")?;
    Ok(dir.join("restore-log.jsonl"))
}

/// Append a completed (non-dry-run) session to the JSONL log.
pub fn append_devdisk_session(
    command: &str,
    actions: &[Action],
    report: &ExecReport,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let session = DevDiskSession {
        command: command.to_string(),
        started_at: now.clone(),
        ended_at: now,
        freed_bytes: report.freed_bytes,
        trashed: report.trashed,
        skipped: report.skipped,
        failed: report.failed,
        paths: actions.iter().map(|a| a.path.clone()).collect(),
    };

    let line = serde_json::to_string(&session).context("Serialize restore-log entry")?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path()?)
        .context("Open restore-log.jsonl for append")?;
    writeln!(f, "{line}").context("Write restore-log entry")?;
    Ok(())
}

fn read_devdisk_sessions() -> Vec<RestoreEntry> {
    let Ok(path) = log_path() else { return vec![] };
    let Ok(content) = std::fs::read_to_string(&path) else { return vec![] };

    content
        .lines()
        .filter_map(|l| serde_json::from_str::<DevDiskSession>(l).ok())
        .map(|s| RestoreEntry {
            command: format!("devdisk {}", s.command),
            started_at: s.started_at,
            ended_at: s.ended_at,
            size: human_size(s.freed_bytes),
            operation_count: s.trashed + s.skipped + s.failed,
            actions: RestoreActions {
                removed: 0,
                trashed: s.trashed,
                skipped: s.skipped,
                failed: s.failed,
                rebuilt: 0,
                other: 0,
            },
        })
        .collect()
}

// ── Merged read ───────────────────────────────────────────────────────────────

/// Read up to `limit` past cleanup sessions: mole history + DevDisk's own log,
/// merged and sorted newest-first.
pub fn read_restore_log(limit: u32) -> Result<Vec<RestoreEntry>> {
    let mut entries: Vec<RestoreEntry> = Vec::new();

    // mole history is best-effort — DevDisk's own log must still show
    match mole::run_history(limit) {
        Ok(history) => {
            entries.extend(history.sessions.into_iter().map(|s| RestoreEntry {
                command: s.command,
                started_at: s.started_at,
                ended_at: s.ended_at,
                size: s.size,
                operation_count: s.operation_count,
                actions: RestoreActions {
                    removed: s.actions.removed,
                    trashed: s.actions.trashed,
                    skipped: s.actions.skipped,
                    failed: s.actions.failed,
                    rebuilt: s.actions.rebuilt,
                    other: s.actions.other,
                },
            }));
        }
        Err(e) => eprintln!("[DevDisk] mo history unavailable: {e}"),
    }

    entries.extend(read_devdisk_sessions());

    // Newest first (RFC3339 strings sort lexicographically)
    entries.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    entries.truncate(limit as usize);

    Ok(entries)
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.0} MB", bytes as f64 / 1e6)
    } else if bytes >= 1_000 {
        format!("{} KB", bytes / 1_000)
    } else {
        format!("{bytes} B")
    }
}
