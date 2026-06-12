/// User settings — persisted at ~/.devdisk/settings.json.
/// Read on demand (cheap) so blocking and async code can both call `load()`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // ── AI engine ─────────────────────────────────────────────────────────────
    pub ollama_url: String,
    pub ollama_model: String,
    /// Verdicts below this confidence are escalated (spec §4.1).
    pub confidence_threshold: f32,
    pub escalation_enabled: bool,
    /// "codex" = Codex CLI with ChatGPT-subscription OAuth (no API key);
    /// "openai" = OpenAI API with key.
    pub escalation_provider: String,
    /// Optional explicit path to the `codex` binary (empty = auto-detect).
    pub codex_path: String,
    /// Model passed to `codex exec -m` (empty = Codex CLI default from ~/.codex/config.toml).
    pub codex_model: String,
    pub openai_api_key: String,
    pub openai_model: String,

    // ── Cleaning behaviour ────────────────────────────────────────────────────
    /// Dry-run preview mode is the default for every clean button.
    pub default_dry_run: bool,
    /// After a successful live clean, also empty the macOS Trash so the
    /// space is reclaimed immediately (opt-in; Trash-only is the safe default).
    pub empty_trash_after_clean: bool,

    // ── Scanning defaults ─────────────────────────────────────────────────────
    pub large_file_min_mb: u64,
    pub scan_root: String,

    // ── Alerts ────────────────────────────────────────────────────────────────
    /// Notify when the boot volume usage exceeds this percentage (0 = off).
    pub disk_alert_percent: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ollama_url: "http://localhost:11434".into(),
            ollama_model: "qwen3".into(),
            confidence_threshold: 0.8,
            escalation_enabled: false,
            escalation_provider: "codex".into(),
            codex_path: String::new(),
            codex_model: "gpt-5.5".into(),
            openai_api_key: String::new(),
            openai_model: "gpt-4o-mini".into(),
            default_dry_run: true,
            empty_trash_after_clean: false,
            large_file_min_mb: 100,
            scan_root: "~".into(),
            disk_alert_percent: 90.0,
        }
    }
}

fn settings_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Cannot locate home dir")?;
    let dir = home.join(".devdisk");
    std::fs::create_dir_all(&dir).context("Cannot create ~/.devdisk")?;
    Ok(dir.join("settings.json"))
}

/// Load settings; missing file or parse errors fall back to defaults
/// (never blocks app startup on a corrupt file).
pub fn load() -> Settings {
    let Ok(path) = settings_path() else { return Settings::default() };
    let Ok(content) = std::fs::read_to_string(&path) else { return Settings::default() };
    serde_json::from_str(&content).unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<()> {
    let path = settings_path()?;
    let json = serde_json::to_string_pretty(s).context("Serialize settings")?;
    std::fs::write(&path, json).context("Write settings.json")?;
    Ok(())
}

/// Effective OpenAI key: settings first, env var as fallback.
pub fn effective_openai_key(s: &Settings) -> Option<String> {
    if !s.openai_api_key.trim().is_empty() {
        return Some(s.openai_api_key.trim().to_string());
    }
    std::env::var("OPENAI_API_KEY").ok().filter(|k| !k.is_empty())
}
