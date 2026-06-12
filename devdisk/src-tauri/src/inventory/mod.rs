/// Inventory orchestrator — §3 of the spec.
/// Runs mo analyze across all §3.1 roots, normalises entries, enriches with
/// bundle resolution + orphan + cache-catalog tagging, and emits §3.4 contract.

pub mod bundle_resolve;
pub mod cache_catalog;
pub mod disk_tree;
pub mod duplicates;
pub mod large_files;
pub mod orphans;
pub mod system_scan;
pub mod uninstaller;
pub mod user_scan;
pub mod utils;

use crate::mole;
use crate::types::*;
use bundle_resolve::AppInfo;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Build the full §3.4 inventory. All mole calls are synchronous; callers that
/// need async should use `tokio::task::spawn_blocking`.
pub fn build_inventory() -> anyhow::Result<Inventory> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("Cannot locate home dir"))?;

    // ── Step 1: Volumes from mo status ────────────────────────────────────────
    let volumes = collect_volumes();

    // ── Step 2: Installed app map (mo uninstall --list + plist) ──────────────
    let mole_apps = mole::run_uninstall_list().unwrap_or_default();
    let installed_bundle_ids: HashSet<String> = mole_apps
        .iter()
        .filter(|a| a.bundle_id != "unknown")
        .map(|a| a.bundle_id.clone())
        .collect();
    let installed_names: HashSet<String> = mole_apps.iter().map(|a| a.name.clone()).collect();
    // Map bundle_id → exact uninstall_name (for mo uninstall <name>)
    let uninstall_name_map: HashMap<String, String> = mole_apps
        .iter()
        .filter(|a| a.bundle_id != "unknown")
        .map(|a| (a.bundle_id.clone(), a.uninstall_name.clone()))
        .collect();

    // ── Step 3: Scan home dir — toolchains, project artifacts, unknowns ───────
    let home_result = mole::run_analyze(&home)?;

    // ── Step 4: Scan ~/Library/Caches — app caches ────────────────────────────
    let caches_path = home.join("Library/Caches");
    let caches_result = mole::run_analyze(&caches_path).ok();

    // ── Step 5: Scan /Applications + ~/Applications — app bundles ─────────────
    let sys_apps_result = mole::run_analyze(Path::new("/Applications")).ok();
    let user_apps_result = mole::run_analyze(&home.join("Applications")).ok();

    // ── Step 6: Scan ~/Library/Developer/Xcode — Xcode toolchain dirs ─────────
    let xcode_path = home.join("Library/Developer/Xcode");
    let xcode_result = if xcode_path.exists() {
        mole::run_analyze(&xcode_path).ok()
    } else {
        None
    };

    // ── Step 7: Scan /Library/Caches — system caches ──────────────────────────
    let sys_caches_result = mole::run_analyze(Path::new("/Library/Caches")).ok();

    // ── Step 8: Build the app info map from .app plist parsing ────────────────
    let app_info_map = build_app_info_map(&sys_apps_result, &user_apps_result);

    // ── Step 9: Classify home-dir entries ─────────────────────────────────────
    let (toolchains, mut project_artifacts, unknown_from_home) =
        classify_home_entries(&home_result, &app_info_map);

    // ── Step 10: Collect Xcode toolchain entries ───────────────────────────────
    let mut all_toolchains = toolchains;
    if let Some(xr) = &xcode_result {
        let xcode_tools = classify_xcode_entries(xr);
        all_toolchains.extend(xcode_tools);
    }

    // ── Step 11: App caches from ~/Library/Caches ─────────────────────────────
    let app_caches = collect_app_caches(
        &caches_result,
        &sys_caches_result,
        &installed_bundle_ids,
        &installed_names,
        &app_info_map,
    );

    // ── Step 12: Full app list with leftovers ─────────────────────────────────
    let apps = collect_apps(&app_info_map, &caches_result, &uninstall_name_map);

    // ── Step 13: Orphan detection ─────────────────────────────────────────────
    let orphans = collect_orphans(&installed_bundle_ids, &installed_names);

    // ── Step 14: Unknown large files from mole's large_files ──────────────────
    let mut unknown = unknown_from_home;
    collect_large_file_unknowns(&home_result, &mut unknown, &all_toolchains);

    // ── Step 15: Project artifact dirs in common dev roots ────────────────────
    let dev_roots = ["dev", "projects", "code", "src", "workspace", "Developer"];
    for root_name in &dev_roots {
        let dir = home.join(root_name);
        if dir.exists() {
            if let Ok(result) = mole::run_analyze(&dir) {
                let new_arts = classify_project_dir_entries(&result);
                project_artifacts.extend(new_arts);
            }
        }
    }

    Ok(Inventory {
        scanned_at: chrono::Utc::now().to_rfc3339(),
        volumes,
        toolchains: all_toolchains,
        app_caches,
        apps,
        project_artifacts,
        orphans,
        unknown,
    })
}

// ── Volume collection ─────────────────────────────────────────────────────────

fn collect_volumes() -> Vec<VolumeInfo> {
    // Use the df-based enumerator (system::get_volumes) — it sees every mounted
    // volume, including externals that `mo status` omits (/Volumes/Dev, …).
    crate::system::get_volumes()
}

// ── App info map (plist parsing) ──────────────────────────────────────────────

fn build_app_info_map(
    sys_result: &Option<crate::mole::types::MoleAnalyzeResult>,
    user_result: &Option<crate::mole::types::MoleAnalyzeResult>,
) -> HashMap<String, AppInfo> {
    let mut map = HashMap::new();

    let mut process = |result: &crate::mole::types::MoleAnalyzeResult| {
        for entry in &result.entries {
            if entry.is_dir && entry.name.ends_with(".app") {
                let path = PathBuf::from(&entry.path);
                if let Some(info) = bundle_resolve::resolve_bundle(&path, entry.size) {
                    map.insert(info.bundle_id.clone(), info);
                }
            }
        }
    };

    if let Some(r) = sys_result {
        process(r);
    }
    if let Some(r) = user_result {
        process(r);
    }

    map
}

// ── Home dir classification ───────────────────────────────────────────────────

fn classify_home_entries(
    home_result: &crate::mole::types::MoleAnalyzeResult,
    _app_map: &HashMap<String, AppInfo>,
) -> (Vec<ToolchainEntry>, Vec<ProjectArtifact>, Vec<UnknownEntry>) {
    let mut toolchains: Vec<ToolchainEntry> = Vec::new();
    let mut project_artifacts: Vec<ProjectArtifact> = Vec::new();
    let mut unknown: Vec<UnknownEntry> = Vec::new();

    for entry in &home_result.entries {
        if !entry.is_dir || entry.size == 0 {
            continue;
        }

        // Skip likely important top-level dirs
        if matches!(
            entry.name.as_str(),
            "Desktop" | "Documents" | "Downloads" | "Movies" | "Music" | "Pictures"
                | "Public" | "Shared" | "Library" | "Applications" | ".Trash"
                | ".config" // handle individually below
        ) {
            continue;
        }

        if cache_catalog::is_project_artifact(&entry.name) {
            // Project artifacts in home root (rare but valid)
            let path = PathBuf::from(&entry.path);
            let last_modified = get_last_modified(&path);
            let marker = detect_marker(&path);
            let regen_hint = cache_catalog::lookup(&entry.name).and_then(|(_, _, h)| h).map(|s| s.to_string());
            project_artifacts.push(ProjectArtifact {
                path: entry.path.clone(),
                size: entry.size,
                marker,
                regen_hint,
                last_modified,
            });
        } else if let Some((tool, kind, _regen_hint)) = cache_catalog::lookup(&entry.name) {
            let path = PathBuf::from(&entry.path);
            // Collect subdirs for this toolchain root
            let subdirs = collect_subdirs(&path);
            let last_modified = get_last_modified(&path);

            toolchains.push(ToolchainEntry {
                tool: tool.to_string(),
                root: entry.path.clone(),
                size: entry.size,
                size_source: "mole".to_string(),
                last_used: last_modified,
                marker: Some(kind.to_string()),
                subdirs,
            });
        } else if !entry.name.starts_with('.') || entry.name.len() <= 1 {
            // Skip non-dotdir unknowns — they're likely user dirs
        } else {
            // Unrecognised dotdir
            let path = PathBuf::from(&entry.path);
            let last_modified = get_last_modified(&path);
            unknown.push(UnknownEntry {
                path: entry.path.clone(),
                size: entry.size,
                last_modified,
            });
        }
    }

    (toolchains, project_artifacts, unknown)
}

// ── Xcode toolchain entries ───────────────────────────────────────────────────

fn classify_xcode_entries(
    result: &crate::mole::types::MoleAnalyzeResult,
) -> Vec<ToolchainEntry> {
    result
        .entries
        .iter()
        .filter(|e| e.is_dir && e.size > 0)
        .map(|e| {
            let path = PathBuf::from(&e.path);
            let subdirs = collect_subdirs(&path);
            ToolchainEntry {
                tool: "xcode".to_string(),
                root: e.path.clone(),
                size: e.size,
                size_source: "mole".to_string(),
                last_used: get_last_modified(&path),
                marker: Some(e.name.clone()),
                subdirs,
            }
        })
        .collect()
}

// ── App caches ────────────────────────────────────────────────────────────────

fn collect_app_caches(
    caches_result: &Option<crate::mole::types::MoleAnalyzeResult>,
    sys_caches_result: &Option<crate::mole::types::MoleAnalyzeResult>,
    bundle_ids: &HashSet<String>,
    _app_names: &HashSet<String>,
    app_map: &HashMap<String, AppInfo>,
) -> Vec<AppCacheEntry> {
    let mut caches: Vec<AppCacheEntry> = Vec::new();

    let process_entries = |entries: &[crate::mole::types::MoleEntry],
                           caches: &mut Vec<AppCacheEntry>| {
        for entry in entries {
            if !entry.is_dir || entry.size == 0 {
                continue;
            }
            // Match by bundle_id first, then by app name prefix.
            // Unmatched caches (pip, typescript, Homebrew, …) are still real,
            // cleanable caches — surface them under their directory name
            // instead of silently dropping them (≥ 5 MB to avoid noise).
            let matched_name = if bundle_ids.contains(&entry.name) {
                app_map
                    .get(&entry.name)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| entry.name.clone())
            } else {
                let found = bundle_ids.iter().find(|id| entry.name.starts_with(id.as_str()));
                match found {
                    Some(id) => app_map
                        .get(id)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| entry.name.clone()),
                    None => {
                        if entry.size < 5_000_000 {
                            continue; // tiny unmatched cache — skip
                        }
                        entry.name.clone()
                    }
                }
            };

            // Detect if it's model weights (expensive to redownload)
            let redownload_cost = if entry.name.contains("ollama")
                || entry.name.contains("huggingface")
                || entry.name.contains("models")
            {
                Some("network — large re-download".to_string())
            } else {
                None
            };

            let path = PathBuf::from(&entry.path);
            caches.push(AppCacheEntry {
                name: matched_name,
                root: entry.path.clone(),
                size: entry.size,
                last_used: get_last_modified(&path),
                redownload_cost,
            });
        }
    };

    if let Some(r) = caches_result {
        process_entries(&r.entries, &mut caches);
    }
    if let Some(r) = sys_caches_result {
        process_entries(&r.entries, &mut caches);
    }

    caches
}

// ── Full app list ─────────────────────────────────────────────────────────────

fn collect_apps(
    app_map: &HashMap<String, AppInfo>,
    caches_result: &Option<crate::mole::types::MoleAnalyzeResult>,
    uninstall_name_map: &HashMap<String, String>,
) -> Vec<AppEntry> {
    let home = match dirs::home_dir() {
        Some(h) => h,
        None => return vec![],
    };

    // Build a map of bundle_id → cache entry for cross-referencing
    let cache_map: HashMap<String, LeftoverEntry> = caches_result
        .as_ref()
        .map(|r| {
            r.entries
                .iter()
                .filter(|e| e.is_dir && e.size > 0)
                .filter_map(|e| {
                    // Try to match cache dir name to a bundle_id
                    Some((
                        e.name.clone(),
                        LeftoverEntry {
                            path: e.path.clone(),
                            size: e.size,
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default();

    app_map
        .values()
        .map(|info| {
            // Find leftovers from the cache dir
            let mut leftovers: Vec<LeftoverEntry> = Vec::new();

            // Check ~/Library/Caches/<bundle_id>
            let cache_key = &info.bundle_id;
            if let Some(leftover) = cache_map.get(cache_key.as_str()) {
                leftovers.push(leftover.clone());
            }

            // Check for partial bundle_id matches (e.g. bundle_id.ShipIt)
            for (key, leftover) in &cache_map {
                if key != cache_key && (key.starts_with(cache_key.as_str())) {
                    leftovers.push(leftover.clone());
                }
            }

            // Check ~/Library/Application Support/<bundle_id|name>
            let app_support = home.join("Library/Application Support").join(&info.bundle_id);
            if app_support.exists() {
                let size = dir_size_approx(&app_support);
                leftovers.push(LeftoverEntry {
                    path: app_support.to_string_lossy().to_string(),
                    size,
                });
            }

            AppEntry {
                name: info.name.clone(),
                bundle_id: info.bundle_id.clone(),
                app_path: info.app_path.clone(),
                size: info.size,
                last_opened: info.last_opened.clone(),
                leftovers,
                uninstall_name: uninstall_name_map.get(&info.bundle_id).cloned(),
            }
        })
        .collect()
}

// ── Orphan detection ──────────────────────────────────────────────────────────

fn collect_orphans(
    bundle_ids: &HashSet<String>,
    installed_names: &HashSet<String>,
) -> Vec<OrphanEntry> {
    orphans::find_orphans(bundle_ids, installed_names)
        .into_iter()
        .map(|c| OrphanEntry {
            path: c.path.to_string_lossy().to_string(),
            size: c.size,
            owner_app_present: false,
            last_modified: c.last_modified,
        })
        .collect()
}

// ── Large file unknowns ───────────────────────────────────────────────────────

/// Promote large_files from mole that aren't already covered by toolchains.
fn collect_large_file_unknowns(
    home_result: &crate::mole::types::MoleAnalyzeResult,
    unknown: &mut Vec<UnknownEntry>,
    toolchains: &[ToolchainEntry],
) {
    let known_roots: HashSet<&str> = toolchains.iter().map(|t| t.root.as_str()).collect();

    for lf in &home_result.large_files {
        // Only surface files > 500 MB that aren't under a known toolchain root
        if lf.size < 500_000_000 {
            continue;
        }
        let already_covered = known_roots
            .iter()
            .any(|root| lf.path.starts_with(root));
        if !already_covered {
            let path = PathBuf::from(&lf.path);
            let last_modified = get_last_modified(&path);
            unknown.push(UnknownEntry {
                path: lf.path.clone(),
                size: lf.size,
                last_modified,
            });
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn get_last_modified(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dt: chrono::DateTime<chrono::Utc> = modified.into();
    Some(dt.format("%Y-%m-%d").to_string())
}

/// List immediate subdirs with sizes (from filesystem, as a supplement to mole).
fn collect_subdirs(path: &Path) -> Vec<SubdirEntry> {
    let Ok(rd) = std::fs::read_dir(path) else {
        return vec![];
    };
    rd.flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .take(8) // cap to avoid too much I/O
        .map(|e| {
            let size = dir_size_approx(&e.path());
            SubdirEntry {
                path: e
                    .path()
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                size,
            }
        })
        .collect()
}

/// Recursive dir size (capped walk). The old first-level-only approximation
/// under-reported nested App Support / toolchain dirs by orders of magnitude.
fn dir_size_approx(path: &Path) -> u64 {
    utils::dir_size(path)
}

/// Scan a developer project directory for artifact subdirs (node_modules, target, etc.).
/// Only surfaces entries > 10 MB to avoid noise.
fn classify_project_dir_entries(
    result: &crate::mole::types::MoleAnalyzeResult,
) -> Vec<ProjectArtifact> {
    const ARTIFACT_NAMES: &[&str] = &[
        "node_modules",
        "target",
        ".next",
        ".nuxt",
        "dist",
        "build",
        "__pycache__",
        ".venv",
        ".gradle",
        "vendor",
        ".cache",
        ".turbo",
        ".parcel-cache",
    ];

    result
        .entries
        .iter()
        .filter(|e| e.is_dir && e.size > 10_000_000)
        .filter(|e| ARTIFACT_NAMES.contains(&e.name.as_str()))
        .map(|e| {
            let path = PathBuf::from(&e.path);
            let regen_hint = cache_catalog::lookup(&e.name)
                .and_then(|(_, _, h)| h)
                .map(|s| s.to_string());
            ProjectArtifact {
                path: e.path.clone(),
                size: e.size,
                marker: Some(e.name.clone()),
                regen_hint,
                last_modified: get_last_modified(&path),
            }
        })
        .collect()
}

/// Look for a marker file (package.json, Cargo.toml, etc.) in a directory
/// to provide a regen hint for project artifacts.
fn detect_marker(path: &Path) -> Option<String> {
    let markers = [
        ("package.json", "npm"),
        ("package-lock.json", "npm"),
        ("yarn.lock", "yarn"),
        ("pnpm-lock.yaml", "pnpm"),
        ("Cargo.toml", "cargo"),
        ("go.mod", "go"),
        ("build.gradle", "gradle"),
        ("pom.xml", "maven"),
        ("Gemfile", "bundler"),
        ("requirements.txt", "pip"),
        ("Pipfile", "pipenv"),
        ("pyproject.toml", "python"),
    ];

    // Check parent directory for marker files
    let parent = path.parent()?;
    for (marker, _tool) in &markers {
        if parent.join(marker).exists() {
            return Some((*marker).to_string());
        }
    }
    None
}
