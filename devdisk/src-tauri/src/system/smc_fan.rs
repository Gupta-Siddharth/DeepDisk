/// Apple Silicon fan control — minimal self-contained SMC client.
///
/// The `smc` crate's fan helpers use Intel-only keys ("FS! " bitmask), which
/// don't exist on Apple Silicon. AS fans use per-fan keys instead:
///   F{i}Md (ui8)  — 0 = macOS-managed (auto), 1 = forced
///   F{i}Tg (flt)  — target RPM when forced
///   F{i}Ac / F{i}Mn / F{i}Mx (flt) — actual / min / max RPM (read, sudoless)
///   FNum   (ui8)  — fan count
///
/// READS are unprivileged. WRITES require root — performed by re-running this
/// app's own binary (`devdisk fan-set …`) through the native macOS
/// administrator-password prompt (osascript "with administrator privileges").
///
/// SAFETY: only Auto / ≥60% / Max are exposed. Forcing a fan FASTER is always
/// thermally safe (worst case: noise). Forcing it slower is never offered.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::os::raw::c_void;

// ── IOKit FFI (layout mirrors AppleSMC's expected 80-byte struct) ─────────────

type KernReturn = i32;
type MachPort = *mut c_void;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const u8) -> *mut c_void;
    fn IOServiceGetMatchingService(master: MachPort, matching: *const c_void) -> MachPort;
    fn IOObjectRelease(object: MachPort) -> KernReturn;
    fn IOServiceOpen(service: MachPort, task: MachPort, conn_type: u32, conn: *mut MachPort) -> KernReturn;
    fn IOServiceClose(conn: MachPort) -> KernReturn;
    fn IOConnectCallStructMethod(
        conn: MachPort,
        selector: u32,
        input: *const c_void,
        input_cnt: usize,
        output: *mut c_void,
        output_cnt: *mut usize,
    ) -> KernReturn;
}
extern "C" {
    fn mach_task_self() -> MachPort;
}

const KERNEL_INDEX_SMC: u32 = 2;
const SMC_CMD_READ_KEY: u8 = 5;
const SMC_CMD_WRITE_KEY: u8 = 6;
const SMC_CMD_READ_KEYINFO: u8 = 9;

#[derive(Default, Copy, Clone)]
#[repr(C)]
struct SMCVersion {
    major: u8, minor: u8, build: u8, reserved: u8, release: u16,
}

#[derive(Default, Copy, Clone)]
#[repr(C)]
struct SMCPLimitData {
    version: u16, length: u16, cpu_plimit: u32, gpu_plimit: u32, mem_plimit: u32,
}

#[derive(Default, Copy, Clone)]
#[repr(C)]
struct SMCKeyInfoData {
    data_size: u32, data_type: u32, data_attributes: u8,
}

#[derive(Default, Copy, Clone)]
#[repr(C)]
struct SMCParam {
    key: u32,
    vers: SMCVersion,
    p_limit_data: SMCPLimitData,
    key_info: SMCKeyInfoData,
    result: u8,
    status: u8,
    selector: u8,
    data32: u32,
    bytes: [u8; 32],
}

fn fourcc(key: &str) -> u32 {
    let b = key.as_bytes();
    assert!(b.len() == 4, "SMC keys are 4 chars");
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

struct Smc(MachPort);

impl Smc {
    fn open() -> Result<Self> {
        unsafe {
            let service = IOServiceGetMatchingService(
                std::ptr::null_mut(),
                IOServiceMatching(b"AppleSMC\0".as_ptr()),
            );
            if service.is_null() {
                bail!("AppleSMC service not found");
            }
            let mut conn: MachPort = std::ptr::null_mut();
            let kr = IOServiceOpen(service, mach_task_self(), 0, &mut conn);
            IOObjectRelease(service);
            if kr != 0 {
                bail!("IOServiceOpen failed: {kr:#x}");
            }
            Ok(Smc(conn))
        }
    }

    fn call(&self, input: &SMCParam) -> Result<SMCParam> {
        let mut output = SMCParam::default();
        let mut out_size = std::mem::size_of::<SMCParam>();
        let kr = unsafe {
            IOConnectCallStructMethod(
                self.0,
                KERNEL_INDEX_SMC,
                input as *const _ as *const c_void,
                std::mem::size_of::<SMCParam>(),
                &mut output as *mut _ as *mut c_void,
                &mut out_size,
            )
        };
        if kr != 0 {
            // 0xE00002C1 = kIOReturnNotPrivileged
            if kr as u32 == 0xE000_02C1 {
                bail!("not privileged — SMC writes require administrator access");
            }
            bail!("SMC call failed: kr={kr:#x}");
        }
        if output.result == 132 {
            bail!("SMC key not found");
        }
        if output.result != 0 {
            bail!("SMC error result={}", output.result);
        }
        Ok(output)
    }

    fn key_info(&self, key: u32) -> Result<SMCKeyInfoData> {
        let mut input = SMCParam { key, selector: SMC_CMD_READ_KEYINFO, ..Default::default() };
        input.data32 = 0;
        Ok(self.call(&input)?.key_info)
    }

    fn read_f32(&self, key: &str) -> Result<f32> {
        let key = fourcc(key);
        let info = self.key_info(key)?;
        let input = SMCParam {
            key,
            key_info: SMCKeyInfoData { data_size: info.data_size, ..Default::default() },
            selector: SMC_CMD_READ_KEY,
            ..Default::default()
        };
        let out = self.call(&input)?;
        Ok(f32::from_le_bytes([out.bytes[0], out.bytes[1], out.bytes[2], out.bytes[3]]))
    }

    fn read_u8(&self, key: &str) -> Result<u8> {
        let key = fourcc(key);
        let info = self.key_info(key)?;
        let input = SMCParam {
            key,
            key_info: SMCKeyInfoData { data_size: info.data_size, ..Default::default() },
            selector: SMC_CMD_READ_KEY,
            ..Default::default()
        };
        Ok(self.call(&input)?.bytes[0])
    }

    fn write_f32(&self, key: &str, value: f32) -> Result<()> {
        let key = fourcc(key);
        let info = self.key_info(key)?;
        let mut bytes = [0u8; 32];
        bytes[..4].copy_from_slice(&value.to_le_bytes());
        let input = SMCParam {
            key,
            key_info: SMCKeyInfoData { data_size: info.data_size, ..Default::default() },
            selector: SMC_CMD_WRITE_KEY,
            bytes,
            ..Default::default()
        };
        self.call(&input).map(|_| ())
    }

    fn write_u8(&self, key: &str, value: u8) -> Result<()> {
        let key = fourcc(key);
        let info = self.key_info(key)?;
        let mut bytes = [0u8; 32];
        bytes[0] = value;
        let input = SMCParam {
            key,
            key_info: SMCKeyInfoData { data_size: info.data_size, ..Default::default() },
            selector: SMC_CMD_WRITE_KEY,
            bytes,
            ..Default::default()
        };
        self.call(&input).map(|_| ())
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        unsafe { IOServiceClose(self.0) };
    }
}

// ── Public API ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct FanState {
    pub count: u64,
    pub actual_rpm: f64,
    pub min_rpm: f64,
    pub max_rpm: f64,
    /// true when F0Md == 1 (forced target), false = macOS-managed
    pub forced: bool,
    /// 0–100, position of actual RPM between min and max
    pub load_percent: f64,
}

/// Sudoless read of full fan state (count, rpm, min/max, mode).
pub fn read_fan_state() -> Result<FanState> {
    let smc = Smc::open()?;
    let count = smc.read_u8("FNum")? as u64;
    if count == 0 {
        bail!("no fans");
    }
    let actual = smc.read_f32("F0Ac")? as f64;
    let min = smc.read_f32("F0Mn")? as f64;
    let max = smc.read_f32("F0Mx")? as f64;
    let forced = smc.read_u8("F0Md").map(|m| m != 0).unwrap_or(false);
    let load = if max > min {
        (((actual - min) / (max - min)) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    Ok(FanState {
        count,
        actual_rpm: actual,
        min_rpm: min,
        max_rpm: max,
        forced,
        load_percent: load,
    })
}

/// Root-only: apply a fan mode to ALL fans.
/// `percent` None = auto (macOS managed); Some(p) = force p% between min..max.
/// Refuses anything below 60% — forcing fans SLOWER is never safe.
pub fn apply_fan_mode(percent: Option<f64>) -> Result<String> {
    let smc = Smc::open()?;
    let count = smc.read_u8("FNum")? as u64;
    if count == 0 {
        bail!("no fans present");
    }

    match percent {
        None => {
            for i in 0..count {
                smc.write_u8(&format!("F{i}Md"), 0)
                    .with_context(|| format!("restore auto on fan {i}"))?;
            }
            Ok(format!("auto restored on {count} fan(s)"))
        }
        Some(p) => {
            if !(60.0..=100.0).contains(&p) {
                bail!("refusing to force fans below 60% — that could overheat the machine");
            }
            let mut msgs = Vec::new();
            for i in 0..count {
                let min = smc.read_f32(&format!("F{i}Mn"))? as f64;
                let max = smc.read_f32(&format!("F{i}Mx"))? as f64;
                let target = min + (max - min) * (p / 100.0);
                smc.write_u8(&format!("F{i}Md"), 1)
                    .with_context(|| format!("force mode on fan {i}"))?;
                smc.write_f32(&format!("F{i}Tg"), target as f32)
                    .with_context(|| format!("set target on fan {i}"))?;
                msgs.push(format!("fan {i} → {:.0} RPM", target));
            }
            Ok(msgs.join(", "))
        }
    }
}

/// Marker so we can restore Auto if the app exits while fans are forced.
pub fn forced_marker_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|h| h.join(".devdisk/fan-forced"))
}

/// Unprivileged side: request a fan mode change by re-running our own binary
/// as root through the native macOS administrator-password prompt.
/// mode: "auto" | "cool" (60%) | "max" (100%).
pub fn request_fan_mode(mode: &str) -> Result<String> {
    let arg = match mode {
        "auto" => "auto".to_string(),
        "cool" => "60".to_string(),
        "max" => "100".to_string(),
        other => bail!("unknown fan mode: {other}"),
    };

    let exe = std::env::current_exe().context("cannot locate own binary")?;
    let exe_str = exe.to_string_lossy().replace('"', "\\\"");

    let script = format!(
        "do shell script \"\\\"{exe_str}\\\" fan-set {arg}\" with administrator privileges with prompt \"DevDisk needs administrator access to change the fan speed. Auto mode will be restored when you switch back or quit.\""
    );

    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .context("osascript failed to run")?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("-128") {
            bail!("Authorization cancelled");
        }
        bail!("fan-set failed: {}", err.trim());
    }

    // Track forced state for auto-restore on exit
    if let Some(marker) = forced_marker_path() {
        if mode == "auto" {
            let _ = std::fs::remove_file(&marker);
        } else {
            if let Some(dir) = marker.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&marker, mode);
        }
    }

    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Best-effort Auto restore (app exit / startup leftover-marker cleanup).
/// Prompts for admin if needed; failures are swallowed — worst case the fan
/// keeps spinning faster than necessary, which is thermally safe.
pub fn restore_auto_if_forced() {
    let Some(marker) = forced_marker_path() else { return };
    if !marker.exists() {
        return;
    }
    let _ = request_fan_mode("auto");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Functional: full sudoless fan state on this Mac mini.
    #[test]
    fn fan_state_reads() {
        let st = read_fan_state().expect("fan state read failed");
        assert!(st.count >= 1);
        assert!(st.actual_rpm > 0.0 && st.actual_rpm < 10_000.0);
        assert!(st.max_rpm > st.min_rpm, "max must exceed min");
        assert!((0.0..=100.0).contains(&st.load_percent));
    }

    /// Safety: sub-60% force must be refused even before touching SMC mode.
    #[test]
    fn refuses_slow_force() {
        let err = apply_fan_mode(Some(30.0));
        assert!(err.is_err(), "must refuse forcing fans below 60%");
    }

    /// Safety: unprivileged writes must FAIL (we're not root in tests) —
    /// proves reads don't accidentally have write side-effects.
    #[test]
    fn unprivileged_write_fails() {
        let smc = Smc::open().expect("open");
        let cur = smc.read_u8("F0Md").unwrap_or(0);
        let res = smc.write_u8("F0Md", cur); // write same value — harmless if it lands
        assert!(res.is_err(), "SMC write should require privileges");
    }
}
