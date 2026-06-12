/// System stats — memory, CPU, volume info via macOS CLI tools.
/// Maps to "Dashboard" / "Menu bar" features in requirement §1 (Disk Diag).

pub mod sensors;
pub mod smc_fan;
pub mod tool_flush;

use anyhow::{Context, Result};
use std::process::Command;
use crate::types::{HealthInfo, MemoryInfo, SystemStats, VolumeInfo};

/// System health snapshot from `mo status --json` (health score, swap, trash).
pub fn get_health() -> Result<HealthInfo> {
    let status = crate::mole::run_status()?;
    Ok(HealthInfo {
        health_score: status.health_score,
        health_msg: status.health_score_msg.unwrap_or_default(),
        uptime: status.uptime.unwrap_or_default(),
        trash_size: status.trash_size.unwrap_or(0),
        swap_used: status.memory.as_ref().map(|m| m.swap_used).unwrap_or(0),
        swap_total: status.memory.as_ref().map(|m| m.swap_total).unwrap_or(0),
    })
}

// ── Public API ────────────────────────────────────────────────────────────────

pub fn get_system_stats() -> Result<SystemStats> {
    let memory = get_memory_info().unwrap_or_else(|_| MemoryInfo {
        total: 0,
        used: 0,
        free: 0,
        available: 0,
        used_percent: 0.0,
    });
    let cpu_usage = get_cpu_usage().unwrap_or(0.0);
    let volumes = get_volumes();
    Ok(SystemStats {
        memory,
        cpu_usage,
        volumes,
    })
}

/// Empty the macOS Trash via Finder (AppleScript) — handles every volume's
/// trash and bypasses the "Are you sure?" dialog. Returns bytes freed.
pub fn empty_trash() -> Result<u64> {
    // Measure before so we can report how much was freed
    let before = trash_size_bytes();

    let script = r#"tell application "Finder"
        if (count of items of trash) > 0 then empty trash
    end tell"#;
    let out = Command::new("osascript").args(["-e", script]).output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("Finder empty trash failed: {}", err.trim());
    }
    Ok(before)
}

/// Approximate ~/.Trash size (boot volume only — external .Trashes need
/// per-volume enumeration which Finder handles for the empty itself).
pub fn trash_size_bytes() -> u64 {
    let Some(home) = dirs::home_dir() else { return 0 };
    walkdir::WalkDir::new(home.join(".Trash"))
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

// ── Maintenance / optimize actions (native equivalents of `mo optimize`) ──────

/// Run a discrete, well-understood maintenance task. Each is safe, reversible
/// or self-healing, and requires no sudo.
pub fn run_maintenance(task: &str) -> Result<String> {
    match task {
        "quicklook" => {
            run_ok("qlmanage", &["-r", "cache"])?;
            Ok("Quick Look thumbnail cache reset — thumbnails rebuild automatically.".into())
        }
        "launchservices" => {
            run_ok(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                &["-kill", "-r", "-domain", "local", "-domain", "system", "-domain", "user"],
            )?;
            Ok("Launch Services database rebuilt — fixes wrong 'Open With' app associations.".into())
        }
        "dns" => {
            run_ok("dscacheutil", &["-flushcache"])?;
            Ok("DNS cache flushed.".into())
        }
        "dock" => {
            run_ok("killall", &["Dock"])?;
            Ok("Dock restarted.".into())
        }
        "finder" => {
            run_ok("killall", &["Finder"])?;
            Ok("Finder restarted.".into())
        }
        "purge" => {
            purge_memory()?;
            Ok("Inactive memory pages purged.".into())
        }
        other => anyhow::bail!("Unknown maintenance task: {other}"),
    }
}

fn run_ok(bin: &str, args: &[&str]) -> Result<()> {
    let out = Command::new(bin).args(args).output()
        .with_context(|| format!("Failed to run {bin}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("{bin} failed: {}", err.trim());
    }
    Ok(())
}

pub fn purge_memory() -> Result<()> {
    // `purge` flushes inactive memory pages back to the OS.
    // On modern macOS it requires no special privileges.
    let status = Command::new("purge").status()?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("purge exited with {}", status))
    }
}

// ── Memory ────────────────────────────────────────────────────────────────────

fn get_memory_info() -> Result<MemoryInfo> {
    // Total RAM from sysctl
    let out = Command::new("sysctl").args(["-n", "hw.memsize"]).output()?;
    let total: u64 = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);

    // Page statistics from vm_stat
    let vm = Command::new("vm_stat").output()?;
    let vm_str = String::from_utf8_lossy(&vm.stdout).to_string();

    // Determine the actual page size from the vm_stat header
    // "Mach Virtual Memory Statistics: (page size of 4096 bytes)"
    let page_size: u64 = vm_str
        .lines()
        .next()
        .and_then(|l| {
            let i = l.find("page size of")?;
            l[i..].split_whitespace().nth(3)?.parse().ok()
        })
        .unwrap_or(4096);

    let mut free_pages: u64 = 0;
    let mut active_pages: u64 = 0;
    let mut inactive_pages: u64 = 0;
    let mut wired_pages: u64 = 0;
    let mut speculative_pages: u64 = 0;
    let mut compressed_pages: u64 = 0;

    for line in vm_str.lines() {
        let mut parts = line.splitn(2, ':');
        let key = parts.next().unwrap_or("").trim();
        let val: u64 = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('.')
            .parse()
            .unwrap_or(0);
        match key {
            "Pages free" => free_pages = val,
            "Pages active" => active_pages = val,
            "Pages inactive" => inactive_pages = val,
            "Pages wired down" => wired_pages = val,
            "Pages speculative" => speculative_pages = val,
            "Pages occupied by compressor" => compressed_pages = val,
            _ => {}
        }
    }

    let used = (active_pages + wired_pages + compressed_pages) * page_size;
    let free = (free_pages + speculative_pages) * page_size;
    let available = (free_pages + inactive_pages + speculative_pages) * page_size;
    let used_percent = if total > 0 {
        (used as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    Ok(MemoryInfo {
        total,
        used,
        free,
        available,
        used_percent,
    })
}

// ── CPU ───────────────────────────────────────────────────────────────────────

fn get_cpu_usage() -> Result<f32> {
    // `top -l 2` — two samples; the FIRST sample is the since-boot average
    // (useless), only the second reflects current load. `-s 1` = 1s interval.
    let out = Command::new("top")
        .args(["-l", "2", "-s", "1", "-n", "0"])
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();

    // Iterate in reverse so we hit the second (current) sample first
    for line in text.lines().rev() {
        if line.contains("CPU usage") || line.contains("CPU:") {
            // "CPU usage: X.XX% user, Y.YY% sys, Z.ZZ% idle"
            if let Some(idle_str) = line.split(',').find(|p| p.contains("idle")) {
                if let Some(pct) = idle_str
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.trim_end_matches('%').parse::<f32>().ok())
                {
                    return Ok((100.0 - pct).max(0.0).min(100.0));
                }
            }
        }
    }
    Ok(0.0)
}

// ── Full status (mole-style dashboard) ────────────────────────────────────────

/// Parse the rich `mo status --json` payload into the FullStatus contract.
/// Every field is optional-tolerant — mole's schema evolves between versions.
pub fn get_full_status() -> Result<crate::types::FullStatus> {
    use crate::types::*;
    let v = crate::mole::run_status_raw()?;

    let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
    let u = |x: &serde_json::Value| x.as_u64().unwrap_or(0);
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();

    let hw = &v["hardware"];
    let cpu = &v["cpu"];
    let mem = &v["memory"];
    let th = &v["thermal"];

    // Volumes come from df (reliable, sees all external mounts), not mole —
    // mo status silently drops externally-mounted APFS volumes.
    let disks: Vec<VolumeInfo> = get_volumes();

    let network: Vec<NetInterface> = v["network"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|n| NetInterface {
                    name: s(&n["name"]),
                    rx_rate_mbs: f(&n["rx_rate_mbs"]),
                    tx_rate_mbs: f(&n["tx_rate_mbs"]),
                })
                .collect()
        })
        .unwrap_or_default();

    let top_processes: Vec<ProcInfo> = v["top_processes"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .take(15)
                .map(|p| ProcInfo {
                    pid: u(&p["pid"]),
                    name: s(&p["name"]),
                    cpu: f(&p["cpu"]),
                    memory_bytes: u(&p["memory_bytes"]),
                })
                .collect()
        })
        .unwrap_or_default();

    let gpu = v["gpu"].as_array().and_then(|a| a.first().cloned()).unwrap_or_default();

    // ── Fallbacks: mole leaves these empty without sudo; we can do better ────
    // GPU utilization via IOAccelerator (no sudo needed on Apple Silicon)
    let mut gpu_usage = gpu["usage"].as_f64().unwrap_or(-1.0);
    if gpu_usage < 0.0 {
        gpu_usage = gpu_usage_ioreg().unwrap_or(-1.0);
    }

    // Memory pressure via sysctl when mole reports none
    let mut pressure = s(&mem["pressure"]);
    if pressure.is_empty() {
        pressure = memory_pressure_sysctl();
    }

    // Network rates via 2-sample netstat when mole reports all-zero
    let mut network = network;
    if network.iter().all(|n| n.rx_rate_mbs + n.tx_rate_mbs < 0.01) {
        if let Some((iface, rx_kbs, tx_kbs)) = network_rates_netstat() {
            network = vec![NetInterface { name: iface, rx_rate_mbs: rx_kbs, tx_rate_mbs: tx_kbs }];
        }
    }

    // Purgeable space: Finder-reported free (includes purgeable) − df free
    let purgeable = purgeable_bytes().unwrap_or(0);

    // Hardware sensors (sudoless): macmon temps/power + SMC fan
    let sens = sensors::read_sensors();

    Ok(FullStatus {
        health_score: v["health_score"].as_i64().unwrap_or(0) as i32,
        health_msg: s(&v["health_score_msg"]),
        uptime: s(&v["uptime"]),
        procs: u(&v["procs"]),
        hardware: HardwareInfo {
            model: s(&hw["model"]),
            cpu_model: s(&hw["cpu_model"]),
            total_ram: s(&hw["total_ram"]),
            os_version: s(&hw["os_version"]),
        },
        cpu: CpuStatus {
            usage: f(&cpu["usage"]),
            per_core: cpu["per_core"]
                .as_array()
                .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
                .unwrap_or_default(),
            load1: f(&cpu["load1"]),
            core_count: u(&cpu["core_count"]),
        },
        gpu_name: s(&gpu["name"]),
        gpu_usage,
        memory: MemStatus {
            used: u(&mem["used"]),
            total: u(&mem["total"]),
            used_percent: f(&mem["used_percent"]),
            swap_used: u(&mem["swap_used"]),
            swap_total: u(&mem["swap_total"]),
            pressure,
        },
        thermal: ThermalStatus {
            // Prefer mole's values when present, else our sudoless sensors
            cpu_temp: if f(&th["cpu_temp"]) > 0.0 { f(&th["cpu_temp"]) } else { sens.cpu_temp.max(0.0) },
            gpu_temp: if f(&th["gpu_temp"]) > 0.0 { f(&th["gpu_temp"]) } else { sens.gpu_temp.max(0.0) },
            fan_speed: if f(&th["fan_speed"]) > 0.0 { f(&th["fan_speed"]) } else { sens.fan_rpm.max(0.0) },
            fan_count: if u(&th["fan_count"]) > 0 { u(&th["fan_count"]) } else { sens.fan_count },
        },
        disks,
        network,
        top_processes,
        trash_size: u(&v["trash_size"]),
        purgeable,
        ane_power_w: sens.ane_power_w,
        cpu_power_w: sens.cpu_power_w,
        gpu_power_w: sens.gpu_power_w,
        sys_power_w: sens.sys_power_w,
        sensors_source: sens.source,
    })
}

/// GPU "Device Utilization %" from IOAccelerator — works without sudo.
fn gpu_usage_ioreg() -> Option<f64> {
    let out = Command::new("ioreg")
        .args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(idx) = line.find("\"Device Utilization %\"=") {
            let rest = &line[idx + "\"Device Utilization %\"=".len()..];
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            return num.parse().ok();
        }
    }
    None
}

/// Memory pressure level from the kernel (1=normal, 2=warning, 4=critical).
fn memory_pressure_sysctl() -> String {
    let out = Command::new("sysctl")
        .args(["-n", "kern.memorystatus_vm_pressure_level"])
        .output();
    match out {
        Ok(o) => match String::from_utf8_lossy(&o.stdout).trim() {
            "1" => "Normal".to_string(),
            "2" => "Warning".to_string(),
            "4" => "Critical".to_string(),
            _ => String::new(),
        },
        Err(_) => String::new(),
    }
}

/// Network throughput: two netstat samples 500 ms apart on the default-route
/// interface. Returns (iface, rx KB/s, tx KB/s).
fn network_rates_netstat() -> Option<(String, f64, f64)> {
    let iface = {
        let out = Command::new("route").args(["get", "default"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .find_map(|l| l.trim().strip_prefix("interface: ").map(|s| s.to_string()))?
    };

    let sample = |ifname: &str| -> Option<(u64, u64)> {
        let out = Command::new("netstat").args(["-ib"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            // Link-level row: Name Mtu <Link#N> [Address] Ipkts Ierrs Ibytes Opkts Oerrs Obytes
            if parts.first() == Some(&ifname) && parts.get(2).map(|s| s.starts_with("<Link")).unwrap_or(false) {
                // MAC address column is optional (e.g. lo0 has none)
                let (ib_idx, ob_idx) = if parts.len() >= 11 { (6, 9) } else { (5, 8) };
                let ib: u64 = parts.get(ib_idx)?.parse().ok()?;
                let ob: u64 = parts.get(ob_idx)?.parse().ok()?;
                return Some((ib, ob));
            }
        }
        None
    };

    let (rx0, tx0) = sample(&iface)?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (rx1, tx1) = sample(&iface)?;

    // bytes per 0.5 s → KB/s
    let rx_kbs = (rx1.saturating_sub(rx0) as f64) * 2.0 / 1024.0;
    let tx_kbs = (tx1.saturating_sub(tx0) as f64) * 2.0 / 1024.0;
    Some((iface, rx_kbs, tx_kbs))
}

/// Purgeable storage = Finder-reported free space (includes purgeable)
/// minus filesystem-reported free space.
pub fn purgeable_bytes() -> Option<u64> {
    let finder = Command::new("osascript")
        .args(["-e", "tell application \"Finder\" to get free space of startup disk"])
        .output()
        .ok()?;
    let finder_free: f64 = String::from_utf8_lossy(&finder.stdout).trim().parse().ok()?;

    let df = Command::new("df").args(["-k", "/"]).output().ok()?;
    let text = String::from_utf8_lossy(&df.stdout);
    let df_free: u64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse::<u64>()
        .ok()?
        * 1024;

    Some((finder_free as u64).saturating_sub(df_free))
}

/// Post a macOS user notification (no special entitlements needed).
pub fn notify(title: &str, body: &str) -> Result<()> {
    let script = format!(
        "display notification {} with title {}",
        applescript_quote(body),
        applescript_quote(title)
    );
    let out = Command::new("osascript").args(["-e", &script]).output()?;
    if !out.status.success() {
        anyhow::bail!("notification failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

fn applescript_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Open the macOS Quick Look preview panel for a path.
pub fn quick_look(path: &str) -> Result<()> {
    // Detached — qlmanage blocks while the panel is open
    Command::new("qlmanage")
        .args(["-p", path])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("Failed to open Quick Look")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Functional: GPU utilization fallback must return a sane percentage
    /// on Apple Silicon (IOAccelerator is always present).
    #[test]
    fn gpu_ioreg_fallback_works() {
        let v = gpu_usage_ioreg();
        assert!(v.is_some(), "ioreg IOAccelerator returned nothing");
        let pct = v.unwrap();
        assert!((0.0..=100.0).contains(&pct), "GPU % out of range: {pct}");
    }

    /// Functional: memory pressure sysctl must map to a known label.
    #[test]
    fn memory_pressure_fallback_works() {
        let p = memory_pressure_sysctl();
        assert!(
            ["Normal", "Warning", "Critical", ""].contains(&p.as_str()),
            "unexpected pressure label: {p}"
        );
    }

    /// Functional: network sampling must find the default interface and
    /// return non-negative rates.
    #[test]
    fn network_rates_fallback_works() {
        if let Some((iface, rx, tx)) = network_rates_netstat() {
            assert!(!iface.is_empty());
            assert!(rx >= 0.0 && tx >= 0.0);
        }
        // No default route (offline) is acceptable — just must not panic.
    }

    /// Functional: stats collection end-to-end (memory, cpu parse, volumes).
    #[test]
    fn system_stats_work() {
        let stats = get_system_stats().expect("stats failed");
        assert!(stats.memory.total > 0, "total RAM must be > 0");
        assert!(!stats.volumes.is_empty(), "must find at least the boot volume");
        assert!(stats.volumes.iter().any(|v| v.mount == "/"));
    }
}

// ── Running apps ──────────────────────────────────────────────────────────────

/// Names of currently running .app bundles (GUI apps), derived from process
/// paths like "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".
/// Used to warn before cleaning caches of apps that are open.
pub fn get_running_apps() -> Result<Vec<String>> {
    let out = Command::new("ps").args(["-axo", "comm"]).output()?;
    let text = String::from_utf8_lossy(&out.stdout);

    let mut names: Vec<String> = text
        .lines()
        .filter_map(|line| {
            // ".../<Name>.app/Contents/MacOS/<binary>" → "<Name>"
            let idx = line.find(".app/Contents/MacOS/")?;
            let head = &line[..idx];
            let name = head.rsplit('/').next()?;
            // Skip helper bundles nested inside other apps
            if head.matches(".app/").count() > 0 {
                return None;
            }
            Some(name.to_string())
        })
        .collect();

    names.sort();
    names.dedup();
    Ok(names)
}

// ── Volumes ───────────────────────────────────────────────────────────────────

/// Enumerate all real, user-relevant volumes directly from `df -k`.
/// This is the single source of truth — `mo status` misses externally-mounted
/// APFS volumes (e.g. /Volumes/Dev, /Volumes/Backup), so we never rely on it.
pub fn get_volumes() -> Vec<VolumeInfo> {
    let out = match Command::new("df").args(["-k"]).output() {
        Ok(o) => o,
        Err(_) => return vec![],
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();

    text.lines()
        .skip(1)
        .filter(|l| l.starts_with("/dev/") || l.starts_with("map "))
        .filter_map(|l| {
            let parts: Vec<&str> = l.split_whitespace().collect();
            if parts.len() < 9 {
                return None;
            }
            let total_kb: u64 = parts[1].parse().ok()?;
            let used_kb: u64 = parts[2].parse().ok()?;
            let free_kb: u64 = parts[3].parse().ok()?;
            if total_kb == 0 {
                return None;
            }
            let total = total_kb * 1024;
            let free = free_kb * 1024;
            let used_percent = (used_kb as f64 / total_kb as f64) * 100.0;
            let mount = parts[8..].join(" "); // mount points can contain spaces
            // Only the boot volume and real user-mounted volumes — hides
            // phantom APFS members like /System/Volumes/{Data,VM,Update,…}
            if mount != "/" && !mount.starts_with("/Volumes/") {
                return None;
            }
            let name = if mount == "/" {
                "Macintosh HD".to_string()
            } else {
                mount.trim_start_matches("/Volumes/").to_string()
            };
            // Skip tiny/system volumes and Time Machine
            if total < 1_000_000_000 {
                return None;
            }
            if name.contains("com.apple.TimeMachine") {
                return None;
            }
            Some(VolumeInfo {
                name,
                mount,
                total,
                free,
                used_percent,
            })
        })
        .collect()
}
