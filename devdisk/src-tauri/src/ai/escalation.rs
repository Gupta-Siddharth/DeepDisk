/// EscalationProvider trait + implementations (M5).
///
/// Two providers:
///   CodexCliEscalation — `codex exec` with ChatGPT-subscription OAuth.
///                        NO API key needed; user runs `codex login` once.
///   OpenAiEscalation   — OpenAI Chat Completions API with an API key.

use crate::types::Verdict;
use anyhow::{Context, Result};
use std::path::PathBuf;

// ── Trait ─────────────────────────────────────────────────────────────────────

pub trait EscalationProvider: Send + Sync {
    /// Send the inventory subset (as JSON) to the LLM and return verdicts.
    fn escalate(&self, subset_json: &str) -> Result<Vec<Verdict>>;

    /// Make a minimal REAL round-trip to verify the provider actually works.
    /// Unlike `codex login status` (which can report a stale/revoked session as
    /// "logged in"), this proves the token/key is currently valid. Returns a
    /// short success label (e.g. the model name) or a descriptive error.
    fn test_connection(&self) -> Result<String>;
}

/// Result of a Settings → "Test connection" probe, surfaced to the UI.
#[derive(serde::Serialize)]
pub struct AiTestResult {
    pub ok: bool,
    pub provider: String,
    pub detail: String,
}

/// Build the configured provider and run a live connection test.
pub fn test_ai_connection(cfg: &crate::settings::Settings) -> AiTestResult {
    let (provider_label, provider): (&str, Option<Box<dyn EscalationProvider>>) =
        match cfg.escalation_provider.as_str() {
            "openai" => (
                "OpenAI API",
                OpenAiEscalation::from_settings(cfg).map(|p| Box::new(p) as Box<dyn EscalationProvider>),
            ),
            _ => (
                "Codex CLI",
                CodexCliEscalation::from_settings(cfg).map(|p| Box::new(p) as Box<dyn EscalationProvider>),
            ),
        };

    let Some(provider) = provider else {
        return AiTestResult {
            ok: false,
            provider: provider_label.to_string(),
            detail: if provider_label == "OpenAI API" {
                "No API key — set one in Settings or export OPENAI_API_KEY.".to_string()
            } else {
                "Codex CLI not found — run `npm i -g @openai/codex` then `codex login`.".to_string()
            },
        };
    };

    match provider.test_connection() {
        Ok(detail) => AiTestResult { ok: true, provider: provider_label.to_string(), detail },
        Err(e) => AiTestResult { ok: false, provider: provider_label.to_string(), detail: e.to_string() },
    }
}

// ── Codex CLI escalation (ChatGPT-subscription OAuth, no API key) ─────────────

/// Find the `codex` binary. GUI apps don't inherit the shell PATH, so we
/// check the usual install locations including nvm-managed node versions.
pub fn find_codex(configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        let p = PathBuf::from(configured.trim());
        if p.exists() {
            return Some(p);
        }
    }
    // which (works when launched from a terminal)
    if let Ok(out) = std::process::Command::new("which").arg("codex").output() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() && PathBuf::from(&s).exists() {
            return Some(PathBuf::from(s));
        }
    }
    let home = dirs::home_dir()?;
    // Fixed locations
    for cand in [
        PathBuf::from("/opt/homebrew/bin/codex"),
        PathBuf::from("/usr/local/bin/codex"),
        home.join(".local/bin/codex"),
        home.join("bin/codex"),
    ] {
        if cand.exists() {
            return Some(cand);
        }
    }
    // nvm-managed node versions — pick the highest version that has codex
    let nvm = home.join(".nvm/versions/node");
    if let Ok(rd) = std::fs::read_dir(&nvm) {
        let mut versions: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path().join("bin/codex"))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        if let Some(p) = versions.pop() {
            return Some(p);
        }
    }
    None
}

/// Status of the Codex CLI for the Settings UI.
#[derive(serde::Serialize)]
pub struct CodexStatus {
    pub found: bool,
    pub path: String,
    pub version: String,
    pub logged_in: bool,
    pub auth_mode: String,
}

pub fn check_codex(configured: &str) -> CodexStatus {
    let Some(bin) = find_codex(configured) else {
        return CodexStatus {
            found: false,
            path: String::new(),
            version: String::new(),
            logged_in: false,
            auth_mode: String::new(),
        };
    };
    // codex's npm wrapper is `#!/usr/bin/env node` — GUI apps have a bare
    // PATH without node, so inject the discovered tool bin dirs.
    let path_env = crate::system::tool_flush::child_path_env();
    let version = std::process::Command::new(&bin)
        .arg("--version")
        .env("PATH", &path_env)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let login_out = std::process::Command::new(&bin)
        .args(["login", "status"])
        .env("PATH", &path_env)
        .output()
        .ok()
        .map(|o| {
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        })
        .unwrap_or_default();
    let logged_in = login_out.to_lowercase().contains("logged in");
    let auth_mode = if login_out.contains("ChatGPT") {
        "ChatGPT subscription (OAuth)".to_string()
    } else if logged_in {
        "API key".to_string()
    } else {
        String::new()
    };
    CodexStatus {
        found: true,
        path: bin.to_string_lossy().to_string(),
        version,
        logged_in,
        auth_mode,
    }
}

/// JSON Schema for the verdicts response — enforced via `--output-schema`.
const VERDICTS_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "verdicts": {
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "id": {"type": "string"},
          "category": {"type": "string", "enum": ["regenerable","rebuildable","cache","model-weights","config","risky","unknown"]},
          "safety": {"type": "string", "enum": ["safe","confirm","keep"]},
          "reclaim": {"type": "number"},
          "regen": {"type": "string"},
          "reason": {"type": "string"},
          "confidence": {"type": "number"}
        },
        "required": ["id", "category", "safety", "reclaim", "regen", "reason", "confidence"],
        "additionalProperties": false
      }
    }
  },
  "required": ["verdicts"],
  "additionalProperties": false
}"#;

pub struct CodexCliEscalation {
    bin: PathBuf,
    /// Model passed via `-m` (empty = let codex use its config.toml default).
    model: String,
}

impl CodexCliEscalation {
    /// Returns Some(Self) if the codex binary can be located.
    pub fn from_settings(cfg: &crate::settings::Settings) -> Option<Self> {
        find_codex(&cfg.codex_path).map(|bin| Self {
            bin,
            model: cfg.codex_model.trim().to_string(),
        })
    }
}

/// Curated list of models accepted by `codex exec -m`, merged with whatever
/// default the user configured in ~/.codex/config.toml. The Codex CLI has no
/// "list models" subcommand, so this is the best available source of truth.
pub fn list_codex_models() -> Vec<String> {
    let mut models: Vec<String> = vec![
        "gpt-5.5-codex".into(),
        "gpt-5.5".into(),
        "gpt-5.4-codex".into(),
        "gpt-5.4".into(),
        "gpt-5.5-codex-mini".into(),
    ];
    // Prepend the user's configured default so it is always selectable.
    if let Some(home) = dirs::home_dir() {
        if let Ok(cfg) = std::fs::read_to_string(home.join(".codex/config.toml")) {
            for line in cfg.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("model") {
                    let rest = rest.trim_start();
                    if let Some(val) = rest.strip_prefix('=') {
                        let val = val.trim().trim_matches('"').to_string();
                        if !val.is_empty() && !models.contains(&val) {
                            models.insert(0, val);
                        }
                        break; // only the top-level `model =` key
                    }
                }
            }
        }
    }
    models
}

impl EscalationProvider for CodexCliEscalation {
    fn escalate(&self, subset_json: &str) -> Result<Vec<Verdict>> {
        use crate::ai::prompts::CATEGORIZER_SYSTEM_PROMPT;
        use std::io::Write;

        let tmp = std::env::temp_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let out_file = tmp.join(format!("devdisk-codex-out-{stamp}.json"));
        let schema_file = tmp.join(format!("devdisk-codex-schema-{stamp}.json"));
        std::fs::write(&schema_file, VERDICTS_SCHEMA).context("Write codex schema file")?;

        let prompt = format!(
            "{CATEGORIZER_SYSTEM_PROMPT}\n\nReturn the verdicts wrapped as {{\"verdicts\": [...]}}.\n\nInventory items:\n{subset_json}"
        );

        // Read-only sandbox: codex is used purely as a classifier here —
        // it must never run commands or write to disk.
        let mut args: Vec<String> = vec![
            "exec".into(),
            "--skip-git-repo-check".into(),
            "--ephemeral".into(),
            "-s".into(), "read-only".into(),
            "--color".into(), "never".into(),
            "-o".into(), out_file.to_string_lossy().into_owned(),
            "--output-schema".into(), schema_file.to_string_lossy().into_owned(),
        ];
        if !self.model.is_empty() {
            args.push("-m".into());
            args.push(self.model.clone());
        }
        args.push("-".into()); // read prompt from stdin (avoids arg-length limits)

        let mut child = std::process::Command::new(&self.bin)
            .env("PATH", crate::system::tool_flush::child_path_env())
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("Failed to spawn codex exec — is the Codex CLI installed?")?;

        child
            .stdin
            .as_mut()
            .context("codex stdin unavailable")?
            .write_all(prompt.as_bytes())
            .context("Failed to write prompt to codex")?;
        drop(child.stdin.take());

        let output = child.wait_with_output().context("codex exec did not complete")?;
        let _ = std::fs::remove_file(&schema_file);

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            let _ = std::fs::remove_file(&out_file);
            anyhow::bail!(
                "codex exec failed ({}): {}",
                output.status,
                err.lines().last().unwrap_or("").trim()
            );
        }

        let content = std::fs::read_to_string(&out_file)
            .context("codex produced no output file")?;
        let _ = std::fs::remove_file(&out_file);

        // Wrapped {"verdicts": [...]} per schema; lenient parse tolerates a bare
        // array, alien wrappers, and per-item type drift (float reclaim, …).
        let parsed: serde_json::Value =
            serde_json::from_str(content.trim()).context("codex output is not valid JSON")?;
        Ok(crate::ai::items::lenient_verdicts(&parsed))
    }

    fn test_connection(&self) -> Result<String> {
        use std::io::Write;

        // Minimal real round-trip: a trivial prompt with no schema. If the OAuth
        // token is revoked this returns the actual 401 / "refresh token revoked"
        // error instead of the false "logged in" that `login status` reports.
        let mut args: Vec<String> = vec![
            "exec".into(),
            "--skip-git-repo-check".into(),
            "--ephemeral".into(),
            "-s".into(), "read-only".into(),
            "--color".into(), "never".into(),
        ];
        if !self.model.is_empty() {
            args.push("-m".into());
            args.push(self.model.clone());
        }
        args.push("-".into());

        let mut child = std::process::Command::new(&self.bin)
            .env("PATH", crate::system::tool_flush::child_path_env())
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("Failed to spawn codex exec — is the Codex CLI installed?")?;

        child
            .stdin
            .as_mut()
            .context("codex stdin unavailable")?
            .write_all(b"Reply with exactly: OK")
            .context("Failed to write prompt to codex")?;
        drop(child.stdin.take());

        let output = child.wait_with_output().context("codex exec did not complete")?;
        if output.status.success() {
            let model = if self.model.is_empty() { "default model".to_string() } else { self.model.clone() };
            return Ok(format!("Codex CLI reachable · {model} responded"));
        }

        // Surface the real, actionable failure (e.g. revoked token → re-login).
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr
            .lines()
            .rev()
            .find(|l| l.to_lowercase().contains("error") || l.contains("token") || l.contains("401"))
            .or_else(|| stderr.lines().last())
            .unwrap_or("")
            .trim();
        let hint = if stderr.contains("revoked") || stderr.contains("invalidated") || stderr.contains("401") || stderr.contains("sign in again") {
            "  →  Run `codex logout && codex login` in Terminal to re-authenticate."
        } else {
            ""
        };
        anyhow::bail!("{last}{hint}")
    }
}

#[cfg(test)]
mod codex_tests {
    /// Functional: check_codex must detect the ChatGPT-OAuth login (codex is
    /// a node launcher script — needs injected PATH; regression guard).
    #[test]
    fn codex_login_detected() {
        let st = super::check_codex("");
        assert!(st.found, "codex binary should be found");
        assert!(st.logged_in, "logged-in state must be detected (auth_mode={:?})", st.auth_mode);
    }
}

// ── OpenAI GPT escalation ─────────────────────────────────────────────────────

/// Uses GPT-4o-mini via the OpenAI Chat Completions API.
/// Activated only when `OPENAI_API_KEY` is present in the environment.
pub struct OpenAiEscalation {
    api_key: String,
    model: String,
}

impl OpenAiEscalation {
    /// Returns Some(Self) if OPENAI_API_KEY is set, otherwise None.
    pub fn new_from_env() -> Option<Self> {
        std::env::var("OPENAI_API_KEY").ok().map(|key| Self {
            api_key: key,
            model: "gpt-4o-mini".to_string(),
        })
    }

    /// Build from user settings (UI-configured key wins over env var).
    pub fn from_settings(cfg: &crate::settings::Settings) -> Option<Self> {
        crate::settings::effective_openai_key(cfg).map(|key| Self {
            api_key: key,
            model: cfg.openai_model.clone(),
        })
    }
}

impl EscalationProvider for OpenAiEscalation {
    fn escalate(&self, subset_json: &str) -> Result<Vec<Verdict>> {
        use crate::ai::prompts::CATEGORIZER_SYSTEM_PROMPT;

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(300)) // full-inventory classification
            .build()?;

        // response_format json_object forces the model to output pure JSON
        let body = serde_json::json!({
            "model": self.model,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": CATEGORIZER_SYSTEM_PROMPT },
                { "role": "user",   "content": subset_json }
            ]
        });

        let resp = client
            .post("https://api.openai.com/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()?;

        if !resp.status().is_success() {
            let status = resp.status();
            let msg = resp.text().unwrap_or_default();
            anyhow::bail!("OpenAI API error {status}: {msg}");
        }

        let json: serde_json::Value = resp.json()?;
        let content = json["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("[]");

        // GPT with json_object may return {"verdicts": [...]} or a direct array —
        // use the shared lenient extractor.
        let obj: serde_json::Value =
            serde_json::from_str(content).context("OpenAI output is not valid JSON")?;
        Ok(crate::ai::items::lenient_verdicts(&obj))
    }

    fn test_connection(&self) -> Result<String> {
        // Minimal real call — proves the key is valid and the model is allowed.
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()?;

        let body = serde_json::json!({
            "model": self.model,
            "max_tokens": 1,
            "messages": [{ "role": "user", "content": "ping" }]
        });

        let resp = client
            .post("https://api.openai.com/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .context("Could not reach api.openai.com")?;

        if resp.status().is_success() {
            return Ok(format!("OpenAI API reachable · {} authorized", self.model));
        }
        let status = resp.status();
        let msg = resp.text().unwrap_or_default();
        let detail = serde_json::from_str::<serde_json::Value>(&msg)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(String::from))
            .unwrap_or(msg);
        let hint = if status.as_u16() == 401 {
            "  →  Check the API key in Settings."
        } else { "" };
        anyhow::bail!("OpenAI API error {status}: {detail}{hint}")
    }
}
