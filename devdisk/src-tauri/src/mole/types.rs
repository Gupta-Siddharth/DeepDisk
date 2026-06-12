/// Raw types for mole JSON output — kept separate from the inventory contract.
/// These are deserialization targets; the inventory module normalises them.

use serde::{Deserialize, Serialize};

// ── mo analyze --json ─────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct MoleEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Deserialize)]
pub struct MoleLargeFile {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Deserialize)]
pub struct MoleAnalyzeResult {
    pub path: String,
    // overview is a bool in v1.42, ignored
    pub entries: Vec<MoleEntry>,
    #[serde(default)]
    pub large_files: Vec<MoleLargeFile>,
    pub total_size: u64,
    pub total_files: u64,
}

// ── mo status --json ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct MoleStatus {
    pub collected_at: String,
    pub disks: Vec<MoleDisk>,
    pub health_score: i32,
    #[serde(default)]
    pub health_score_msg: Option<String>,
    #[serde(default)]
    pub uptime: Option<String>,
    #[serde(default)]
    pub trash_size: Option<u64>,
    #[serde(default)]
    pub memory: Option<MoleMemory>,
}

#[derive(Debug, Deserialize)]
pub struct MoleMemory {
    #[serde(default)]
    pub swap_used: u64,
    #[serde(default)]
    pub swap_total: u64,
}

#[derive(Debug, Deserialize)]
pub struct MoleDisk {
    pub mount: String,
    pub used: u64,
    pub total: u64,
    pub used_percent: f64,
    pub fstype: String,
    pub external: bool,
}

// ── mo history --json ─────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct MoleHistory {
    pub sessions: Vec<MoleSession>,
    pub deletions: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MoleSession {
    pub command: String,
    pub started_at: String,
    pub ended_at: String,
    pub items: u32,
    pub size: String,
    pub operation_count: u32,
    pub actions: MoleSessionActions,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MoleSessionActions {
    pub removed: u32,
    pub trashed: u32,
    pub skipped: u32,
    pub failed: u32,
    pub rebuilt: u32,
    pub other: u32,
}

// ── mo uninstall --list ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MoleApp {
    pub name: String,
    pub bundle_id: String,
    pub source: String,
    /// The exact name string that `mo uninstall <name>` accepts
    pub uninstall_name: String,
    pub path: String,
    /// Human-readable size string from mole e.g. "240.2MB" or "--"
    pub size: String,
}
