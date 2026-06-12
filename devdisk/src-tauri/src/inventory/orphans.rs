/// Detect orphaned Library dirs — directories under ~/Library/* that map to
/// no installed application. mole's `clean` also handles these, but we surface
/// them here for labelling and the LLM's judgment.

use crate::mole;
use std::collections::HashSet;
use std::path::PathBuf;

pub struct OrphanCandidate {
    pub path: PathBuf,
    pub size: u64,
    pub last_modified: Option<String>,
}

/// Scan the standard Library scatter dirs and return entries whose name
/// does not match any known installed bundle_id or app name.
pub fn find_orphans(
    installed_bundle_ids: &HashSet<String>,
    installed_names: &HashSet<String>,
) -> Vec<OrphanCandidate> {
    let home = match dirs::home_dir() {
        Some(h) => h,
        None => return vec![],
    };

    // These are the dirs mole and the spec identify as leftover scatter locations
    let scatter_dirs = [
        "Library/Application Support",
        "Library/Containers",
        "Library/Logs",
    ];

    let mut candidates = Vec::new();

    for dir_suffix in &scatter_dirs {
        let dir = home.join(dir_suffix);
        if !dir.exists() {
            continue;
        }

        // Use mole to get sizes for each entry rather than walking ourselves
        let result = match mole::run_analyze(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };

        for entry in result.entries {
            if !entry.is_dir {
                continue;
            }

            let name = &entry.name;

            // Skip hidden/system entries
            if name.starts_with('.') || is_apple_system(name) {
                continue;
            }

            // Check if name matches a known bundle_id or app name
            let name_lower = name.to_lowercase();

            // Match against bundle_ids (exact, prefix, contains)
            let matches_bundle = installed_bundle_ids.contains(name)
                || installed_bundle_ids.iter().any(|id| {
                    let id_lower = id.to_lowercase();
                    name.starts_with(id.as_str())
                        || id.starts_with(name.as_str())
                        || id_lower.contains(&name_lower)
                        || name_lower.contains(&id_lower)
                });

            // Match against app display names (case-insensitive)
            let matches_name = installed_names.iter().any(|app_name| {
                let app_lower = app_name.to_lowercase();
                app_lower == name_lower
                    || name_lower.contains(&app_lower)
                    || app_lower.contains(&name_lower)
            });

            let is_known = matches_bundle || matches_name;

            if !is_known {
                let path = PathBuf::from(&entry.path);
                let last_modified = get_last_modified(&path);
                candidates.push(OrphanCandidate {
                    path,
                    size: entry.size,
                    last_modified,
                });
            }
        }
    }

    candidates
}

/// True for Apple system bundle prefixes that should never be orphan-flagged.
fn is_apple_system(name: &str) -> bool {
    name.starts_with("com.apple.")
        || name.starts_with("com.Apple.")
        || name.starts_with("Apple")
        || name.starts_with("MobileSync")
        || name.starts_with("AddressBook")
        || name.starts_with("CallHistoryDB")
        || name.starts_with("FaceTime")
        || name.starts_with("Safari")
        || name.starts_with("Messages")
        || name.starts_with("Photos")
        || name.starts_with("Music")
        || name.starts_with("iCloud")
        || name.starts_with("CloudKit")
}

fn get_last_modified(path: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dt: chrono::DateTime<chrono::Utc> = modified.into();
    Some(dt.format("%Y-%m-%d").to_string())
}
