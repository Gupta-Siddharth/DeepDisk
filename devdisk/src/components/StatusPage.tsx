/// Status — mole-style live system dashboard.
/// Health · CPU (per-core) · GPU · Memory · Thermal · Disk · Network · Fan
/// + top-processes table. Sourced from `mo status --json`, refreshed every 10 s.

import { useState, useEffect, useRef } from "react";
import { api } from "../lib/api";
import type { FanState, FullStatus } from "../lib/types";
import { fmt } from "../lib/format";

type FanMode = "auto" | "cool" | "max";

/** mole-style fan control strip: live RPM + Load% + Auto/Cool/Max. */
function FanControl({ onToastMsg }: { onToastMsg: (m: string) => void }) {
  const [fan, setFan] = useState<FanState | null>(null);
  const [mode, setMode] = useState<FanMode>("auto");
  const [busy, setBusy] = useState(false);
  const [unavailable, setUnavailable] = useState(false);

  async function refresh() {
    try {
      const f = await api.getFanState();
      setFan(f);
      // Infer mode from hardware truth, not just our last click
      setMode(!f.forced ? "auto" : f.load_percent >= 90 ? "max" : "cool");
    } catch { setUnavailable(true); }
  }

  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 5_000);
    return () => clearInterval(t);
  }, []);

  async function applyMode(m: FanMode) {
    if (busy || m === mode) return;
    setBusy(true);
    try {
      const msg = await api.setFanMode(m);
      setMode(m);
      onToastMsg(`✓ Fan: ${m === "auto" ? "macOS-managed" : msg}`);
      // RPM ramps over a few seconds — refresh twice
      setTimeout(refresh, 2_000);
      setTimeout(refresh, 6_000);
    } catch (e) {
      const s = String(e);
      onToastMsg(s.includes("cancelled") ? "Fan change cancelled" : `✗ ${s}`);
    } finally { setBusy(false); }
  }

  if (unavailable || !fan) return null;

  return (
    <div className="fan-strip">
      <div className="fan-strip-head">
        <span className="status-card-title">🌀 FAN</span>
        <span className="status-card-badge">Load {fan.load_percent.toFixed(0)}%</span>
      </div>
      <div className="fan-strip-main">
        <div className="fan-rpm">
          {fan.actual_rpm.toLocaleString(undefined, { maximumFractionDigits: 0 })}
          <span className="status-unit"> RPM</span>
        </div>
        <div className="fan-modes">
          {(["auto", "cool", "max"] as FanMode[]).map(m => (
            <button key={m}
              className={`fan-mode-btn${mode === m ? " active" : ""}`}
              disabled={busy}
              onClick={() => applyMode(m)}>
              {m === "auto" ? "Auto" : m === "cool" ? "Cool" : "Max"}
            </button>
          ))}
        </div>
      </div>
      <div className="status-card-footer">
        {busy ? "Waiting for password…"
          : mode === "auto" ? "macOS manages speed"
          : `${mode === "cool" ? "60%" : "Max"} · Auto restore on quit`}
      </div>
    </div>
  );
}

function scoreColor(score: number): string {
  if (score >= 80) return "#22c55e";
  if (score >= 60) return "#f59e0b";
  return "#ef4444";
}

function Card({ icon, title, badge, children, footer }: {
  icon: string; title: string; badge?: string;
  children: React.ReactNode; footer?: React.ReactNode;
}) {
  return (
    <div className="status-card">
      <div className="status-card-head">
        <span className="status-card-title">{icon} {title}</span>
        {badge && <span className="status-card-badge">{badge}</span>}
      </div>
      <div className="status-card-body">{children}</div>
      {footer && <div className="status-card-footer">{footer}</div>}
    </div>
  );
}

export function StatusPage() {
  const [st, setSt] = useState<FullStatus | null>(null);
  const [err, setErr] = useState("");
  const [authBusy, setAuthBusy] = useState(false);
  const [installBusy, setInstallBusy] = useState(false);
  const [sensorMsg, setSensorMsg] = useState("");
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);
  // 5-minute CPU-temp peak window (mole-style footer)
  const peaks = useRef<Array<{ t: number; v: number }>>([]);

  async function refresh() {
    try {
      const s = await api.getFullStatus();
      setSt(s);
      if (s.thermal.cpu_temp > 0) {
        const now = Date.now();
        peaks.current.push({ t: now, v: s.thermal.cpu_temp });
        peaks.current = peaks.current.filter(p => now - p.t < 300_000);
      }
      setErr("");
    } catch (e) { setErr(String(e)); }
  }

  useEffect(() => {
    refresh();
    timer.current = setInterval(refresh, 10_000);
    return () => { if (timer.current) clearInterval(timer.current); };
  }, []);

  /** One-time admin prompt → powermetrics sample, merged into current view. */
  async function authorizeOnce() {
    setAuthBusy(true); setSensorMsg("");
    try {
      const p = await api.authorizeSensors();
      setSt(prev => prev ? {
        ...prev,
        ane_power_w: p.ane_power_w,
        cpu_power_w: p.cpu_power_w >= 0 ? p.cpu_power_w : prev.cpu_power_w,
        gpu_power_w: p.gpu_power_w >= 0 ? p.gpu_power_w : prev.gpu_power_w,
        sys_power_w: p.sys_power_w >= 0 ? p.sys_power_w : prev.sys_power_w,
        thermal: {
          ...prev.thermal,
          fan_count: p.fan_count || prev.thermal.fan_count,
          fan_speed: p.fan_rpm > 0 ? p.fan_rpm : prev.thermal.fan_speed,
        },
        sensors_source: p.source,
      } : prev);
      setSensorMsg("✓ One-time sample captured — install the sensor helper for live values");
    } catch (e) {
      setSensorMsg(String(e).includes("cancelled") ? "Authorization cancelled" : `✗ ${e}`);
    } finally { setAuthBusy(false); }
  }

  /** Install macmon via Homebrew → live sudoless sensors forever. */
  async function installHelper() {
    setInstallBusy(true); setSensorMsg("Installing macmon via Homebrew…");
    try {
      await api.installMacmon();
      setSensorMsg("✓ Sensor helper installed — refreshing");
      await refresh();
      setSensorMsg("");
    } catch (e) { setSensorMsg(`✗ ${e}`); }
    finally { setInstallBusy(false); }
  }

  /** Shared enable-sensors actions block. */
  const enableBlock = (
    <div className="sensor-enable">
      <button className="btn-secondary" disabled={installBusy || authBusy} onClick={installHelper}>
        {installBusy ? "Installing…" : "Enable live sensors"}
      </button>
      <button className="btn-secondary" disabled={installBusy || authBusy} onClick={authorizeOnce}>
        {authBusy ? "Waiting for password…" : "🔐 Authorize once"}
      </button>
    </div>
  );

  if (!st && !err) return (
    <div className="scan-progress"><div className="spinner" />
      <h2>Collecting system status…</h2><p>Running <code>mo status</code>.</p></div>
  );
  if (!st) return (
    <div className="empty-state"><div className="empty-icon">⚠️</div>
      <pre className="error-pre">{err}</pre>
      <button className="btn-primary" onClick={refresh}>Retry</button></div>
  );

  const hc = scoreColor(st.health_score);
  const bootDisk = st.disks.find(d => d.mount === "/") ?? st.disks[0];
  const net = st.network.reduce((s, n) => s + n.rx_rate_mbs + n.tx_rate_mbs, 0);
  const netRx = st.network.reduce((s, n) => s + n.rx_rate_mbs, 0);
  const netTx = st.network.reduce((s, n) => s + n.tx_rate_mbs, 0);
  const thermalAvailable = st.thermal.cpu_temp > 0 || st.thermal.fan_speed > 0;

  return (
    <div className="status-page">

      {sensorMsg && <div className="sensor-msg">{sensorMsg}</div>}

      {/* ── Row 1 ── */}
      <div className="status-grid">
        <Card icon="☀️" title="HEALTH"
          badge={`${st.hardware.model} · ${st.hardware.total_ram} · ${st.hardware.os_version}`}
          footer={<>up {st.uptime} · {st.procs} processes</>}>
          <div className="status-big" style={{ color: hc }}>{st.health_score}</div>
          <div className="status-sub">{st.health_msg || "OK"}</div>
        </Card>

        <Card icon="⚡" title="CPU" badge={st.hardware.cpu_model}
          footer={<>Load {st.cpu.load1.toFixed(1)} / {st.cpu.core_count} cores
            {st.cpu_power_w >= 0 && <> · {st.cpu_power_w.toFixed(1)} W</>}</>}>
          <div className="status-big">{st.cpu.usage.toFixed(1)}<span className="status-unit">%</span></div>
          <div className="core-bars">
            {st.cpu.per_core.map((c, i) => (
              <div key={i} className="core-bar-track" title={`Core ${i + 1}: ${c.toFixed(0)}%`}>
                <div className="core-bar-fill" style={{
                  height: `${Math.max(Math.min(c, 100), 3)}%`,
                  background: c > 85 ? "#ef4444" : c > 60 ? "#f59e0b" : "#22c55e",
                }} />
              </div>
            ))}
          </div>
        </Card>

        <Card icon="🎮" title="GPU" badge={`${st.cpu.core_count} GPU cores`}
          footer={<>{st.gpu_name || "Apple GPU"}
            {st.gpu_power_w >= 0 && <> · {st.gpu_power_w.toFixed(1)} W</>}</>}>
          {st.gpu_usage >= 0 ? (
            <>
              <div className="status-big">{st.gpu_usage.toFixed(0)}<span className="status-unit">%</span></div>
              <div className="status-meter">
                <div className="status-meter-fill" style={{
                  width: `${Math.min(st.gpu_usage, 100)}%`,
                  background: st.gpu_usage > 80 ? "#ef4444" : st.gpu_usage > 50 ? "#f59e0b" : "#22c55e",
                }} />
              </div>
            </>
          ) : (
            <>
              <div className="status-big" style={{ color: "#8a887e" }}>—</div>
              <div className="status-sub">usage unavailable</div>
            </>
          )}
        </Card>

        <Card icon="🧬" title="NPU" badge="Neural Engine"
          footer={<>{st.hardware.cpu_model || "Apple Silicon"} ANE
            {st.sys_power_w >= 0 && <> · system {st.sys_power_w.toFixed(1)} W</>}</>}>
          {st.ane_power_w >= 0 ? (
            <>
              <div className="status-big">
                {st.ane_power_w < 0.01 ? "idle" : `${st.ane_power_w.toFixed(2)}`}
                {st.ane_power_w >= 0.01 && <span className="status-unit"> W</span>}
              </div>
              <div className="status-sub">live power draw</div>
            </>
          ) : (
            <>
              <div className="status-sub" style={{ marginBottom: 6 }}>ANE power needs a sensor source</div>
              {enableBlock}
            </>
          )}
        </Card>
      </div>

      {/* ── Row 2 ── */}
      <div className="status-grid">
        <Card icon="🧠" title="MEMORY"
          badge={st.memory.pressure ? `Pressure: ${st.memory.pressure}` : undefined}
          footer={<>{fmt(st.memory.used)} used · {fmt(st.memory.swap_used)} swap</>}>
          <div className="status-big">{st.memory.used_percent.toFixed(0)}<span className="status-unit">%</span></div>
          <div className="status-meter">
            <div className="status-meter-fill" style={{
              width: `${Math.min(st.memory.used_percent, 100)}%`,
              background: st.memory.pressure === "Critical" ? "#ef4444"
                : st.memory.pressure === "Warning" ? "#f59e0b"
                : st.memory.used_percent > 85 ? "#ef4444" : "#d97757",
            }} />
          </div>
        </Card>

        <Card icon="💾" title="DISK" badge={bootDisk ? fmt(bootDisk.total) : undefined}
          footer={bootDisk ? <>
            {fmt(bootDisk.total - bootDisk.free)} used · {bootDisk.used_percent.toFixed(0)}%
            {st.purgeable > 0 && <> · {fmt(st.purgeable)} purgeable</>}
          </> : undefined}>
          {bootDisk && (
            <>
              <div className="status-big">{fmt(bootDisk.free)}<span className="status-unit"> free</span></div>
              <div className="status-meter">
                <div className="status-meter-fill" style={{
                  width: `${Math.min(bootDisk.used_percent, 100)}%`,
                  background: bootDisk.used_percent > 90 ? "#ef4444" : "#d97757",
                }} />
              </div>
            </>
          )}
        </Card>

        <Card icon="📡" title="NETWORK"
          footer={<>↓ {netRx.toFixed(0)} KB/s · ↑ {netTx.toFixed(0)} KB/s</>}>
          <div className="status-big">{net.toFixed(0)}<span className="status-unit"> KB/s</span></div>
          <div className="status-sub">
            {st.network.filter(n => n.rx_rate_mbs + n.tx_rate_mbs > 0).map(n => n.name).join(", ") || "idle"}
          </div>
        </Card>

        <Card icon="🌡" title="THERMAL"
          badge={thermalAvailable && st.thermal.cpu_temp > 90 ? "Hot" : undefined}
          footer={thermalAvailable
            ? <>{st.hardware.cpu_model || "Apple Silicon"}
                {peaks.current.length > 0 && <> · 5-min peak {Math.max(...peaks.current.map(p => p.v)).toFixed(0)}°</>}</>
            : <>install the helper for live temps, or authorize once</>}>
          {thermalAvailable ? (
            <>
              <div className="status-thermal">
                {st.thermal.cpu_temp > 0 && <span>CPU <strong>{st.thermal.cpu_temp.toFixed(0)}°</strong></span>}
                {st.thermal.gpu_temp > 0 && <span>GPU <strong>{st.thermal.gpu_temp.toFixed(0)}°</strong></span>}
              </div>
              <div className="status-meter">
                <div className="status-meter-fill" style={{
                  width: `${Math.min((st.thermal.cpu_temp / 110) * 100, 100)}%`,
                  background: st.thermal.cpu_temp > 90 ? "#ef4444"
                    : st.thermal.cpu_temp > 75 ? "#f59e0b" : "#fb7185",
                }} />
              </div>
            </>
          ) : (
            <>
              <div className="status-sub" style={{ marginBottom: 6 }}>temperature needs a sensor source</div>
              {enableBlock}
            </>
          )}
        </Card>
      </div>

      {/* ── Fan control (mole-style: Auto / Cool / Max + auto-restore) ── */}
      <FanControl onToastMsg={setSensorMsg} />

      {/* ── Top processes ── */}
      <div className="proc-table">
        <div className="proc-row proc-head">
          <span className="proc-name">NAME ({st.top_processes.length})</span>
          <span className="proc-pid">PID</span>
          <span className="proc-cpu">CPU %</span>
          <span className="proc-mem">MEM</span>
        </div>
        {st.top_processes.map(p => (
          <div key={`${p.pid}-${p.name}`} className="proc-row">
            <span className="proc-name">{p.name}</span>
            <span className="proc-pid">{p.pid}</span>
            <span className="proc-cpu">
              <span className="proc-cpu-track">
                <span className="proc-cpu-fill" style={{
                  width: `${Math.min(p.cpu, 100)}%`,
                  background: p.cpu > 80 ? "#ef4444" : p.cpu > 40 ? "#f59e0b" : "#d97757",
                }} />
              </span>
              {p.cpu.toFixed(1)}
            </span>
            <span className="proc-mem">{fmt(p.memory_bytes)}</span>
          </div>
        ))}
      </div>

      <div className="status-refresh-note">Auto-refreshes every 10 s</div>
    </div>
  );
}
