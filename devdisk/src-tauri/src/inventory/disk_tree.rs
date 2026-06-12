/// Disk space tree builder — recursive folder sizes for visualization (treemap/sunburst).
/// Maps to "Disk Space Analyzer" features in requirement §2 and §5.

use anyhow::Result;
use std::path::Path;
use crate::types::DiskTreeNode;
use super::utils::dir_size;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    ".Trash",
    "Library/CloudStorage",
    "Library/Mobile Documents",
];

fn should_skip(path: &Path) -> bool {
    let s = path.to_string_lossy();
    SKIP_DIRS.iter().any(|d| s.contains(d))
}

/// Build a DiskTreeNode tree up to `depth` levels deep.
/// Each level keeps only the top 20 children by size to keep the response compact.
fn build_node(path: &Path, depth: u8) -> DiskTreeNode {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    let is_dir = path.is_dir();

    if !is_dir {
        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
        return DiskTreeNode {
            name,
            path: path.to_string_lossy().to_string(),
            size,
            is_dir: false,
            children: vec![],
        };
    }

    if depth == 0 {
        // Leaf directory — compute total size without children
        let size = dir_size(path);
        return DiskTreeNode {
            name,
            path: path.to_string_lossy().to_string(),
            size,
            is_dir: true,
            children: vec![],
        };
    }

    let mut children: Vec<DiskTreeNode> = std::fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let p = e.path();
            !should_skip(&p)
        })
        .map(|e| build_node(&e.path(), depth - 1))
        .filter(|n| n.size > 0)
        .collect();

    // Compute the directory total from ALL children BEFORE truncating —
    // otherwise the parent under-reports by whatever the dropped tail held.
    let size: u64 = children.iter().map(|c| c.size).sum();

    // Keep the top 20 by size for compact response
    children.sort_by(|a, b| b.size.cmp(&a.size));
    children.truncate(20);

    DiskTreeNode {
        name,
        path: path.to_string_lossy().to_string(),
        size,
        is_dir: true,
        children,
    }
}

pub fn scan(root: &str, depth: u8) -> Result<DiskTreeNode> {
    let path = super::utils::resolve_root(root)?;

    // Cap depth at 4 to prevent huge responses
    let depth = depth.min(4);
    Ok(build_node_rooted(&path, depth, &path))
}

/// Like build_node but with full-system skip rules applied relative to the
/// original scan root (so "/" scans don't walk the sealed system snapshot,
/// firmlink duplicates, or external volumes).
fn build_node_rooted(path: &Path, depth: u8, scan_root: &Path) -> DiskTreeNode {
    if super::utils::is_system_skip(path, scan_root) {
        return DiskTreeNode {
            name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            path: path.to_string_lossy().to_string(),
            size: 0,
            is_dir: true,
            children: vec![],
        };
    }
    if scan_root == Path::new("/") {
        // Re-implement the recursion with skip rules for root scans
        return build_node_filtered(path, depth, scan_root);
    }
    build_node(path, depth)
}

fn build_node_filtered(path: &Path, depth: u8, scan_root: &Path) -> DiskTreeNode {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    if !path.is_dir() {
        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
        return DiskTreeNode { name, path: path.to_string_lossy().to_string(), size, is_dir: false, children: vec![] };
    }

    if depth == 0 {
        let size = dir_size(path);
        return DiskTreeNode { name, path: path.to_string_lossy().to_string(), size, is_dir: true, children: vec![] };
    }

    let mut children: Vec<DiskTreeNode> = std::fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let p = e.path();
            !should_skip(&p) && !super::utils::is_system_skip(&p, scan_root)
        })
        .map(|e| build_node_filtered(&e.path(), depth - 1, scan_root))
        .filter(|n| n.size > 0)
        .collect();

    let size: u64 = children.iter().map(|c| c.size).sum();
    children.sort_by(|a, b| b.size.cmp(&a.size));
    children.truncate(20);

    DiskTreeNode { name, path: path.to_string_lossy().to_string(), size, is_dir: true, children }
}
