// Frontend settings cache — fetched once, refreshed on save.
// Pages read defaults (dry-run, min sizes, scan root) synchronously after load.

import { api } from "./api";
import type { Settings } from "./types";

export const DEFAULT_SETTINGS: Settings = {
  ollama_url: "http://localhost:11434",
  ollama_model: "qwen3",
  confidence_threshold: 0.8,
  escalation_enabled: false,
  escalation_provider: "codex",
  codex_path: "",
  codex_model: "gpt-5.5",
  openai_api_key: "",
  openai_model: "gpt-4o-mini",
  default_dry_run: true,
  empty_trash_after_clean: false,
  large_file_min_mb: 100,
  scan_root: "~",
  disk_alert_percent: 90,
};

let cached: Settings = { ...DEFAULT_SETTINGS };
let loaded = false;

export async function loadSettings(force = false): Promise<Settings> {
  if (loaded && !force) return cached;
  try {
    cached = await api.getSettings();
    loaded = true;
  } catch {
    /* backend unavailable — keep defaults */
  }
  return cached;
}

/** Synchronous access to the last-loaded settings (defaults until loaded). */
export function settings(): Settings {
  return cached;
}

export async function saveSettings(next: Settings): Promise<void> {
  await api.saveSettings(next);
  cached = next;
  loaded = true;
}

/**
 * After a successful LIVE clean: if the user opted in, empty the Trash so the
 * space is reclaimed immediately. Returns bytes freed, or null if not enabled.
 */
export async function maybeEmptyTrash(): Promise<number | null> {
  if (!cached.empty_trash_after_clean) return null;
  try {
    return await api.emptyTrash();
  } catch (e) {
    console.warn("Empty trash failed:", e);
    return null;
  }
}
