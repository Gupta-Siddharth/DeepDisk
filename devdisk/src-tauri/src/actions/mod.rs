/// MoleExec trait + real driver implementations (M3).
///
/// CleanDriver  — moves selected paths to the macOS Trash via the system
///                Trash API (`trash` crate → NSFileManager). Works across
///                volumes (uses per-volume .Trashes) and preserves original
///                file names so Finder "Put Back" works.
/// UninstallDriver — drives `mo uninstall [--dry-run] <name>` via expectrl PTY,
///                   answering the dialoguer y/N confirmation prompt.

pub mod restore_log;

use crate::types::{Action, ActionType, ExecReport};
use anyhow::{Context, Result};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

// ── Trait ─────────────────────────────────────────────────────────────────────

pub trait MoleExec: Send + Sync {
    fn execute(&self, actions: &[Action], dry_run: bool) -> Result<ExecReport>;
}

// ── Protected path guard ──────────────────────────────────────────────────────

/// Paths that must NEVER be trashed, even if the frontend asks.
/// Defense-in-depth: the UI should never send these, but a bug upstream
/// (e.g. a bad LLM verdict id) must not be able to delete user data roots.
fn is_protected(path: &Path) -> bool {
    // Absolute system roots that are always off-limits
    const FORBIDDEN_EXACT: &[&str] = &[
        "/", "/System", "/Library", "/Applications", "/Users", "/Volumes",
        "/private", "/usr", "/bin", "/sbin", "/etc", "/var", "/opt",
    ];
    let p = path.to_string_lossy();
    if FORBIDDEN_EXACT.iter().any(|f| *f == p) {
        return true;
    }
    if p.starts_with("/System/") {
        return true;
    }

    let Some(home) = dirs::home_dir() else {
        return true; // can't validate — refuse
    };

    // Home itself and irreplaceable user-data roots
    let home_protected = [
        "", // $HOME itself
        "Desktop",
        "Documents",
        "Pictures",
        "Movies",
        "Music",
        "Library", // the root — subdirs are fine
        "Applications",
        ".ssh",
        ".gnupg",
        ".aws",
        ".kube",
    ];
    for rel in home_protected {
        let candidate = if rel.is_empty() { home.clone() } else { home.join(rel) };
        if path == candidate {
            return true;
        }
    }
    // Never let anything inside credential dirs through either
    for secret in [".ssh", ".gnupg", ".aws", ".kube"] {
        if path.starts_with(home.join(secret)) {
            return true;
        }
    }
    false
}

// ── CleanDriver ───────────────────────────────────────────────────────────────

/// Moves each selected path to the macOS Trash (recoverable, Put Back works).
/// dry_run just reports what would happen without touching anything.
pub struct CleanDriver;

impl MoleExec for CleanDriver {
    fn execute(&self, actions: &[Action], dry_run: bool) -> Result<ExecReport> {
        let mut trashed = 0u32;
        let mut skipped = 0u32;
        let mut failed = 0u32;
        let mut freed_bytes = 0u64;
        let mut lines: Vec<String> = Vec::new();

        for action in actions {
            let p = Path::new(&action.path);

            if is_protected(p) {
                lines.push(format!("BLOCKED (protected path): {}", action.path));
                failed += 1;
                continue;
            }
            if !p.exists() {
                lines.push(format!("skip (not found): {}", action.path));
                skipped += 1;
                continue;
            }

            if dry_run {
                lines.push(format!(
                    "dry-run: would trash {} ({})",
                    action.path,
                    human_size(action.size)
                ));
                trashed += 1;
                freed_bytes += action.size;
            } else {
                match trash::delete(p) {
                    Ok(()) => {
                        lines.push(format!(
                            "trashed: {} ({})",
                            action.path,
                            human_size(action.size)
                        ));
                        trashed += 1;
                        freed_bytes += action.size;
                    }
                    Err(e) => {
                        lines.push(format!("error: {} — {e}", action.path));
                        failed += 1;
                    }
                }
            }
        }

        let report = ExecReport {
            dry_run,
            actions_attempted: actions.len(),
            removed: trashed,
            trashed,
            skipped,
            failed,
            freed_bytes,
            mole_output: lines.join("\n"),
        };

        // Append to DevDisk's own restore log (only for real runs)
        if !dry_run {
            if let Err(e) = restore_log::append_devdisk_session("clean", actions, &report) {
                eprintln!("[DevDisk] Failed to write restore log: {e}");
            }
        }

        Ok(report)
    }
}

// ── UninstallDriver ───────────────────────────────────────────────────────────

/// Drives `mo uninstall [--dry-run] <name>` over a PTY, answering the
/// dialoguer y/N confirmation prompt with "y".
/// `action.path` = the exact `uninstall_name` from `mo uninstall --list`.
pub struct UninstallDriver;

impl MoleExec for UninstallDriver {
    fn execute(&self, actions: &[Action], dry_run: bool) -> Result<ExecReport> {
        let mut removed = 0u32;
        let mut trashed_count = 0u32;
        let mut failed = 0u32;
        let mut freed_bytes = 0u64;
        let mut all_output = String::new();

        for action in actions {
            let uninstall_name = &action.path; // caller sets path = uninstall_name
            match run_uninstall(uninstall_name, dry_run) {
                Ok(line) => {
                    all_output.push_str(&line);
                    all_output.push('\n');
                    freed_bytes += action.size;
                    if dry_run {
                        removed += 1;
                    } else {
                        trashed_count += 1;
                    }
                }
                Err(e) => {
                    all_output.push_str(&format!("error: {uninstall_name} — {e}\n"));
                    failed += 1;
                }
            }
        }

        Ok(ExecReport {
            dry_run,
            actions_attempted: actions.len(),
            removed,
            trashed: trashed_count,
            skipped: 0,
            failed,
            freed_bytes,
            mole_output: all_output,
        })
    }
}

/// Run `mo uninstall [--dry-run] <name>` through a PTY, confirm with "y".
/// Returns the captured terminal output.
fn run_uninstall(uninstall_name: &str, dry_run: bool) -> Result<String> {
    let mut arg_list: Vec<&str> = vec!["uninstall"];
    if dry_run {
        arg_list.push("--dry-run");
    }
    arg_list.push(uninstall_name);

    let cmd = crate::mole::mo_command(&arg_list);

    let mut session = expectrl::Session::spawn(cmd)
        .with_context(|| format!("Failed to spawn `mo uninstall {uninstall_name}`"))?;

    // Give the TUI a short window to render the confirmation prompt
    session.set_expect_timeout(Some(Duration::from_secs(15)));

    match session.expect(expectrl::Regex("\\[y/N\\]|\\[Y/n\\]|[Pp]roceed")) {
        Ok(_) => {
            session
                .send_line("y")
                .context("Failed to send 'y' to mo uninstall prompt")?;
        }
        Err(_) => {
            // Prompt not found — dry-run may not ask, or mo reported an error early
        }
    }

    // Wait for the process to finish — uninstall can take 30+ seconds
    session.set_expect_timeout(Some(Duration::from_secs(120)));
    let _ = session.expect(expectrl::Eof);

    // Collect any remaining buffered output
    let mut buf = Vec::new();
    let _ = session.read_to_end(&mut buf);

    Ok(format!(
        "[mo uninstall {uninstall_name}]\n{}",
        String::from_utf8_lossy(&buf).trim()
    ))
}

// ── Router ────────────────────────────────────────────────────────────────────

pub fn execute(actions: Vec<Action>, dry_run: bool) -> Result<ExecReport> {
    let clean_actions: Vec<_> = actions
        .iter()
        .filter(|a| matches!(a.action_type, ActionType::Clean))
        .cloned()
        .collect();

    let uninstall_actions: Vec<_> = actions
        .iter()
        .filter(|a| matches!(a.action_type, ActionType::Uninstall))
        .cloned()
        .collect();

    let mut total_removed = 0u32;
    let mut total_trashed = 0u32;
    let mut total_skipped = 0u32;
    let mut total_failed = 0u32;
    let mut total_freed = 0u64;
    let mut all_output = String::new();

    if !clean_actions.is_empty() {
        let r = CleanDriver.execute(&clean_actions, dry_run)?;
        total_removed += r.removed;
        total_trashed += r.trashed;
        total_skipped += r.skipped;
        total_failed += r.failed;
        total_freed += r.freed_bytes;
        all_output.push_str(&r.mole_output);
        all_output.push('\n');
    }

    if !uninstall_actions.is_empty() {
        let r = UninstallDriver.execute(&uninstall_actions, dry_run)?;
        total_removed += r.removed;
        total_trashed += r.trashed;
        total_skipped += r.skipped;
        total_failed += r.failed;
        total_freed += r.freed_bytes;
        all_output.push_str(&r.mole_output);
    }

    Ok(ExecReport {
        dry_run,
        actions_attempted: actions.len(),
        removed: total_removed,
        trashed: total_trashed,
        skipped: total_skipped,
        failed: total_failed,
        freed_bytes: total_freed,
        mole_output: all_output,
    })
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000_000 {
        format!("{:.2} TB", bytes as f64 / 1e12)
    } else if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.0} MB", bytes as f64 / 1e6)
    } else {
        format!("{} KB", bytes.max(1000) / 1_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_paths_are_blocked() {
        let home = dirs::home_dir().unwrap();
        assert!(is_protected(Path::new("/")));
        assert!(is_protected(Path::new("/System")));
        assert!(is_protected(Path::new("/System/Library/Frameworks")));
        assert!(is_protected(&home));
        assert!(is_protected(&home.join("Documents")));
        assert!(is_protected(&home.join(".ssh")));
        assert!(is_protected(&home.join(".ssh/id_rsa")));
        assert!(is_protected(&home.join("Library")));
    }

    #[test]
    fn cleanable_paths_are_allowed() {
        let home = dirs::home_dir().unwrap();
        assert!(!is_protected(&home.join("Library/Caches/com.example.app")));
        assert!(!is_protected(&home.join(".gradle")));
        assert!(!is_protected(&home.join("Downloads/big-file.zip")));
        assert!(!is_protected(Path::new("/Volumes/Dev/project/node_modules")));
    }
}
