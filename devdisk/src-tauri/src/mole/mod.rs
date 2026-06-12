/// Thin wrappers around `mo` CLI commands.
/// All functions are synchronous — callers wrap in spawn_blocking when async context needed.

pub mod types;

use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use types::{MoleAnalyzeResult, MoleApp, MoleHistory, MoleStatus};

/// Cached path to the `mo` binary, resolved once at startup.
static MO_PATH: OnceLock<String> = OnceLock::new();

/// Initialise the cached path. Call once from main() before any mole operations.
pub fn init_mo_path(path: String) {
    MO_PATH.get_or_init(|| path);
}

/// Build a Command pointing at the correct `mo` binary.
fn mo() -> Command {
    let path = MO_PATH.get().map(|s| s.as_str()).unwrap_or("mo");
    Command::new(path)
}

/// Build a Command with the given arguments, using the cached `mo` path.
/// Used by drivers that need to pass a prepared Command to expectrl::Session::spawn.
pub fn mo_command(args: &[&str]) -> Command {
    let mut cmd = mo();
    for arg in args {
        cmd.arg(arg);
    }
    cmd
}

/// Run `mo analyze --json <path>`. Returns Err if the path is inaccessible or
/// mole fails. Callers should `.ok()` for optional/non-critical roots.
pub fn run_analyze(path: &Path) -> Result<MoleAnalyzeResult> {
    let path_str = path.to_string_lossy();
    let output = mo()
        .args(["analyze", "--json", &path_str])
        .output()
        .with_context(|| format!("Failed to spawn `mo analyze --json {path_str}`"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("mo analyze failed for {path_str}: {stderr}");
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout)
        .with_context(|| format!("Failed to parse mo analyze output for {path_str}"))
}

/// Run `mo status --json` to get volume/disk info.
pub fn run_status() -> Result<MoleStatus> {
    let output = mo()
        .args(["status", "--json"])
        .output()
        .context("Failed to spawn `mo status --json`")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).context("Failed to parse mo status output")
}

/// Run `mo status --json` and return the raw JSON value — used by the full
/// status dashboard which reads many optional/evolving fields.
pub fn run_status_raw() -> Result<serde_json::Value> {
    let output = mo()
        .args(["status", "--json"])
        .output()
        .context("Failed to spawn `mo status --json`")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).context("Failed to parse mo status output")
}

/// Run `mo history --json --limit N` to get past cleanup sessions.
pub fn run_history(limit: u32) -> Result<MoleHistory> {
    let limit_str = limit.to_string();
    let output = mo()
        .args(["history", "--json", "--limit", &limit_str])
        .output()
        .context("Failed to spawn `mo history --json`")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).context("Failed to parse mo history output")
}

/// Run `mo optimize --dry-run` with stdin closed — completes non-interactively
/// and prints a full diagnosis + preview of what optimization would do.
pub fn run_optimize_preview() -> Result<String> {
    let output = mo()
        .args(["optimize", "--dry-run"])
        .stdin(std::process::Stdio::null())
        .output()
        .context("Failed to spawn `mo optimize --dry-run`")?;

    let text = String::from_utf8_lossy(&output.stdout);
    Ok(strip_ansi(&text))
}

/// Drive a real `mo optimize` over a PTY, auto-confirming any y/N prompts.
/// Returns the captured (ANSI-stripped) output.
pub fn run_optimize() -> Result<String> {
    use std::io::Read;
    let cmd = mo_command(&["optimize"]);
    let mut session = expectrl::Session::spawn(cmd)
        .context("Failed to spawn `mo optimize`")?;

    // Answer up to a handful of confirmation prompts, then wait for EOF.
    session.set_expect_timeout(Some(std::time::Duration::from_secs(20)));
    for _ in 0..5 {
        match session.expect(expectrl::Regex("\\[y/N\\]|\\[Y/n\\]|[Pp]roceed|[Cc]ontinue\\?")) {
            Ok(_) => { let _ = session.send_line("y"); }
            Err(_) => break, // no more prompts
        }
    }
    session.set_expect_timeout(Some(std::time::Duration::from_secs(300)));
    let _ = session.expect(expectrl::Eof);

    let mut buf = Vec::new();
    let _ = session.read_to_end(&mut buf);
    Ok(strip_ansi(&String::from_utf8_lossy(&buf)))
}

/// Remove ANSI escape sequences and TUI control characters from CLI output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // Skip CSI/OSC sequence: ESC [ … letter   or ESC ] … BEL
            if let Some(&next) = chars.peek() {
                if next == '[' {
                    chars.next();
                    for c2 in chars.by_ref() {
                        if c2.is_ascii_alphabetic() { break; }
                    }
                    continue;
                }
            }
            continue;
        }
        if c == '\r' { continue; }
        out.push(c);
    }
    out
}

/// Run `mo uninstall --list` to get the full app list with exact uninstall names.
pub fn run_uninstall_list() -> Result<Vec<MoleApp>> {
    let output = mo()
        .args(["uninstall", "--list"])
        .output()
        .context("Failed to spawn `mo uninstall --list`")?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).context("Failed to parse mo uninstall --list output")
}
