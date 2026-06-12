// DevDisk — AI cleanup layer over mole
// Tauri 2.x lib entry point

pub mod actions;
pub mod ai;
pub mod commands;
pub mod inventory;
pub mod mole;
pub mod settings;
pub mod setup;
pub mod system;
pub mod types;

/// Build the menu-bar (tray) item — requirement §1 "Menu bar":
/// keep an eye on the system, quick cleanup link, quick memory optimize.
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::TrayIconBuilder;
    use tauri::Manager;

    let open_i = MenuItemBuilder::with_id("open", "Open DevDisk").build(app)?;
    let purge_i = MenuItemBuilder::with_id("purge", "Purge Inactive Memory").build(app)?;
    let trash_i = MenuItemBuilder::with_id("trash", "Empty Trash").build(app)?;
    let quit_i = MenuItemBuilder::with_id("quit", "Quit DevDisk").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&open_i)
        .separator()
        .item(&purge_i)
        .item(&trash_i)
        .separator()
        .item(&quit_i)
        .build()?;

    let disk_title = || -> String {
        std::process::Command::new("df")
            .args(["-k", "/"])
            .output()
            .ok()
            .and_then(|o| {
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                let free_kb: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
                Some(format!("{:.1} GB", free_kb as f64 / 1e6))
            })
            .unwrap_or_default()
    };

    let tray = TrayIconBuilder::with_id("devdisk-tray")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .icon_as_template(true)
        .menu(&menu)
        .tooltip("DevDisk — disk free")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "purge" => {
                std::thread::spawn(|| {
                    let ok = system::purge_memory().is_ok();
                    let _ = system::notify(
                        "DevDisk",
                        if ok { "Inactive memory purged" } else { "Purge failed" },
                    );
                });
            }
            "trash" => {
                std::thread::spawn(|| match system::empty_trash() {
                    Ok(_) => { let _ = system::notify("DevDisk", "Trash emptied"); }
                    Err(e) => { let _ = system::notify("DevDisk", &format!("Empty Trash failed: {e}")); }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    // macOS: show free disk space as the tray title, refreshed every 60 s
    let _ = tray.set_title(Some(disk_title()));
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        let _ = tray.set_title(Some(disk_title()));
    });

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Resolve + cache the mo binary path before the Tauri event loop starts
    mole::init_mo_path(setup::resolve_mo_path());

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Err(e) = setup_tray(app) {
                eprintln!("[DevDisk] Tray setup failed: {e}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan,
            commands::categorize,
            commands::plan_uninstall,
            commands::execute,
            commands::read_restore_log,
            // new feature commands
            commands::scan_system,
            commands::scan_user,
            commands::scan_large_files,
            commands::scan_duplicates,
            commands::get_disk_tree,
            commands::get_system_stats,
            commands::get_running_apps,
            commands::purge_memory,
            commands::open_in_finder,
            commands::quick_look,
            commands::notify,
            // settings + health + maintenance
            commands::get_settings,
            commands::save_settings,
            commands::empty_trash,
            commands::get_health,
            commands::check_codex,
            commands::test_ai_connection,
            commands::list_codex_models,
            commands::get_full_status,
            commands::run_maintenance,
            commands::list_tool_caches,
            commands::flush_tool_cache,
            commands::authorize_sensors,
            commands::install_macmon,
            commands::get_fan_state,
            commands::set_fan_mode,
            commands::optimize_preview,
            commands::optimize_run,
            // setup
            commands::check_setup,
            commands::install_mole,
        ])
        .build(tauri::generate_context!())
        .expect("error while building DevDisk")
        .run(|_app, event| {
            // Auto-restore fan to macOS-managed mode when the app exits
            // while a forced speed is active (mole-style "Auto restore").
            if let tauri::RunEvent::Exit = event {
                system::smc_fan::restore_auto_if_forced();
            }
        });
}
