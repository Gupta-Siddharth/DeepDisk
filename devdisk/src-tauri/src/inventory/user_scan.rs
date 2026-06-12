/// User-space junk scanner — Downloads, browser caches, Mail attachments, Trash.
/// Maps to "User" category in requirement §1 + §3 (Disk Clean App features).

use anyhow::Result;
use std::path::Path;
use walkdir::WalkDir;
use chrono::{DateTime, Local};
use crate::types::{CleanableEntry, LargeFileEntry, UserScanResult};
use super::utils::{entry, file_type_from_ext};

fn scan_downloads(home: &Path) -> Vec<LargeFileEntry> {
    let downloads = home.join("Downloads");
    if !downloads.exists() {
        return vec![];
    }

    let mut files: Vec<LargeFileEntry> = WalkDir::new(&downloads)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let size = meta.len();
            if size < 512_000 {
                return None; // skip < 512 KB
            }
            let path = e.path().to_string_lossy().to_string();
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
                path,
                name,
                size,
                file_type: file_type_from_ext(&ext).to_string(),
                last_modified,
                last_accessed,
            })
        })
        .collect();

    files.sort_by(|a, b| b.size.cmp(&a.size));
    files.truncate(300);
    files
}

fn scan_browser_caches(home: &Path) -> Vec<CleanableEntry> {
    let caches = home.join("Library/Caches");
    let mut result = Vec::new();

    // Chromium-based browsers
    for (bundle, label) in [
        ("com.google.Chrome", "Google Chrome Cache"),
        ("com.google.Chrome.beta", "Chrome Beta Cache"),
        ("com.google.Chrome.canary", "Chrome Canary Cache"),
        ("com.brave.Browser", "Brave Browser Cache"),
        ("com.microsoft.edgemac", "Microsoft Edge Cache"),
        ("com.operasoftware.Opera", "Opera Cache"),
        ("com.vivaldi.Vivaldi", "Vivaldi Cache"),
        ("com.codeium.codeium-browser", "Codeium Browser Cache"),
    ] {
        if let Some(e) = entry(&caches.join(bundle), label) {
            result.push(e);
        }
        // Also check Application Support cache
        if let Some(e) = entry(
            &home
                .join("Library/Application Support")
                .join(bundle)
                .join("Default/Cache"),
            label,
        ) {
            result.push(e);
        }
    }

    // Firefox
    for rel in [
        "Library/Caches/org.mozilla.firefox",
        "Library/Caches/Firefox",
    ] {
        if let Some(e) = entry(&home.join(rel), "Firefox Cache") {
            result.push(e);
        }
    }

    // Safari
    for (rel, label) in [
        ("Library/Caches/com.apple.Safari", "Safari Cache"),
        ("Library/Safari/LocalStorage", "Safari Local Storage"),
        ("Library/WebKit/com.apple.Safari", "Safari WebKit Storage"),
        (
            "Library/Caches/com.apple.WebKit.WebContent",
            "Safari WebContent Cache",
        ),
    ] {
        if let Some(e) = entry(&home.join(rel), label) {
            result.push(e);
        }
    }

    result
}

/// Installer file extensions — mirrors mole's `mo installer` feature.
const INSTALLER_EXTS: &[&str] = &["dmg", "pkg", "iso", "xip", "mpkg"];

/// Find installer files in Downloads + Desktop (top 3 levels).
fn scan_installers(home: &Path) -> Vec<LargeFileEntry> {
    let mut files: Vec<LargeFileEntry> = Vec::new();

    for dir in [home.join("Downloads"), home.join("Desktop")] {
        if !dir.exists() {
            continue;
        }
        for e in WalkDir::new(&dir)
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let name = e.file_name().to_string_lossy().to_string();
            let ext = Path::new(&name)
                .extension()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !INSTALLER_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            let last_modified = meta.modified().ok().map(|t| -> String {
                let dt: DateTime<Local> = t.into();
                dt.format("%Y-%m-%d").to_string()
            });
            files.push(LargeFileEntry {
                path: e.path().to_string_lossy().to_string(),
                name,
                size: meta.len(),
                file_type: "archive".to_string(),
                last_modified,
                last_accessed: None,
            });
        }
    }

    files.sort_by(|a, b| b.size.cmp(&a.size));
    files
}

pub fn scan() -> Result<UserScanResult> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("No home dir"))?;

    let installers = scan_installers(&home);
    let installer_paths: std::collections::HashSet<&str> =
        installers.iter().map(|f| f.path.as_str()).collect();

    // Downloads list excludes installers — they get their own section
    let downloads: Vec<LargeFileEntry> = scan_downloads(&home)
        .into_iter()
        .filter(|f| !installer_paths.contains(f.path.as_str()))
        .collect();
    let browser_caches = scan_browser_caches(&home);

    // Mail download attachments
    let mut mail_downloads = Vec::new();
    for rel in [
        "Library/Mail Downloads",
        "Library/Containers/com.apple.mail/Data/Library/Mail Downloads",
        "Library/Containers/com.apple.mail/Data/Library/Logs",
    ] {
        if let Some(e) = entry(&home.join(rel), "Mail Downloads") {
            mail_downloads.push(e);
        }
    }

    // iOS Photo conversion cache
    let mut ios_photo_cache = Vec::new();
    for (rel, label) in [
        (
            "Library/Caches/com.apple.Photos.ImageConversionService",
            "Photos Conversion Cache",
        ),
        (
            "Library/Caches/com.apple.photostream-agent",
            "PhotoStream Cache",
        ),
        (
            "Library/Caches/com.apple.iCloudPhotoLibrary",
            "iCloud Photo Cache",
        ),
    ] {
        if let Some(e) = entry(&home.join(rel), label) {
            ios_photo_cache.push(e);
        }
    }

    // Trash size (display only — don't auto-select)
    let trash_path = home.join(".Trash");
    let trash_size: u64 = WalkDir::new(&trash_path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum();

    let total = downloads.iter().map(|f| f.size).sum::<u64>()
        + installers.iter().map(|f| f.size).sum::<u64>()
        + browser_caches.iter().map(|e| e.size).sum::<u64>()
        + mail_downloads.iter().map(|e| e.size).sum::<u64>()
        + ios_photo_cache.iter().map(|e| e.size).sum::<u64>()
        + trash_size;

    Ok(UserScanResult {
        downloads,
        installers,
        browser_caches,
        mail_downloads,
        ios_photo_cache,
        trash_size,
        total,
    })
}
