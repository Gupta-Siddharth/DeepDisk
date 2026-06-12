/// Optimize — mirrors `mo optimize`: system maintenance + cache refresh.
/// Quick actions run native, well-understood commands; the full pipeline
/// drives `mo optimize` (preview first, then PTY-driven run).

import { useState, useEffect } from "react";
import { api } from "../lib/api";

interface Task {
  id: string;
  icon: string;
  label: string;
  desc: string;
}

const TASKS: Task[] = [
  { id: "purge",          icon: "🧠", label: "Purge Inactive Memory",   desc: "Flush inactive RAM pages back to the system." },
  { id: "quicklook",      icon: "🖼", label: "Reset Quick Look Cache",  desc: "Fixes broken/stale file thumbnails in Finder." },
  { id: "launchservices", icon: "🚀", label: "Rebuild Launch Services", desc: "Fixes wrong “Open With” menus and duplicate entries." },
  { id: "dns",            icon: "🌐", label: "Flush DNS Cache",         desc: "Clears stale DNS entries after network/VPN changes." },
  { id: "dock",           icon: "📌", label: "Restart Dock",            desc: "Fixes a frozen or glitched Dock. Apps stay open." },
  { id: "finder",         icon: "📁", label: "Restart Finder",          desc: "Reloads Finder windows. No data loss." },
];

type TaskState = Record<string, { running: boolean; result?: string; error?: string }>;

export function OptimizePage({ onToast }: { onToast: (msg: string) => void }) {
  const [taskState, setTaskState] = useState<TaskState>({});
  const [preview, setPreview] = useState("");
  const [previewState, setPreviewState] = useState<"idle"|"loading"|"done"|"error">("idle");
  const [runState, setRunState] = useState<"idle"|"running"|"done"|"error">("idle");
  const [runOutput, setRunOutput] = useState("");

  useEffect(() => { loadPreview(); }, []);

  async function loadPreview() {
    setPreviewState("loading");
    try {
      const text = await api.optimizePreview();
      setPreview(text.trim());
      setPreviewState("done");
    } catch (e) {
      setPreview(String(e));
      setPreviewState("error");
    }
  }

  async function runTask(id: string) {
    setTaskState(p => ({ ...p, [id]: { running: true } }));
    try {
      const msg = await api.runMaintenance(id);
      setTaskState(p => ({ ...p, [id]: { running: false, result: msg } }));
    } catch (e) {
      setTaskState(p => ({ ...p, [id]: { running: false, error: String(e) } }));
    }
  }

  async function runFullOptimize() {
    setRunState("running");
    setRunOutput("");
    try {
      const out = await api.optimizeRun();
      setRunOutput(out.trim());
      setRunState("done");
      onToast("✓ Optimization complete");
      loadPreview();
    } catch (e) {
      setRunOutput(String(e));
      setRunState("error");
    }
  }

  return (
    <div className="optimize-page">

      {/* ── Quick actions grid ── */}
      <div className="optimize-grid">
        {TASKS.map(t => {
          const st = taskState[t.id];
          return (
            <div key={t.id} className="optimize-card">
              <div className="optimize-card-head">
                <span className="optimize-card-icon">{t.icon}</span>
                <span className="optimize-card-label">{t.label}</span>
              </div>
              <div className="optimize-card-desc">{t.desc}</div>
              {st?.result && <div className="optimize-card-result ok">✓ {st.result}</div>}
              {st?.error && <div className="optimize-card-result fail">✗ {st.error}</div>}
              <button className="btn-secondary optimize-card-btn"
                disabled={st?.running}
                onClick={() => runTask(t.id)}>
                {st?.running ? "Running…" : "Run"}
              </button>
            </div>
          );
        })}
      </div>

      {/* ── Full mole optimize ── */}
      <div className="optimize-mole-section">
        <div className="optimize-mole-head">
          <div>
            <div className="settings-section-title">🦠 Full System Optimize (mole)</div>
            <div className="settings-section-desc">
              Runs mole's complete optimization pipeline: DNS &amp; Spotlight checks,
              Finder cache refresh, app state cleanup, broken config repair.
            </div>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn-secondary" disabled={previewState === "loading"} onClick={loadPreview}>
              {previewState === "loading" ? "Loading…" : "↻ Preview"}
            </button>
            <button className="btn-primary" style={{ width: "auto", padding: "8px 20px" }}
              disabled={runState === "running"} onClick={runFullOptimize}>
              {runState === "running" ? "Optimizing…" : "Run Optimize"}
            </button>
          </div>
        </div>

        {previewState === "loading" && (
          <div className="scan-progress" style={{ padding: 24 }}>
            <div className="spinner" /><p>Running diagnosis (dry-run)…</p>
          </div>
        )}
        {(previewState === "done" || previewState === "error") && preview && runState === "idle" && (
          <pre className="optimize-output">{preview}</pre>
        )}
        {runState === "running" && (
          <div className="scan-progress" style={{ padding: 24 }}>
            <div className="spinner" /><p>Optimizing — this can take a minute…</p>
          </div>
        )}
        {(runState === "done" || runState === "error") && runOutput && (
          <pre className="optimize-output">{runOutput}</pre>
        )}
      </div>
    </div>
  );
}
