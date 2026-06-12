/// System junk scanner — crash reports, app logs, Xcode data, iOS backups, temp files.
/// Maps to "System" category in requirement §1 (Disk Diag) + §3 (Disk Clean App).

use anyhow::Result;
use std::path::Path;
use crate::types::SystemScanResult;
use super::utils::{entry, scan_children};

pub fn scan() -> Result<SystemScanResult> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("No home dir"))?;

    // ── Crash / diagnostic reports ────────────────────────────────────────────
    let mut crash_reports = Vec::new();
    for dir in [
        home.join("Library/Logs/DiagnosticReports"),
        Path::new("/Library/Logs/DiagnosticReports").to_path_buf(),
    ] {
        crash_reports.extend(scan_children(&dir, "Crash report"));
    }
    // Also add *.crash files directly
    let user_crash = home.join("Library/Logs/DiagnosticReports");
    if user_crash.exists() {
        if let Ok(rd) = std::fs::read_dir(&user_crash) {
            for e in rd.flatten() {
                let p = e.path();
                let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                if ext == "crash" || ext == "hang" || ext == "diag" {
                    if let Some(entry) = entry(&p, "Crash log") {
                        if !crash_reports.iter().any(|x: &crate::types::CleanableEntry| x.path == entry.path) {
                            crash_reports.push(entry);
                        }
                    }
                }
            }
        }
    }

    // ── App / system logs ─────────────────────────────────────────────────────
    let mut system_logs = Vec::new();
    let logs_dir = home.join("Library/Logs");
    if logs_dir.exists() {
        if let Ok(rd) = std::fs::read_dir(&logs_dir) {
            for e in rd.flatten() {
                let p = e.path();
                let name = p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                // Skip mole's logs — those feed the history tab
                if name == "mole" {
                    continue;
                }
                let label = format!("App log — {}", name);
                if let Some(ent) = entry(&p, &label) {
                    system_logs.push(ent);
                }
            }
        }
    }
    // macOS crash reporter audit tokens
    if let Some(e) = entry(
        &home.join("Library/Saved Application State"),
        "Saved application state",
    ) {
        system_logs.push(e);
    }

    // ── Xcode / developer data ────────────────────────────────────────────────
    let mut xcode_data = Vec::new();
    for (rel, label) in [
        ("Library/Developer/Xcode/DerivedData", "Xcode DerivedData"),
        ("Library/Developer/Xcode/Archives", "Xcode Archives"),
        (
            "Library/Developer/Xcode/iOS DeviceSupport",
            "iOS Device Support",
        ),
        (
            "Library/Developer/Xcode/watchOS DeviceSupport",
            "watchOS Device Support",
        ),
        (
            "Library/Developer/Xcode/tvOS DeviceSupport",
            "tvOS Device Support",
        ),
        (
            "Library/Developer/CoreSimulator/Caches",
            "Simulator Caches",
        ),
        (
            "Library/Developer/CoreSimulator/Devices",
            "Simulator Devices",
        ),
    ] {
        if let Some(e) = entry(&home.join(rel), label) {
            xcode_data.push(e);
        }
    }

    // ── iOS backups ───────────────────────────────────────────────────────────
    let mut ios_backups = Vec::new();
    let backup_dir = home.join("Library/Application Support/MobileSync/Backup");
    for child in scan_children(&backup_dir, "iOS Backup") {
        ios_backups.push(child);
    }
    // Also check iCloud backup cache
    if let Some(e) = entry(
        &home.join("Library/Application Support/MobileSync"),
        "MobileSync data",
    ) {
        // Only add if not already covered by per-backup entries
        if ios_backups.is_empty() {
            ios_backups.push(e);
        }
    }

    // ── Temp files ────────────────────────────────────────────────────────────
    let mut temp_files = Vec::new();
    if let Some(e) = entry(
        &home.join("Library/Caches/TemporaryItems"),
        "Temporary items",
    ) {
        temp_files.push(e);
    }
    // /private/tmp is world-readable
    for child in scan_children(Path::new("/private/tmp"), "System temp") {
        temp_files.push(child);
    }
    // Fontd cache
    if let Some(e) = entry(
        &home.join("Library/Caches/com.apple.FontRegistry"),
        "Font registry cache",
    ) {
        temp_files.push(e);
    }

    let total = [
        &crash_reports,
        &system_logs,
        &xcode_data,
        &ios_backups,
        &temp_files,
    ]
    .iter()
    .flat_map(|v| v.iter())
    .map(|e| e.size)
    .sum();

    Ok(SystemScanResult {
        crash_reports,
        system_logs,
        xcode_data,
        ios_backups,
        temp_files,
        total,
    })
}
