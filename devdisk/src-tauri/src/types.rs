/// Shared inventory and verdict types — the §3.4 contract.
/// All sizes are bytes. All dates are "YYYY-MM-DD" strings.

use serde::{Deserialize, Serialize};

// ── Inventory contract ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    pub scanned_at: String,
    pub volumes: Vec<VolumeInfo>,
    pub toolchains: Vec<ToolchainEntry>,
    pub app_caches: Vec<AppCacheEntry>,
    pub apps: Vec<AppEntry>,
    pub project_artifacts: Vec<ProjectArtifact>,
    pub orphans: Vec<OrphanEntry>,
    pub unknown: Vec<UnknownEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub free: u64,
    pub used_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolchainEntry {
    pub tool: String,
    pub root: String,
    pub size: u64,
    pub size_source: String, // "mole" | "stat"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    pub subdirs: Vec<SubdirEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubdirEntry {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppCacheEntry {
    pub name: String,
    pub root: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redownload_cost: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub bundle_id: String,
    pub app_path: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_opened: Option<String>,
    pub leftovers: Vec<LeftoverEntry>,
    /// Exact name accepted by `mo uninstall <name>` — from `mo uninstall --list`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uninstall_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftoverEntry {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectArtifact {
    pub path: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regen_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanEntry {
    pub path: String,
    pub size: u64,
    pub owner_app_present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnknownEntry {
    pub path: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

// ── AI verdict types ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verdict {
    pub id: String,
    /// "regenerable" | "rebuildable" | "cache" | "model-weights" | "config" | "risky" | "unknown"
    pub category: String,
    /// "safe" | "confirm" | "keep"
    pub safety: String,
    pub reclaim: u64,
    pub regen: String,
    pub reason: String,
    pub confidence: f32,
}

// ── Actions ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub path: String,
    pub action_type: ActionType,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionType {
    Clean,
    Uninstall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecReport {
    pub dry_run: bool,
    pub actions_attempted: usize,
    pub removed: u32,
    pub trashed: u32,
    pub skipped: u32,
    pub failed: u32,
    /// Bytes actually freed (sum of sizes of successfully trashed items).
    pub freed_bytes: u64,
    pub mole_output: String,
}

// ── Uninstall plan (§5.3) ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallPlan {
    pub app: String,
    pub bundle_id: String,
    pub app_path: String,
    pub delete: Vec<PathEntry>,
    pub confirm: Vec<PathEntry>,
    pub total_reclaim: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathEntry {
    pub path: String,
    pub size: u64,
    pub reason: String,
}

// ── System scan ───────────────────────────────────────────────────────────────

/// A single cleanable file/directory with a human label.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanableEntry {
    pub id: String,   // unique = path
    pub path: String,
    pub label: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemScanResult {
    pub crash_reports: Vec<CleanableEntry>,
    pub system_logs: Vec<CleanableEntry>,
    pub xcode_data: Vec<CleanableEntry>,
    pub ios_backups: Vec<CleanableEntry>,
    pub temp_files: Vec<CleanableEntry>,
    pub total: u64,
}

// ── User scan ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeFileEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub file_type: String,  // "video"|"image"|"archive"|"document"|"app"|"other"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_accessed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserScanResult {
    pub downloads: Vec<LargeFileEntry>,
    /// Installer files (.dmg/.pkg/.iso/.xip) — mole's `installer` feature.
    #[serde(default)]
    pub installers: Vec<LargeFileEntry>,
    pub browser_caches: Vec<CleanableEntry>,
    pub mail_downloads: Vec<CleanableEntry>,
    pub ios_photo_cache: Vec<CleanableEntry>,
    pub trash_size: u64,
    pub total: u64,
}

// ── Large files scan ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeFilesScanResult {
    pub files: Vec<LargeFileEntry>,
    pub total_size: u64,
    pub min_size_mb: u64,
    pub root: String,
}

// ── Duplicates ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash: String,
    pub name: String,
    pub size_each: u64,
    pub count: usize,
    pub total_waste: u64,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateScanResult {
    pub groups: Vec<DuplicateGroup>,
    pub total_waste: u64,
    pub files_scanned: u64,
    pub root: String,
}

// ── Disk tree ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskTreeNode {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub children: Vec<DiskTreeNode>,
}

// ── System stats (memory + CPU) ───────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total: u64,
    pub used: u64,
    pub free: u64,
    pub available: u64,
    pub used_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStats {
    pub memory: MemoryInfo,
    pub cpu_usage: f32,
    pub volumes: Vec<VolumeInfo>,
}

/// System health snapshot (sourced from `mo status --json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthInfo {
    pub health_score: i32,
    pub health_msg: String,
    pub uptime: String,
    pub trash_size: u64,
    pub swap_used: u64,
    pub swap_total: u64,
}

// ── Full status (mole-style status dashboard) ─────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullStatus {
    pub health_score: i32,
    pub health_msg: String,
    pub uptime: String,
    pub procs: u64,
    pub hardware: HardwareInfo,
    pub cpu: CpuStatus,
    pub gpu_name: String,
    /// -1 = unavailable
    pub gpu_usage: f64,
    pub memory: MemStatus,
    pub thermal: ThermalStatus,
    pub disks: Vec<VolumeInfo>,
    pub network: Vec<NetInterface>,
    pub top_processes: Vec<ProcInfo>,
    pub trash_size: u64,
    /// Purgeable storage (Finder free − filesystem free), bytes.
    pub purgeable: u64,
    /// Apple Neural Engine power draw in watts (-1 = unavailable).
    pub ane_power_w: f64,
    pub cpu_power_w: f64,
    pub gpu_power_w: f64,
    pub sys_power_w: f64,
    /// Which sensor sources delivered data: "macmon+smc" | "smc" | "" …
    pub sensors_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HardwareInfo {
    pub model: String,
    pub cpu_model: String,
    pub total_ram: String,
    pub os_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CpuStatus {
    pub usage: f64,
    pub per_core: Vec<f64>,
    pub load1: f64,
    pub core_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemStatus {
    pub used: u64,
    pub total: u64,
    pub used_percent: f64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub pressure: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ThermalStatus {
    pub cpu_temp: f64,
    pub gpu_temp: f64,
    pub fan_speed: f64,
    pub fan_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetInterface {
    pub name: String,
    pub rx_rate_mbs: f64,
    pub tx_rate_mbs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcInfo {
    pub pid: u64,
    pub name: String,
    pub cpu: f64,
    pub memory_bytes: u64,
}

// ── Restore log ───────────────────────────────────────────────────────────────

/// Maps from `mo history --json` session entries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreEntry {
    pub command: String,
    pub started_at: String,
    pub ended_at: String,
    pub size: String,
    pub operation_count: u32,
    pub actions: RestoreActions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreActions {
    pub removed: u32,
    pub trashed: u32,
    pub skipped: u32,
    pub failed: u32,
    pub rebuilt: u32,
    pub other: u32,
}
