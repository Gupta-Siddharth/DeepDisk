/// #[tauri::command] surface — §6 of the spec.
/// All commands are now fully wired:
///   scan         → M1 inventory builder
///   categorize   → M2 Qwen3 + M5 OpenAI escalation
///   plan_uninstall → M4 leftover glob + LLM planner
///   execute      → M3 CleanDriver (Trash) + UninstallDriver (expectrl)
///   read_restore_log → mo history --json

use crate::actions;
use crate::actions::restore_log;
use crate::inventory;
use crate::setup::{self, SetupStatus};
use crate::system;
use crate::types::*;

/// Scan: shells `mo analyze --json` across §3.1 roots, normalises, enriches,
/// returns the §3.4 inventory contract.
#[tauri::command]
pub async fn scan() -> Result<Inventory, String> {
    tokio::task::spawn_blocking(inventory::build_inventory)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Scan error: {e}"))
}

/// Categorize: sends the inventory to local Qwen3, escalates low-confidence
/// rows to OpenAI GPT when OPENAI_API_KEY is set.
#[tauri::command]
pub async fn categorize(inv: Inventory) -> Result<Vec<Verdict>, String> {
    crate::ai::categorize(&inv)
        .await
        .map_err(|e| e.to_string())
}

/// Plan uninstall: leftover glob across §5.1 scatter locations + LLM judgment.
/// `app_id` = bundle_id of the app to analyse.
#[tauri::command]
pub async fn plan_uninstall(app_id: String) -> Result<UninstallPlan, String> {
    tokio::task::spawn_blocking(move || inventory::uninstaller::plan(&app_id))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Uninstall plan error: {e}"))
}

/// Execute: moves selected Clean paths to Trash, drives mo uninstall for
/// Uninstall actions via PTY.
#[tauri::command]
pub async fn execute(actions_list: Vec<Action>, dry_run: bool) -> Result<ExecReport, String> {
    tokio::task::spawn_blocking(move || actions::execute(actions_list, dry_run))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Execute error: {e}"))
}

/// Read restore log: sourced from `mo history --json` (mole v1.42+).
#[tauri::command]
pub async fn read_restore_log() -> Result<Vec<RestoreEntry>, String> {
    tokio::task::spawn_blocking(|| restore_log::read_restore_log(100))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Restore log error: {e}"))
}

// ── New feature commands ───────────────────────────────────────────────────────

/// Scan system junk — crash reports, Xcode data, iOS backups, temp files.
#[tauri::command]
pub async fn scan_system() -> Result<SystemScanResult, String> {
    tokio::task::spawn_blocking(inventory::system_scan::scan)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("System scan error: {e}"))
}

/// Scan user files — Downloads, browser caches, Mail, iOS photo cache, Trash.
#[tauri::command]
pub async fn scan_user() -> Result<UserScanResult, String> {
    tokio::task::spawn_blocking(inventory::user_scan::scan)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("User scan error: {e}"))
}

/// Scan for large files above `min_size_mb` megabytes under `root`.
#[tauri::command]
pub async fn scan_large_files(
    root: String,
    min_size_mb: u64,
) -> Result<LargeFilesScanResult, String> {
    tokio::task::spawn_blocking(move || inventory::large_files::scan(&root, min_size_mb))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Large files scan error: {e}"))
}

/// Find duplicate files under `root` using MD5 content hashing.
#[tauri::command]
pub async fn scan_duplicates(root: String) -> Result<DuplicateScanResult, String> {
    tokio::task::spawn_blocking(move || inventory::duplicates::scan(&root))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Duplicates scan error: {e}"))
}

/// Build a disk space tree for visualization up to `depth` levels deep.
#[tauri::command]
pub async fn get_disk_tree(root: String, depth: u8) -> Result<DiskTreeNode, String> {
    tokio::task::spawn_blocking(move || inventory::disk_tree::scan(&root, depth))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Disk tree error: {e}"))
}

/// Live system stats — memory (total/used/free/%), CPU usage %, volumes.
#[tauri::command]
pub async fn get_system_stats() -> Result<SystemStats, String> {
    tokio::task::spawn_blocking(system::get_system_stats)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("System stats error: {e}"))
}

/// Names of currently running GUI apps — used to warn before cleaning
/// caches that an open app may be actively writing to.
#[tauri::command]
pub async fn get_running_apps() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(system::get_running_apps)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Running apps error: {e}"))
}

/// Flush inactive memory pages back to the OS (calls `purge`).
#[tauri::command]
pub async fn purge_memory() -> Result<(), String> {
    tokio::task::spawn_blocking(system::purge_memory)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Purge error: {e}"))
}

/// Open the macOS Quick Look preview panel for a file.
#[tauri::command]
pub async fn quick_look(path: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || system::quick_look(&path))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Quick Look error: {e}"))
}

/// Post a macOS user notification.
#[tauri::command]
pub async fn notify(title: String, body: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || system::notify(&title, &body))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Notify error: {e}"))
}

/// Open a path in macOS Finder (reveal in Finder).
#[tauri::command]
pub async fn open_in_finder(path: String, app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Finder open error: {e}"))
}

// ── Settings ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn get_settings() -> Result<crate::settings::Settings, String> {
    Ok(crate::settings::load())
}

#[tauri::command]
pub async fn save_settings(settings: crate::settings::Settings) -> Result<(), String> {
    crate::settings::save(&settings).map_err(|e| e.to_string())
}

/// Models accepted by `codex exec -m` — curated list merged with the user's
/// ~/.codex/config.toml default (the CLI has no "list models" subcommand).
#[tauri::command]
pub async fn list_codex_models() -> Result<Vec<String>, String> {
    Ok(crate::ai::escalation::list_codex_models())
}

/// Live AI connection test — makes a REAL round-trip to the configured provider
/// (Codex CLI exec or OpenAI API). Unlike check_codex, this catches revoked
/// OAuth sessions / invalid keys that `login status` reports as "logged in".
#[tauri::command]
pub async fn test_ai_connection() -> Result<crate::ai::escalation::AiTestResult, String> {
    let cfg = crate::settings::load();
    tokio::task::spawn_blocking(move || crate::ai::escalation::test_ai_connection(&cfg))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

/// Codex CLI status — found / version / login mode (for Settings UI).
#[tauri::command]
pub async fn check_codex() -> Result<crate::ai::escalation::CodexStatus, String> {
    let cfg = crate::settings::load();
    tokio::task::spawn_blocking(move || crate::ai::escalation::check_codex(&cfg.codex_path))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

/// Full system status (mole-style status dashboard) — health, CPU per-core,
/// GPU, memory pressure, thermal, network, top processes.
#[tauri::command]
pub async fn get_full_status() -> Result<FullStatus, String> {
    tokio::task::spawn_blocking(system::get_full_status)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Status error: {e}"))
}

// ── Trash / health / maintenance ──────────────────────────────────────────────

/// Empty the macOS Trash via Finder. Returns bytes freed (approximate).
#[tauri::command]
pub async fn empty_trash() -> Result<u64, String> {
    tokio::task::spawn_blocking(system::empty_trash)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Empty trash error: {e}"))
}

/// System health snapshot — score, message, uptime, trash size, swap.
#[tauri::command]
pub async fn get_health() -> Result<HealthInfo, String> {
    tokio::task::spawn_blocking(system::get_health)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Health error: {e}"))
}

/// Full fan state (count, RPM, min/max, forced mode, load %) — sudoless read.
#[tauri::command]
pub async fn get_fan_state() -> Result<system::smc_fan::FanState, String> {
    tokio::task::spawn_blocking(system::smc_fan::read_fan_state)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("{e}"))
}

/// Change fan mode (auto | cool | max) — triggers the macOS administrator
/// password prompt; the privileged write runs via our own `fan-set` helper.
#[tauri::command]
pub async fn set_fan_mode(mode: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || system::smc_fan::request_fan_mode(&mode))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("{e}"))
}

/// One-time admin-authorized sensor sample (powermetrics): native macOS
/// password prompt → ANE/CPU/GPU power + fan. Fallback when macmon is absent.
#[tauri::command]
pub async fn authorize_sensors() -> Result<system::sensors::SensorPatch, String> {
    tokio::task::spawn_blocking(system::sensors::read_powermetrics_admin)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("{e}"))
}

/// Install the macmon sensor helper via Homebrew (streams install-log events).
#[tauri::command]
pub async fn install_macmon(app: tauri::AppHandle) -> Result<(), String> {
    setup::brew_install(&app, "macmon")
        .await
        .map_err(|e| e.to_string())
}

/// List dev-tool caches (npm, pip, brew, gradle, …) with detection + sizes.
#[tauri::command]
pub async fn list_tool_caches() -> Result<Vec<system::tool_flush::ToolCache>, String> {
    tokio::task::spawn_blocking(system::tool_flush::list_tool_caches)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Tool cache list error: {e}"))
}

/// Flush one tool's cache via its official clean command (or Trash for
/// plain cache dirs). Returns output + bytes freed.
#[tauri::command]
pub async fn flush_tool_cache(id: String) -> Result<system::tool_flush::FlushResult, String> {
    tokio::task::spawn_blocking(move || system::tool_flush::flush_tool_cache(&id))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Flush error: {e}"))
}

/// Run a discrete maintenance task (quicklook | launchservices | dns | dock |
/// finder | purge). Returns a human-readable result message.
#[tauri::command]
pub async fn run_maintenance(task: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || system::run_maintenance(&task))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Maintenance error: {e}"))
}

/// Preview what `mo optimize` would do (non-destructive dry-run).
#[tauri::command]
pub async fn optimize_preview() -> Result<String, String> {
    tokio::task::spawn_blocking(crate::mole::run_optimize_preview)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Optimize preview error: {e}"))
}

/// Run the full `mo optimize` pipeline (auto-confirms prompts over PTY).
#[tauri::command]
pub async fn optimize_run() -> Result<String, String> {
    tokio::task::spawn_blocking(crate::mole::run_optimize)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(|e| format!("Optimize error: {e}"))
}

// ── Setup / first-launch commands ─────────────────────────────────────────────

#[tauri::command]
pub async fn check_setup() -> Result<SetupStatus, String> {
    tokio::task::spawn_blocking(setup::check_setup)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
pub async fn install_mole(app: tauri::AppHandle) -> Result<(), String> {
    setup::brew_install(&app, "mole")
        .await
        .map_err(|e| e.to_string())
}

