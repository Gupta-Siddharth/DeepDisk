// Prevents console window on Windows in release — do not remove
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // CLI mode: `cargo run -- scan [--json]`
    // Resolve mo path before ANY mole operations.
    if args.get(1).map(|s| s.as_str()) == Some("scan") {
        devdisk_lib::mole::init_mo_path(devdisk_lib::setup::resolve_mo_path());
        run_cli_scan();
        return;
    }

    // Privileged helper mode: `devdisk fan-set <auto|percent>` — invoked by
    // the GUI through the macOS administrator prompt (runs as root).
    if args.get(1).map(|s| s.as_str()) == Some("fan-set") {
        let mode = args.get(2).map(|s| s.as_str()).unwrap_or("auto");
        let percent = if mode == "auto" {
            None
        } else {
            match mode.parse::<f64>() {
                Ok(p) => Some(p),
                Err(_) => {
                    eprintln!("usage: devdisk fan-set <auto|60..100>");
                    std::process::exit(2);
                }
            }
        };
        match devdisk_lib::system::smc_fan::apply_fan_mode(percent) {
            Ok(msg) => {
                println!("{msg}");
                return;
            }
            Err(e) => {
                eprintln!("fan-set error: {e}");
                std::process::exit(1);
            }
        }
    }

    // Default: launch the Tauri GUI (lib::run() also calls init_mo_path)
    devdisk_lib::run();
}

fn run_cli_scan() {
    use devdisk_lib::inventory;

    eprintln!("DevDisk — scanning disk via mole...");

    match inventory::build_inventory() {
        Ok(inv) => {
            match serde_json::to_string_pretty(&inv) {
                Ok(json) => println!("{json}"),
                Err(e) => {
                    eprintln!("Serialisation error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Err(e) => {
            eprintln!("Scan failed: {e}");
            std::process::exit(1);
        }
    }
}
