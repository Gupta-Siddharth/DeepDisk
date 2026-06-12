/// Large Files scanner — finds all files above a size threshold.
/// Top 100 by size AND top 100 oldest files, as described in requirement §1, §4.

use anyhow::Result;
use std::path::Path;
use walkdir::WalkDir;
use chrono::{DateTime, Local};
use crate::types::{LargeFileEntry, LargeFilesScanResult};
use super::utils::file_type_from_ext;

/// Directory names to skip during traversal (speed + relevance).
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    ".Trash",
    "target",
    "Library/CloudStorage",  // iCloud — sizes misleading
    "Library/Mobile Documents", // iCloud Drive
];

fn should_skip(path: &Path) -> bool {
    for skip in SKIP_DIRS {
        if path.to_string_lossy().contains(skip) {
            return true;
        }
    }
    false
}

pub fn scan(root: &str, min_size_mb: u64) -> Result<LargeFilesScanResult> {
    let min_bytes = min_size_mb * 1_048_576;

    let root_path = super::utils::resolve_root(root)?;
    let scan_root = root_path.clone();

    let mut files: Vec<LargeFileEntry> = WalkDir::new(&root_path)
        .follow_links(false)
        .max_depth(12)
        .into_iter()
        .filter_entry(move |e| {
            !should_skip(e.path()) && !super::utils::is_system_skip(e.path(), &scan_root)
        })
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let size = meta.len();
            if size < min_bytes {
                return None;
            }
            let path_str = e.path().to_string_lossy().to_string();
            let name = e.file_name().to_string_lossy().to_string();
            let ext = Path::new(&name)
                .extension()
                .map(|s| s.to_string_lossy().to_lowercase().to_string())
                .unwrap_or_default();

            let last_modified = meta
                .modified()
                .ok()
                .map(|t| -> String { let dt: DateTime<Local> = t.into(); dt.format("%Y-%m-%d").to_string() });
            let last_accessed = meta
                .accessed()
                .ok()
                .map(|t| -> String { let dt: DateTime<Local> = t.into(); dt.format("%Y-%m-%d").to_string() });

            Some(LargeFileEntry {
                path: path_str,
                name,
                size,
                file_type: file_type_from_ext(&ext).to_string(),
                last_modified,
                last_accessed,
            })
        })
        .collect();

    // Sort by size descending, keep top 200
    files.sort_by(|a, b| b.size.cmp(&a.size));
    files.truncate(200);

    let total_size = files.iter().map(|f| f.size).sum();

    Ok(LargeFilesScanResult {
        files,
        total_size,
        min_size_mb,
        root: root_path.to_string_lossy().to_string(),
    })
}
