/// App uninstall planner — §5 of the spec (M4).
///
/// For a given bundle_id:
///   1. Resolve app info from `mo uninstall --list`
///   2. Glob all §5.1 scatter locations (~/Library/..., LaunchAgents, etc.)
///   3. Call local Qwen3 with UNINSTALLER_SYSTEM_PROMPT
///   4. Return a typed UninstallPlan (delete / confirm / total_reclaim)

use crate::ai::prompts::UNINSTALLER_SYSTEM_PROMPT;
use crate::mole;
use crate::types::{PathEntry, UninstallPlan};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

// ── §5.1 Scatter locations ────────────────────────────────────────────────────

/// Each tuple: (template with `{}` replaced by bundle_id OR app_name, kind label).
const SCATTER_LOCATIONS: &[(&str, &str)] = &[
    ("Library/Application Support/{}", "app_support"),
    ("Library/Caches/{}", "cache"),
    ("Library/Containers/{}", "container"),
    ("Library/Group Containers/{}", "group_container"), // possibly shared — always "confirm"
    ("Library/Saved Application State/{}.savedState", "saved_state"),
    ("Library/HTTPStorages/{}", "http_storage"),
    ("Library/WebKit/{}", "webkit"),
    ("Library/Logs/{}", "log"),
    ("Library/Preferences/{}.plist", "pref"),
];

// ── Public API ────────────────────────────────────────────────────────────────

/// Plan the uninstall of the app identified by `bundle_id`.
/// Returns Err if the app is not in mole's list or Ollama is unreachable.
pub fn plan(bundle_id: &str) -> Result<UninstallPlan> {
    // 1. Resolve app from mole's known list
    let apps = mole::run_uninstall_list()
        .context("Failed to get app list from `mo uninstall --list`")?;

    let app = apps
        .iter()
        .find(|a| a.bundle_id == bundle_id)
        .ok_or_else(|| anyhow::anyhow!("App with bundle_id '{bundle_id}' not found in mole's list"))?;

    let home = dirs::home_dir().context("Cannot locate home dir")?;

    // 2. Gather leftover candidates
    let candidates = find_leftovers(&home, &app.name, bundle_id);

    // 3. Build a list of all installed app IDs for shared-resource detection
    let all_bundle_ids: Vec<String> = apps
        .iter()
        .filter(|a| a.bundle_id != bundle_id)
        .map(|a| a.bundle_id.clone())
        .take(80) // cap to keep the LLM prompt manageable
        .collect();

    // 4. Ask Qwen3 to classify each candidate
    classify_with_llm(
        &app.name,
        bundle_id,
        &app.path,
        candidates,
        &all_bundle_ids,
    )
}

// ── Leftover discovery ────────────────────────────────────────────────────────

struct Candidate {
    path: PathBuf,
    size: u64,
    kind: &'static str,
}

fn find_leftovers(home: &Path, app_name: &str, bundle_id: &str) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = Vec::new();

    // Standard scatter locations — try bundle_id first, then app display name
    for (template, kind) in SCATTER_LOCATIONS {
        for key in &[bundle_id, app_name] {
            let rel = template.replace("{}", key);
            let full = home.join(&rel);
            if full.exists() {
                let size = du_size(&full);
                found.push(Candidate { path: full, size, kind });
                break; // prefer bundle_id match; don't double-add
            }
        }
    }

    // LaunchAgents / LaunchDaemons — scan for plists referencing the bundle_id or name
    let launch_dirs = [
        home.join("Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
    ];
    for dir in &launch_dirs {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let fname = entry.file_name().to_string_lossy().to_lowercase();
                if fname.contains(&bundle_id.to_lowercase())
                    || fname.contains(&app_name.to_lowercase())
                {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    found.push(Candidate {
                        path: entry.path(),
                        size,
                        kind: "launch_agent", // WARN label
                    });
                }
            }
        }
    }

    // /var/db/receipts — package receipts
    let receipts = PathBuf::from("/var/db/receipts");
    if receipts.exists() {
        if let Ok(rd) = std::fs::read_dir(&receipts) {
            for entry in rd.flatten() {
                let fname = entry.file_name().to_string_lossy().to_lowercase();
                if fname.contains(&bundle_id.to_lowercase()) {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    found.push(Candidate {
                        path: entry.path(),
                        size,
                        kind: "receipt",
                    });
                }
            }
        }
    }

    found
}

/// Approximate directory size via `du -sk`.
fn du_size(path: &Path) -> u64 {
    let out = std::process::Command::new("du")
        .args(["-sk", &path.to_string_lossy()])
        .output()
        .ok();
    out.and_then(|o| {
        let s = String::from_utf8_lossy(&o.stdout);
        s.split_whitespace().next()?.parse::<u64>().ok()
    })
    .map(|kb| kb * 1024)
    .unwrap_or(0)
}

// ── LLM classification ────────────────────────────────────────────────────────

fn classify_with_llm(
    app_name: &str,
    bundle_id: &str,
    app_path: &str,
    candidates: Vec<Candidate>,
    other_bundle_ids: &[String],
) -> Result<UninstallPlan> {
    // If Ollama is unreachable, fall back to a conservative heuristic plan
    match try_llm_classify(app_name, bundle_id, app_path, &candidates, other_bundle_ids) {
        Ok(plan) => Ok(plan),
        Err(e) => {
            eprintln!("[DevDisk] Ollama unavailable for uninstall planning ({e}), using heuristics");
            Ok(heuristic_plan(app_name, bundle_id, app_path, candidates))
        }
    }
}

fn try_llm_classify(
    app_name: &str,
    bundle_id: &str,
    app_path: &str,
    candidates: &[Candidate],
    other_bundle_ids: &[String],
) -> Result<UninstallPlan> {
    let candidates_json: Vec<serde_json::Value> = candidates
        .iter()
        .map(|c| {
            serde_json::json!({
                "path": c.path.to_string_lossy(),
                "size": c.size,
                "kind": c.kind
            })
        })
        .collect();

    let input = serde_json::json!({
        "app": { "name": app_name, "bundle_id": bundle_id, "path": app_path },
        "candidates": candidates_json,
        "other_installed_apps": other_bundle_ids
    });

    let cfg = crate::settings::load();

    let body = serde_json::json!({
        "model": cfg.ollama_model,
        "format": "json",
        "stream": false,
        "messages": [
            { "role": "system", "content": UNINSTALLER_SYSTEM_PROMPT },
            { "role": "user",   "content": input.to_string() }
        ]
    });

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    let resp = client
        .post(format!("{}/api/chat", cfg.ollama_url.trim_end_matches('/')))
        .json(&body)
        .send()
        .context("Cannot reach Ollama for uninstall planning")?;

    anyhow::ensure!(resp.status().is_success(), "Ollama returned {}", resp.status());

    let json: serde_json::Value = resp.json()?;
    let raw = json["message"]["content"].as_str().unwrap_or("{}");

    // Strip qwen3 thinking tokens
    let content = if let Some(pos) = raw.rfind("</think>") {
        raw[pos + "</think>".len()..].trim()
    } else {
        raw.trim()
    };

    let plan_json: serde_json::Value =
        serde_json::from_str(content).context("Failed to parse uninstall plan JSON from Ollama")?;

    let parse_entries = |arr: &serde_json::Value| -> Vec<PathEntry> {
        arr.as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(PathEntry {
                            path: item["path"].as_str()?.to_string(),
                            size: item["size"].as_u64().unwrap_or(0),
                            reason: item["reason"].as_str().unwrap_or("").to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let delete_entries = parse_entries(&plan_json["delete"]);
    let confirm_entries = parse_entries(&plan_json["confirm"]);
    let total_reclaim = delete_entries.iter().map(|p| p.size).sum::<u64>()
        + confirm_entries.iter().map(|p| p.size).sum::<u64>();

    Ok(UninstallPlan {
        app: app_name.to_string(),
        bundle_id: bundle_id.to_string(),
        app_path: app_path.to_string(),
        delete: delete_entries,
        confirm: confirm_entries,
        total_reclaim,
    })
}

/// Conservative heuristic fallback when Ollama is unavailable.
/// - "group_container" and "launch_agent" go to confirm (possibly shared)
/// - Everything else goes to delete (clearly app-owned)
fn heuristic_plan(
    app_name: &str,
    bundle_id: &str,
    app_path: &str,
    candidates: Vec<Candidate>,
) -> UninstallPlan {
    let risky = ["group_container", "launch_agent", "receipt"];
    let mut delete = Vec::new();
    let mut confirm = Vec::new();
    let mut total = 0u64;

    for c in candidates {
        total += c.size;
        let entry = PathEntry {
            path: c.path.to_string_lossy().to_string(),
            size: c.size,
            reason: format!("Heuristic: kind={}", c.kind),
        };
        if risky.contains(&c.kind) {
            confirm.push(entry);
        } else {
            delete.push(entry);
        }
    }

    UninstallPlan {
        app: app_name.to_string(),
        bundle_id: bundle_id.to_string(),
        app_path: app_path.to_string(),
        delete,
        confirm,
        total_reclaim: total,
    }
}
