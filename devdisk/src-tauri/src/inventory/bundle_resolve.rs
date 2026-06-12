/// Parse Info.plist for installed .app bundles.
/// Provides bundle_id, display name, version, and last-opened date.

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub app_path: String,
    pub size: u64,
    pub last_opened: Option<String>,
}

/// Parse a single .app bundle's Info.plist.
/// Returns None if the plist is missing or unparseable.
pub fn resolve_bundle(app_path: &Path, size: u64) -> Option<AppInfo> {
    let plist_path = app_path.join("Contents/Info.plist");
    if !plist_path.exists() {
        return None;
    }

    let value = plist::Value::from_file(&plist_path).ok()?;
    let dict = value.as_dictionary()?;

    let bundle_id = dict
        .get("CFBundleIdentifier")
        .and_then(|v| v.as_string())
        .unwrap_or("unknown")
        .to_string();

    let name = dict
        .get("CFBundleDisplayName")
        .or_else(|| dict.get("CFBundleName"))
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| {
            app_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown")
        })
        .to_string();

    let version = dict
        .get("CFBundleShortVersionString")
        .and_then(|v| v.as_string())
        .unwrap_or("unknown")
        .to_string();

    let last_opened = get_last_opened(app_path);

    Some(AppInfo {
        bundle_id,
        name,
        version,
        app_path: app_path.to_string_lossy().to_string(),
        size,
        last_opened,
    })
}

/// Build a lookup map: bundle_id → AppInfo, from a list of .app entries.
pub fn build_bundle_map(
    app_paths: &[(&Path, u64)],
) -> HashMap<String, AppInfo> {
    let mut map = HashMap::new();
    for (path, size) in app_paths {
        if let Some(info) = resolve_bundle(path, *size) {
            map.insert(info.bundle_id.clone(), info);
        }
    }
    map
}

/// Query Spotlight for the last-used date of an app.
/// `mdls -name kMDItemLastUsedDate -raw <path>` → "YYYY-MM-DD HH:MM:SS +0000" or "(null)"
fn get_last_opened(app_path: &Path) -> Option<String> {
    let path_str = app_path.to_string_lossy();
    let output = std::process::Command::new("mdls")
        .args(["-name", "kMDItemLastUsedDate", "-raw", &path_str])
        .output()
        .ok()?;

    let raw = String::from_utf8_lossy(&output.stdout);
    let trimmed = raw.trim();

    if trimmed == "(null)" || trimmed.is_empty() {
        // Fall back to bundle mtime
        let meta = std::fs::metadata(app_path).ok()?;
        let modified = meta.modified().ok()?;
        let dt: chrono::DateTime<chrono::Utc> = modified.into();
        return Some(dt.format("%Y-%m-%d").to_string());
    }

    // mdls returns "2026-06-05 13:45:22 +0000" — take first 10 chars
    trimmed.get(..10).map(|s| s.to_string())
}
