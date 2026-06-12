/// AI categorizer — direct GPT classification.
/// The whole inventory goes to the configured provider in ONE call:
///   "codex"  → Codex CLI with ChatGPT-subscription OAuth (no API key)
///   "openai" → OpenAI Chat Completions API with a key
/// (The slow local-Ollama path was removed — GPT classifies ~130 items in
///  under a minute vs. 30+ minutes for a small local model.)

pub mod escalation;
pub mod items;
pub mod prompts;

use crate::types::{Inventory, Verdict};
use anyhow::Result;
use escalation::EscalationProvider;

pub async fn categorize(inventory: &Inventory) -> Result<Vec<Verdict>> {
    let cfg = crate::settings::load();

    let flat = items::flatten_inventory(inventory);
    if flat.is_empty() {
        return Ok(vec![]);
    }

    let provider: Box<dyn EscalationProvider> = match cfg.escalation_provider.as_str() {
        "openai" => Box::new(
            escalation::OpenAiEscalation::from_settings(&cfg).ok_or_else(|| {
                anyhow::anyhow!(
                    "OpenAI API key missing — set it in Settings → AI Engine or export OPENAI_API_KEY"
                )
            })?,
        ),
        _ => Box::new(
            escalation::CodexCliEscalation::from_settings(&cfg).ok_or_else(|| {
                anyhow::anyhow!(
                    "Codex CLI not found — run `npm i -g @openai/codex` then `codex login`, \
                     or set the binary path in Settings → AI Engine"
                )
            })?,
        ),
    };

    let payload = serde_json::to_string(&flat)?;
    // CLI/API calls are blocking — run them off the async thread.
    tokio::task::spawn_blocking(move || provider.escalate(&payload))
        .await
        .map_err(|e| anyhow::anyhow!("AI task join error: {e}"))?
}
