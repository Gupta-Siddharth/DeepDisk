/// First-launch setup — checks and installs all prerequisites.
///
/// Dependency chain:
///   Homebrew  →  mole (mo)  →  Codex CLI login (or OpenAI API key)
///
/// All install functions stream output line-by-line via a Tauri AppHandle event
/// so the frontend can show a live progress log.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

// ── Status struct returned to the frontend ────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetupStatus {
    pub homebrew_installed: bool,
    pub homebrew_path: String,
    pub mole_installed: bool,
    pub mole_path: String,
    pub mole_version: String,
    /// GPT engine readiness — Codex CLI (ChatGPT OAuth) or an OpenAI API key.
    pub codex_found: bool,
    pub codex_logged_in: bool,
    pub codex_detail: String,
    pub openai_key_present: bool,
    pub ai_ready: bool,
    pub full_disk_access: bool,
    pub all_ready: bool,
}

// ── Binary discovery ──────────────────────────────────────────────────────────

/// Homebrew prefix on Apple Silicon is /opt/homebrew; Intel is /usr/local.
pub fn find_brew() -> Option<PathBuf> {
    for candidate in &[
        "/opt/homebrew/bin/brew",
        "/usr/local/bin/brew",
    ] {
        let p = Path::new(candidate);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Find `mo` — check known Homebrew paths first, then PATH.
pub fn find_mo() -> Option<PathBuf> {
    for candidate in &[
        "/opt/homebrew/bin/mo",
        "/usr/local/bin/mo",
    ] {
        let p = Path::new(candidate);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    // Also check PATH via `which`
    if let Ok(out) = std::process::Command::new("which").arg("mo").output() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

// ── Check everything ──────────────────────────────────────────────────────────

pub fn check_setup() -> SetupStatus {
    let brew = find_brew();
    let mo = find_mo();

    let mole_version = mo.as_ref()
        .and_then(|p| {
            std::process::Command::new(p)
                .arg("--version")
                .output()
                .ok()
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
        })
        .unwrap_or_default();

    // GPT engine: Codex CLI (ChatGPT subscription OAuth) or an OpenAI API key.
    let cfg = crate::settings::load();
    let codex = crate::ai::escalation::check_codex(&cfg.codex_path);
    let openai_key_present = crate::settings::effective_openai_key(&cfg).is_some();
    let ai_ready = (codex.found && codex.logged_in) || openai_key_present;
    let codex_detail = if codex.found && codex.logged_in {
        format!("{} — {}", codex.version, codex.auth_mode)
    } else if codex.found {
        "found, not logged in — run `codex login`".to_string()
    } else {
        "not installed — npm i -g @openai/codex".to_string()
    };

    let full_disk_access = check_full_disk_access();

    let all_ready = mo.is_some() && ai_ready && full_disk_access;

    SetupStatus {
        homebrew_installed: brew.is_some(),
        homebrew_path: brew.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        mole_installed: mo.is_some(),
        mole_path: mo.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        mole_version,
        codex_found: codex.found,
        codex_logged_in: codex.logged_in,
        codex_detail,
        openai_key_present,
        ai_ready,
        full_disk_access,
        all_ready,
    }
}

/// Full Disk Access check. ~/Library/Application Support is readable WITHOUT
/// FDA, so probing it gives false positives. The reliable probes are the
/// TCC-protected dirs: ~/Library/Safari, ~/Library/Mail, Time Machine prefs.
/// Reading ANY of them succeeding ⇒ FDA granted.
fn check_full_disk_access() -> bool {
    let home = match dirs::home_dir() {
        Some(h) => h,
        None => return false,
    };
    let probes = [
        home.join("Library/Safari"),
        home.join("Library/Mail"),
        home.join("Library/Cookies"),
    ];
    probes.iter().any(|p| {
        // Only count an existing dir we can actually enumerate
        p.exists() && std::fs::read_dir(p).is_ok()
    })
}

// ── Streaming installers ──────────────────────────────────────────────────────

/// Install a Homebrew formula, streaming each line to the "install-log" event.
pub async fn brew_install(app: &AppHandle, formula: &str) -> Result<()> {
    let brew = find_brew()
        .ok_or_else(|| anyhow::anyhow!("Homebrew not found — install it from https://brew.sh"))?;

    emit_log(app, &format!("→ Running: brew install {formula}"));

    let mut child = Command::new(&brew)
        .args(["install", formula])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to spawn brew install {formula}"))?;

    // Stream stdout
    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            emit_log(app, &line);
        }
    }
    // Capture stderr too (brew writes progress there)
    if let Some(stderr) = child.stderr.take() {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            emit_log(app, &line);
        }
    }

    let status = child.wait().await.context("brew install did not complete")?;
    if !status.success() {
        anyhow::bail!("brew install {formula} failed (exit {})", status);
    }

    emit_log(app, &format!("✓ {formula} installed"));
    Ok(())
}

fn emit_log(app: &AppHandle, msg: &str) {
    let _ = app.emit("install-log", msg.to_string());
}

// ── Mo binary path for mole runner ───────────────────────────────────────────

/// Resolve the `mo` binary path at runtime, preferring brew locations.
/// Called once at startup and cached in MO_PATH.
pub fn resolve_mo_path() -> String {
    find_mo()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "mo".to_string())
}
