/// Dev-tool cache flush center — runs each tool's OFFICIAL cache-clean
/// command (npm cache clean, pip cache purge, brew cleanup, …) instead of
/// blindly deleting directories. Tools whose caches are plain dirs with no
/// clean command (nvm, gradle, cargo registry, …) are moved to Trash.

use anyhow::{Context, Result};
use serde::Serialize;
use std::path::PathBuf;

// ── Public types ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct ToolCache {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// Tool binary found (for command-based flushes) or cache dir exists.
    pub installed: bool,
    pub cache_path: String,
    pub cache_size: u64,
    /// "command" = official CLI clean · "trash" = move cache dir to Trash
    pub method: String,
    /// Human-readable description of what flushing runs/does.
    pub action_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FlushResult {
    pub id: String,
    pub ok: bool,
    pub freed_bytes: u64,
    pub output: String,
}

// ── Tool table ────────────────────────────────────────────────────────────────

enum Flush {
    /// Run `bin args…` (official clean command)
    Cmd(&'static str, &'static [&'static str]),
    /// Move the cache dir to Trash (no official clean command exists)
    TrashDir,
}

struct Tool {
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    /// Binary that must exist for Cmd flushes (also used for detection)
    bin: &'static str,
    /// Cache dir relative to $HOME (for sizing + TrashDir flushes)
    cache_rel: &'static str,
    flush: Flush,
}

static TOOLS: &[Tool] = &[
    // ── JS / Node ────────────────────────────────────────────────────────────
    Tool { id: "npm",     name: "npm",            icon: "📦", bin: "npm",
           cache_rel: ".npm/_cacache",            flush: Flush::Cmd("npm", &["cache", "clean", "--force"]) },
    Tool { id: "yarn",    name: "Yarn",           icon: "🧶", bin: "yarn",
           cache_rel: "Library/Caches/Yarn",      flush: Flush::Cmd("yarn", &["cache", "clean"]) },
    Tool { id: "pnpm",    name: "pnpm",           icon: "📦", bin: "pnpm",
           cache_rel: "Library/pnpm/store",       flush: Flush::Cmd("pnpm", &["store", "prune"]) },
    Tool { id: "bun",     name: "Bun",            icon: "🥟", bin: "bun",
           cache_rel: ".bun/install/cache",       flush: Flush::Cmd("bun", &["pm", "cache", "rm"]) },
    Tool { id: "nvm",     name: "nvm",            icon: "🟩", bin: "",
           cache_rel: ".nvm/.cache",              flush: Flush::TrashDir },
    Tool { id: "deno",    name: "Deno",           icon: "🦕", bin: "",
           cache_rel: "Library/Caches/deno",      flush: Flush::TrashDir },
    Tool { id: "node-gyp", name: "node-gyp",      icon: "🔧", bin: "",
           cache_rel: "Library/Caches/node-gyp",  flush: Flush::TrashDir },

    // ── Python ───────────────────────────────────────────────────────────────
    Tool { id: "pip",     name: "pip (PyPI)",     icon: "🐍", bin: "pip3",
           cache_rel: "Library/Caches/pip",       flush: Flush::Cmd("pip3", &["cache", "purge"]) },
    Tool { id: "uv",      name: "uv",             icon: "⚡", bin: "uv",
           cache_rel: "Library/Caches/uv",        flush: Flush::Cmd("uv", &["cache", "clean"]) },
    Tool { id: "conda",   name: "Conda",          icon: "🅒", bin: "conda",
           cache_rel: "",                         flush: Flush::Cmd("conda", &["clean", "-a", "-y"]) },
    Tool { id: "pycache", name: "Python __pycache__", icon: "🐍", bin: "",
           cache_rel: "Library/Caches/com.apple.python", flush: Flush::TrashDir },

    // ── Rust / Go / JVM ──────────────────────────────────────────────────────
    Tool { id: "cargo",   name: "Cargo registry", icon: "🦀", bin: "",
           cache_rel: ".cargo/registry/cache",    flush: Flush::TrashDir },
    Tool { id: "go",      name: "Go build cache", icon: "🐹", bin: "go",
           cache_rel: "Library/Caches/go-build",  flush: Flush::Cmd("go", &["clean", "-cache", "-testcache"]) },
    Tool { id: "gradle",  name: "Gradle",         icon: "🐘", bin: "",
           cache_rel: ".gradle/caches",           flush: Flush::TrashDir },
    Tool { id: "maven",   name: "Maven (.m2)",    icon: "🪶", bin: "",
           cache_rel: ".m2/repository/.cache",    flush: Flush::TrashDir },

    // ── Ruby / PHP / iOS ─────────────────────────────────────────────────────
    Tool { id: "gem",     name: "RubyGems",       icon: "💎", bin: "gem",
           cache_rel: ".gem",                     flush: Flush::Cmd("gem", &["cleanup"]) },
    Tool { id: "pods",    name: "CocoaPods",      icon: "🍫", bin: "pod",
           cache_rel: "Library/Caches/CocoaPods", flush: Flush::Cmd("pod", &["cache", "clean", "--all"]) },
    Tool { id: "composer", name: "Composer",      icon: "🎼", bin: "composer",
           cache_rel: "Library/Caches/composer",  flush: Flush::Cmd("composer", &["clear-cache"]) },

    // ── System / platform ────────────────────────────────────────────────────
    Tool { id: "brew",    name: "Homebrew",       icon: "🍺", bin: "brew",
           cache_rel: "Library/Caches/Homebrew",  flush: Flush::Cmd("brew", &["cleanup", "-s", "--prune=all"]) },
    Tool { id: "docker",  name: "Docker",         icon: "🐳", bin: "docker",
           cache_rel: "",                         flush: Flush::Cmd("docker", &["system", "prune", "-f"]) },
    Tool { id: "deriveddata", name: "Xcode DerivedData", icon: "🔨", bin: "",
           cache_rel: "Library/Developer/Xcode/DerivedData", flush: Flush::TrashDir },
    Tool { id: "simulators", name: "Unavailable Simulators", icon: "📱", bin: "xcrun",
           cache_rel: "",                         flush: Flush::Cmd("xcrun", &["simctl", "delete", "unavailable"]) },
    Tool { id: "tsc",     name: "TypeScript",     icon: "🔷", bin: "",
           cache_rel: "Library/Caches/typescript", flush: Flush::TrashDir },
];

// ── Binary discovery (GUI apps don't inherit the shell PATH) ──────────────────

fn bin_dirs() -> Vec<PathBuf> {
    let mut dirs_v = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ];
    if let Some(home) = dirs::home_dir() {
        dirs_v.push(home.join(".cargo/bin"));
        dirs_v.push(home.join(".bun/bin"));
        dirs_v.push(home.join(".local/bin"));
        dirs_v.push(home.join(".deno/bin"));
        dirs_v.push(home.join("go/bin"));
        dirs_v.push(home.join("miniconda3/bin"));
        dirs_v.push(home.join("anaconda3/bin"));
        // nvm-managed node bins (highest version first)
        let nvm = home.join(".nvm/versions/node");
        if let Ok(rd) = std::fs::read_dir(&nvm) {
            let mut versions: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
            versions.sort();
            versions.reverse();
            dirs_v.extend(versions);
        }
    }
    dirs_v
}

fn find_bin(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    bin_dirs().into_iter().map(|d| d.join(name)).find(|p| p.exists())
}

/// PATH for child commands — tools like npm need `node` resolvable too.
/// Public: codex (a Node launcher script) needs this as well.
pub fn child_path_env() -> String {
    let mut parts: Vec<String> = bin_dirs()
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    if let Ok(existing) = std::env::var("PATH") {
        parts.push(existing);
    }
    parts.join(":")
}

// ── Public API ────────────────────────────────────────────────────────────────

/// List all known tool caches with detection + sizes.
/// Only returns entries that are installed or have a non-empty cache.
/// Sizing runs in parallel — caches can be many GB and walkdir is IO-bound.
pub fn list_tool_caches() -> Result<Vec<ToolCache>> {
    let home = dirs::home_dir().context("No home dir")?;

    let results: Vec<Option<ToolCache>> = std::thread::scope(|scope| {
        let handles: Vec<_> = TOOLS
            .iter()
            .map(|t| {
                let home = home.clone();
                scope.spawn(move || {
                    let cache_path = if t.cache_rel.is_empty() {
                        PathBuf::new()
                    } else {
                        home.join(t.cache_rel)
                    };
                    let cache_size = if t.cache_rel.is_empty() || !cache_path.exists() {
                        0
                    } else {
                        crate::inventory::utils::dir_size(&cache_path)
                    };

                    let bin_found = find_bin(t.bin).is_some();
                    let installed = match t.flush {
                        Flush::Cmd(..) => bin_found,
                        Flush::TrashDir => cache_path.exists(),
                    };

                    // Hide tools neither installed nor having cache on disk
                    if !installed && cache_size == 0 {
                        return None;
                    }

                    let (method, action_label) = match &t.flush {
                        Flush::Cmd(bin, args) => {
                            ("command".to_string(), format!("{bin} {}", args.join(" ")))
                        }
                        Flush::TrashDir => {
                            ("trash".to_string(), format!("Move ~/{} to Trash", t.cache_rel))
                        }
                    };

                    Some(ToolCache {
                        id: t.id.to_string(),
                        name: t.name.to_string(),
                        icon: t.icon.to_string(),
                        installed,
                        cache_path: cache_path.to_string_lossy().to_string(),
                        cache_size,
                        method,
                        action_label,
                    })
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(None)).collect()
    });

    let mut out: Vec<ToolCache> = results.into_iter().flatten().collect();
    // Biggest caches first
    out.sort_by(|a, b| b.cache_size.cmp(&a.cache_size));
    Ok(out)
}

/// Flush one tool's cache. Measures before/after size to report bytes freed.
pub fn flush_tool_cache(id: &str) -> Result<FlushResult> {
    let home = dirs::home_dir().context("No home dir")?;
    let tool = TOOLS
        .iter()
        .find(|t| t.id == id)
        .ok_or_else(|| anyhow::anyhow!("Unknown tool: {id}"))?;

    let cache_path = if tool.cache_rel.is_empty() {
        PathBuf::new()
    } else {
        home.join(tool.cache_rel)
    };
    let before = if cache_path.as_os_str().is_empty() || !cache_path.exists() {
        0
    } else {
        crate::inventory::utils::dir_size(&cache_path)
    };

    let output = match &tool.flush {
        Flush::Cmd(bin, args) => {
            let bin_path = find_bin(bin)
                .ok_or_else(|| anyhow::anyhow!("{bin} not found — is it installed?"))?;
            let out = std::process::Command::new(&bin_path)
                .args(*args)
                .env("PATH", child_path_env())
                .output()
                .with_context(|| format!("Failed to run {bin}"))?;
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if !out.status.success() {
                return Ok(FlushResult {
                    id: id.to_string(),
                    ok: false,
                    freed_bytes: 0,
                    output: combined.trim().chars().take(600).collect(),
                });
            }
            combined
        }
        Flush::TrashDir => {
            if !cache_path.exists() {
                anyhow::bail!("Cache directory not found: {}", cache_path.display());
            }
            trash::delete(&cache_path)
                .with_context(|| format!("Failed to trash {}", cache_path.display()))?;
            format!("Moved {} to Trash", cache_path.display())
        }
    };

    let after = if cache_path.as_os_str().is_empty() || !cache_path.exists() {
        0
    } else {
        crate::inventory::utils::dir_size(&cache_path)
    };

    Ok(FlushResult {
        id: id.to_string(),
        ok: true,
        freed_bytes: before.saturating_sub(after),
        output: output.trim().chars().take(600).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Functional: detection must find at least npm/brew-class tools on a dev
    /// machine and report sane sizes.
    #[test]
    fn tool_cache_listing_works() {
        let list = list_tool_caches().expect("listing failed");
        assert!(!list.is_empty(), "no tools detected on a dev machine?");
        for t in &list {
            assert!(!t.id.is_empty() && !t.name.is_empty());
            assert!(t.method == "command" || t.method == "trash");
        }
    }

    #[test]
    fn find_bin_locates_common_tools() {
        // brew is a prerequisite of this whole app
        assert!(find_bin("brew").is_some(), "brew should be discoverable");
    }
}
