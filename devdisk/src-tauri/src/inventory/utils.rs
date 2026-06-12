/// Shared helpers for the inventory scanner modules.

use std::path::Path;
use walkdir::WalkDir;
use chrono::{DateTime, Local};
use crate::types::CleanableEntry;

/// Recursively sum file bytes under `path` (follows no symlinks).
pub fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Format a SystemTime as "YYYY-MM-DD".
pub fn fmt_mtime(path: &Path) -> Option<String> {
    let dt: DateTime<Local> = path.metadata().ok()?.modified().ok()?.into();
    Some(dt.format("%Y-%m-%d").to_string())
}

/// Build a CleanableEntry for a directory (or file), returning None if size == 0.
pub fn entry(path: &Path, label: &str) -> Option<CleanableEntry> {
    if !path.exists() {
        return None;
    }
    let size = if path.is_dir() { dir_size(path) } else { path.metadata().ok()?.len() };
    if size == 0 {
        return None;
    }
    Some(CleanableEntry {
        id: path.to_string_lossy().to_string(),
        path: path.to_string_lossy().to_string(),
        label: label.to_string(),
        size,
        last_modified: fmt_mtime(path),
    })
}

/// Scan immediate children of `dir`, returning CleanableEntry for each.
pub fn scan_children(dir: &Path, label_prefix: &str) -> Vec<CleanableEntry> {
    if !dir.exists() {
        return vec![];
    }
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_string_lossy().to_string();
            let label = format!("{} — {}", label_prefix, name);
            self::entry(&p, &label)
        })
        .collect()
}

/// Absolute prefixes that full-system ("/") scans must skip:
/// the sealed system snapshot, virtual filesystems, firmlink duplicates,
/// and binary directories that can never hold user-cleanable data.
pub const SYSTEM_SKIP_PREFIXES: &[&str] = &[
    "/System",      // sealed snapshot (read-only) + /System/Volumes firmlinks
    "/dev",
    "/private/var/db",
    "/private/var/folders",
    "/private/var/vm",
    "/Network",
    "/cores",
    "/bin", "/sbin",
    "/usr/bin", "/usr/sbin", "/usr/lib", "/usr/libexec",
    "/usr/share", "/usr/standalone",
];

/// Resolve "~" / "$HOME" and validate; returns canonical scan root.
pub fn resolve_root(root: &str) -> anyhow::Result<std::path::PathBuf> {
    let path = if root == "~" || root == "$HOME" {
        dirs::home_dir().ok_or_else(|| anyhow::anyhow!("No home dir"))?
    } else if let Some(rest) = root.strip_prefix("~/") {
        dirs::home_dir()
            .ok_or_else(|| anyhow::anyhow!("No home dir"))?
            .join(rest)
    } else {
        std::path::PathBuf::from(root)
    };
    if !path.exists() {
        anyhow::bail!("Path does not exist: {}", path.display());
    }
    Ok(path)
}

/// True if `path` must be skipped during a scan rooted at `scan_root`.
/// When scanning "/", also skips /Volumes (externals get scanned explicitly)
/// and Time Machine snapshots are always skipped.
pub fn is_system_skip(path: &Path, scan_root: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.contains("com.apple.TimeMachine") {
        return true;
    }
    let root_is_slash = scan_root == Path::new("/");
    if root_is_slash {
        if s.starts_with("/Volumes/") || s == "/Volumes" {
            return true;
        }
        if SYSTEM_SKIP_PREFIXES.iter().any(|p| s.starts_with(p)) {
            return true;
        }
    }
    false
}

/// Map a file extension to a friendly type category string.
pub fn file_type_from_ext(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        "mp4" | "mov" | "mkv" | "avi" | "m4v" | "wmv" | "flv" | "webm" | "ts" => "video",
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "tiff" | "raw" | "bmp" | "psd" => "image",
        "zip" | "tar" | "gz" | "bz2" | "7z" | "rar" | "dmg" | "pkg" | "iso" | "img" => "archive",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pages" | "numbers" | "key" => {
            "document"
        }
        "app" => "app",
        "vmdk" | "vdi" | "vhd" | "ova" => "vm",
        _ => "other",
    }
}
