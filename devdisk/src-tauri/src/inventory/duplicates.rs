/// Duplicate file finder — MD5-based, two-phase (group by size first, then hash).
/// Maps to "Duplicates" in requirement §1 (Disk Diag) + §4 (Disk Analyzer Pro).

use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;
use walkdir::WalkDir;
use crate::types::{DuplicateGroup, DuplicateScanResult};

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    ".Trash",
    "target",
    ".cargo/registry",
    "Library/CloudStorage",
];

fn should_skip(path: &Path) -> bool {
    let s = path.to_string_lossy();
    SKIP_DIRS.iter().any(|d| s.contains(d))
}

/// Hash a file with MD5, streaming in 1 MB chunks so large files never get
/// loaded into memory whole. Returns None on I/O error.
fn md5_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut ctx = md5::Context::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        ctx.consume(&buf[..n]);
    }
    Some(format!("{:x}", ctx.compute()))
}

pub fn scan(root: &str) -> Result<DuplicateScanResult> {
    let root_path = super::utils::resolve_root(root)?;
    let scan_root = root_path.clone();

    // ── Phase 1: group file paths by size ─────────────────────────────────────
    let mut size_map: HashMap<u64, Vec<String>> = HashMap::new();
    let mut files_scanned = 0u64;

    for entry in WalkDir::new(&root_path)
        .follow_links(false)
        .max_depth(8)
        .into_iter()
        .filter_entry(move |e| {
            !should_skip(e.path()) && !super::utils::is_system_skip(e.path(), &scan_root)
        })
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let size = match entry.metadata() {
            Ok(m) => m.len(),
            Err(_) => continue,
        };
        // Skip trivially small (padding, icons) and very large (slow to hash)
        if size < 8_192 || size > 200_000_000 {
            continue;
        }
        size_map
            .entry(size)
            .or_default()
            .push(entry.path().to_string_lossy().to_string());
        files_scanned += 1;
    }

    // ── Phase 2: for same-size groups, compute MD5 ───────────────────────────
    let mut hash_map: HashMap<String, Vec<String>> = HashMap::new();

    for (size, paths) in &size_map {
        if paths.len() < 2 {
            continue; // unique size → definitely unique file
        }
        for path in paths {
            if let Some(hash) = md5_file(Path::new(path)) {
                let key = format!("{}:{}", size, hash);
                hash_map.entry(key).or_default().push(path.clone());
            }
        }
    }

    // ── Phase 3: build DuplicateGroup structs ─────────────────────────────────
    let mut groups: Vec<DuplicateGroup> = hash_map
        .into_iter()
        .filter(|(_, paths)| paths.len() >= 2)
        .map(|(key, mut paths)| {
            let mut parts = key.splitn(2, ':');
            let size_each: u64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
            let hash = parts.next().unwrap_or("").to_string();
            let count = paths.len();
            let total_waste = size_each * (count as u64 - 1);
            let name = Path::new(paths.first().map(String::as_str).unwrap_or(""))
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            paths.sort();
            DuplicateGroup {
                hash,
                name,
                size_each,
                count,
                total_waste,
                paths,
            }
        })
        .collect();

    // Largest waste first
    groups.sort_by(|a, b| b.total_waste.cmp(&a.total_waste));

    let total_waste = groups.iter().map(|g| g.total_waste).sum();

    Ok(DuplicateScanResult {
        groups,
        total_waste,
        files_scanned,
        root: root_path.to_string_lossy().to_string(),
    })
}
