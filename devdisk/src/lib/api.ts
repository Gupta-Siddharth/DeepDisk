// Typed wrappers around tauri invoke — keeps command names and arg shapes in one place.

import { invoke } from "@tauri-apps/api/core";
import type {
  Action,
  AiTestResult,
  CodexStatus,
  DiskTreeNode,
  DuplicateScanResult,
  ExecReport,
  FanState,
  FlushResult,
  FullStatus,
  HealthInfo,
  Inventory,
  ToolCache,
  LargeFilesScanResult,
  RestoreEntry,
  SensorPatch,
  Settings,
  SetupStatus,
  SystemScanResult,
  SystemStats,
  UninstallPlan,
  UserScanResult,
  Verdict,
} from "./types";

export const api = {
  // ── Core scan pipeline ──────────────────────────────────────────────────────
  scan: () =>
    invoke<Inventory>("scan"),

  categorize: (inv: Inventory) =>
    invoke<Verdict[]>("categorize", { inv }),

  planUninstall: (appId: string) =>
    invoke<UninstallPlan>("plan_uninstall", { appId }),

  execute: (actionsList: Action[], dryRun: boolean) =>
    invoke<ExecReport>("execute", { actionsList, dryRun }),

  readRestoreLog: () =>
    invoke<RestoreEntry[]>("read_restore_log"),

  // ── New feature scan commands ───────────────────────────────────────────────
  /** System junk: crash reports, Xcode DerivedData, iOS backups, temp files */
  scanSystem: () =>
    invoke<SystemScanResult>("scan_system"),

  /** User files: Downloads, browser caches, Mail, Trash size */
  scanUser: () =>
    invoke<UserScanResult>("scan_user"),

  /** Large files above minSizeMb threshold under root path */
  scanLargeFiles: (root: string, minSizeMb: number) =>
    invoke<LargeFilesScanResult>("scan_large_files", { root, minSizeMb }),

  /** MD5-based duplicate finder */
  scanDuplicates: (root: string) =>
    invoke<DuplicateScanResult>("scan_duplicates", { root }),

  /** Folder size tree for disk space visualization */
  getDiskTree: (root: string, depth: number) =>
    invoke<DiskTreeNode>("get_disk_tree", { root, depth }),

  /** Live memory, CPU, volumes snapshot */
  getSystemStats: () =>
    invoke<SystemStats>("get_system_stats"),

  /** Names of currently running GUI apps (for "close X before cleaning" warnings) */
  getRunningApps: () =>
    invoke<string[]>("get_running_apps"),

  /** Flush inactive memory pages (calls `purge`) */
  purgeMemory: () =>
    invoke<void>("purge_memory"),

  /** Open path in macOS Finder */
  openInFinder: (path: string) =>
    invoke<void>("open_in_finder", { path }),

  /** macOS Quick Look preview panel */
  quickLook: (path: string) =>
    invoke<void>("quick_look", { path }),

  /** Post a macOS user notification */
  notify: (title: string, body: string) =>
    invoke<void>("notify", { title, body }),

  // ── Settings ────────────────────────────────────────────────────────────────
  getSettings: () =>
    invoke<Settings>("get_settings"),

  saveSettings: (settings: Settings) =>
    invoke<void>("save_settings", { settings }),

  /** Codex CLI status — found / version / ChatGPT-OAuth login state */
  checkCodex: () =>
    invoke<CodexStatus>("check_codex"),

  /** Live AI connection test — real round-trip to the configured provider */
  testAiConnection: () =>
    invoke<AiTestResult>("test_ai_connection"),

  /** Models accepted by `codex exec -m` (curated + ~/.codex/config.toml default) */
  listCodexModels: () =>
    invoke<string[]>("list_codex_models"),

  /** Full system status — health, CPU per-core, GPU, memory, thermal, processes */
  getFullStatus: () =>
    invoke<FullStatus>("get_full_status"),

  /** One-time admin-authorized powermetrics sample (native password prompt) */
  authorizeSensors: () =>
    invoke<SensorPatch>("authorize_sensors"),

  /** Install the macmon sensor helper via Homebrew */
  installMacmon: () =>
    invoke<void>("install_macmon"),

  /** Live fan state (count, RPM, min/max, mode) — no privileges needed */
  getFanState: () =>
    invoke<FanState>("get_fan_state"),

  /** Change fan mode: "auto" | "cool" (60%) | "max" — admin password prompt */
  setFanMode: (mode: "auto" | "cool" | "max") =>
    invoke<string>("set_fan_mode", { mode }),

  // ── Trash / health / maintenance ────────────────────────────────────────────
  /** Empty macOS Trash via Finder. Returns approximate bytes freed. */
  emptyTrash: () =>
    invoke<number>("empty_trash"),

  /** Health score, uptime, trash size, swap (from `mo status`) */
  getHealth: () =>
    invoke<HealthInfo>("get_health"),

  /** Run a maintenance task: quicklook | launchservices | dns | dock | finder | purge */
  runMaintenance: (task: string) =>
    invoke<string>("run_maintenance", { task }),

  /** Dev-tool caches (npm, pip, brew, …) with sizes */
  listToolCaches: () =>
    invoke<ToolCache[]>("list_tool_caches"),

  /** Flush one tool's cache via its official clean command */
  flushToolCache: (id: string) =>
    invoke<FlushResult>("flush_tool_cache", { id }),

  /** Non-destructive preview of `mo optimize` */
  optimizePreview: () =>
    invoke<string>("optimize_preview"),

  /** Full `mo optimize` run (auto-confirms prompts) */
  optimizeRun: () =>
    invoke<string>("optimize_run"),

  // ── Setup ───────────────────────────────────────────────────────────────────
  checkSetup: () =>
    invoke<SetupStatus>("check_setup"),

  installMole: () =>
    invoke<void>("install_mole"),
};
