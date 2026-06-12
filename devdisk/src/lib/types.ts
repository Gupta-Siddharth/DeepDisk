// TypeScript mirrors of the Rust §3.4 inventory contract and verdict types.
// Must stay in sync with src-tauri/src/types.rs.

export interface VolumeInfo {
  name: string;
  mount: string;
  total: number;
  free: number;
  used_percent: number;
}

export interface SubdirEntry {
  path: string;
  size: number;
}

export interface ToolchainEntry {
  tool: string;
  root: string;
  size: number;
  size_source: string;
  last_used?: string;
  marker?: string;
  subdirs: SubdirEntry[];
}

export interface AppCacheEntry {
  name: string;
  root: string;
  size: number;
  last_used?: string;
  redownload_cost?: string;
}

export interface LeftoverEntry {
  path: string;
  size: number;
}

export interface AppEntry {
  name: string;
  bundle_id: string;
  app_path: string;
  size: number;
  last_opened?: string;
  leftovers: LeftoverEntry[];
  uninstall_name?: string;
}

export interface ProjectArtifact {
  path: string;
  size: number;
  marker?: string;
  regen_hint?: string;
  last_modified?: string;
}

export interface OrphanEntry {
  path: string;
  size: number;
  owner_app_present: boolean;
  last_modified?: string;
}

export interface UnknownEntry {
  path: string;
  size: number;
  last_modified?: string;
}

export interface Inventory {
  scanned_at: string;
  volumes: VolumeInfo[];
  toolchains: ToolchainEntry[];
  app_caches: AppCacheEntry[];
  apps: AppEntry[];
  project_artifacts: ProjectArtifact[];
  orphans: OrphanEntry[];
  unknown: UnknownEntry[];
}

// ── AI verdict types ──────────────────────────────────────────────────────────

export type VerdictCategory =
  | "regenerable"
  | "rebuildable"
  | "cache"
  | "model-weights"
  | "config"
  | "risky"
  | "unknown";

export type VerdictSafety = "safe" | "confirm" | "keep";

export interface Verdict {
  id: string;
  category: VerdictCategory;
  safety: VerdictSafety;
  reclaim: number;
  regen: string;
  reason: string;
  confidence: number;
}

// ── Action / execution types ──────────────────────────────────────────────────

export type ActionType = "clean" | "uninstall";

export interface Action {
  id: string;
  path: string;         // filesystem path for clean; uninstall_name for uninstall
  action_type: ActionType;
  size: number;
}

export interface ExecReport {
  dry_run: boolean;
  actions_attempted: number;
  removed: number;
  trashed: number;
  skipped: number;
  failed: number;
  /** Bytes actually freed (only successfully trashed items). */
  freed_bytes: number;
  mole_output: string;
}

// ── Uninstall plan ────────────────────────────────────────────────────────────

export interface PathEntry {
  path: string;
  size: number;
  reason: string;
}

export interface UninstallPlan {
  app: string;
  bundle_id: string;
  app_path: string;
  delete: PathEntry[];
  confirm: PathEntry[];
  total_reclaim: number;
}

// ── Restore log ───────────────────────────────────────────────────────────────

export interface RestoreActions {
  removed: number;
  trashed: number;
  skipped: number;
  failed: number;
  rebuilt: number;
  other: number;
}

export interface RestoreEntry {
  command: string;
  started_at: string;
  ended_at: string;
  size: string;
  operation_count: number;
  actions: RestoreActions;
}

// ── System scan ───────────────────────────────────────────────────────────────

export interface CleanableEntry {
  id: string;
  path: string;
  label: string;
  size: number;
  last_modified?: string;
}

export interface SystemScanResult {
  crash_reports: CleanableEntry[];
  system_logs: CleanableEntry[];
  xcode_data: CleanableEntry[];
  ios_backups: CleanableEntry[];
  temp_files: CleanableEntry[];
  total: number;
}

// ── User scan ─────────────────────────────────────────────────────────────────

export type FileType = "video" | "image" | "archive" | "document" | "app" | "vm" | "other";

export interface LargeFileEntry {
  path: string;
  name: string;
  size: number;
  file_type: FileType;
  last_modified?: string;
  last_accessed?: string;
}

export interface UserScanResult {
  downloads: LargeFileEntry[];
  /** Installer files (.dmg/.pkg/.iso/.xip) — mole's `installer` feature */
  installers: LargeFileEntry[];
  browser_caches: CleanableEntry[];
  mail_downloads: CleanableEntry[];
  ios_photo_cache: CleanableEntry[];
  trash_size: number;
  total: number;
}

// ── Large files ───────────────────────────────────────────────────────────────

export interface LargeFilesScanResult {
  files: LargeFileEntry[];
  total_size: number;
  min_size_mb: number;
  root: string;
}

// ── Duplicates ────────────────────────────────────────────────────────────────

export interface DuplicateGroup {
  hash: string;
  name: string;
  size_each: number;
  count: number;
  total_waste: number;
  paths: string[];
}

export interface DuplicateScanResult {
  groups: DuplicateGroup[];
  total_waste: number;
  files_scanned: number;
  root: string;
}

// ── Disk tree ─────────────────────────────────────────────────────────────────

export interface DiskTreeNode {
  name: string;
  path: string;
  size: number;
  is_dir: boolean;
  children: DiskTreeNode[];
}

// ── System stats ──────────────────────────────────────────────────────────────

export interface MemoryInfo {
  total: number;
  used: number;
  free: number;
  available: number;
  used_percent: number;
}

export interface SystemStats {
  memory: MemoryInfo;
  cpu_usage: number;
  volumes: VolumeInfo[];
}

// ── Health ────────────────────────────────────────────────────────────────────

export interface HealthInfo {
  health_score: number;
  health_msg: string;
  uptime: string;
  trash_size: number;
  swap_used: number;
  swap_total: number;
}

// ── Settings ──────────────────────────────────────────────────────────────────

export interface Settings {
  ollama_url: string;
  ollama_model: string;
  confidence_threshold: number;
  escalation_enabled: boolean;
  /** "codex" = Codex CLI ChatGPT-subscription OAuth · "openai" = API key */
  escalation_provider: string;
  codex_path: string;
  /** Model passed to `codex exec -m` (empty = Codex CLI default) */
  codex_model: string;
  openai_api_key: string;
  openai_model: string;
  default_dry_run: boolean;
  empty_trash_after_clean: boolean;
  large_file_min_mb: number;
  scan_root: string;
  /** Notify when boot volume usage exceeds this % (0 = off) */
  disk_alert_percent: number;
}

export interface CodexStatus {
  found: boolean;
  path: string;
  version: string;
  logged_in: boolean;
  auth_mode: string;
}

/** Result of a live AI connection test (real round-trip, not just login status) */
export interface AiTestResult {
  ok: boolean;
  provider: string;
  detail: string;
}

// ── Full status (mole-style dashboard) ────────────────────────────────────────

export interface FullStatus {
  health_score: number;
  health_msg: string;
  uptime: string;
  procs: number;
  hardware: { model: string; cpu_model: string; total_ram: string; os_version: string };
  cpu: { usage: number; per_core: number[]; load1: number; core_count: number };
  gpu_name: string;
  gpu_usage: number; // -1 = unavailable
  memory: {
    used: number; total: number; used_percent: number;
    swap_used: number; swap_total: number; pressure: string;
  };
  thermal: { cpu_temp: number; gpu_temp: number; fan_speed: number; fan_count: number };
  disks: VolumeInfo[];
  network: { name: string; rx_rate_mbs: number; tx_rate_mbs: number }[];
  top_processes: { pid: number; name: string; cpu: number; memory_bytes: number }[];
  trash_size: number;
  /** Purgeable storage (Finder free − filesystem free), bytes */
  purgeable: number;
  /** Apple Neural Engine power draw, watts (-1 = unavailable) */
  ane_power_w: number;
  cpu_power_w: number;
  gpu_power_w: number;
  sys_power_w: number;
  /** "macmon+smc" | "smc" | "" — which sensor sources delivered data */
  sensors_source: string;
}

/** Live fan state — sudoless SMC read. */
export interface FanState {
  count: number;
  actual_rpm: number;
  min_rpm: number;
  max_rpm: number;
  /** true = forced target (F0Md=1), false = macOS-managed */
  forced: boolean;
  load_percent: number;
}

/** One-shot sensor sample (admin-authorized powermetrics fallback). */
export interface SensorPatch {
  cpu_temp: number;
  gpu_temp: number;
  fan_count: number;
  fan_rpm: number;
  ane_power_w: number;
  cpu_power_w: number;
  gpu_power_w: number;
  sys_power_w: number;
  source: string;
}

// ── Dev tool caches ───────────────────────────────────────────────────────────

export interface ToolCache {
  id: string;
  name: string;
  icon: string;
  installed: boolean;
  cache_path: string;
  cache_size: number;
  /** "command" = official CLI clean · "trash" = move dir to Trash */
  method: string;
  action_label: string;
}

export interface FlushResult {
  id: string;
  ok: boolean;
  freed_bytes: number;
  output: string;
}

// ── Setup ─────────────────────────────────────────────────────────────────────

export interface SetupStatus {
  homebrew_installed: boolean;
  homebrew_path: string;
  mole_installed: boolean;
  mole_path: string;
  mole_version: string;
  /** GPT engine readiness — Codex CLI (ChatGPT OAuth) or an OpenAI API key */
  codex_found: boolean;
  codex_logged_in: boolean;
  codex_detail: string;
  openai_key_present: boolean;
  ai_ready: boolean;
  full_disk_access: boolean;
  all_ready: boolean;
}
