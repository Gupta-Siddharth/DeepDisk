/// System Junk cleaner — crash reports, Xcode data, iOS backups, temp files.
/// Matching "System" category from requirement.md §1 (Disk Diag).

import { useState, useEffect, useMemo } from "react";
import { api } from "../lib/api";
import type { CleanableEntry, ExecReport, SystemScanResult } from "../lib/types";
import { fmt, shortPath } from "../lib/format";
import { markScanned } from "../lib/lastScan";
import { loadSettings, maybeEmptyTrash } from "../lib/settings";

// ── Accordion section ──────────────────────────────────────────────────────

interface SectionProps {
  icon: string;
  label: string;
  desc: string;
  items: CleanableEntry[];
  selected: Set<string>;
  onToggleItem: (id: string, checked: boolean) => void;
  onToggleAll: (ids: string[], checked: boolean) => void;
  onFinder: (path: string) => void;
}

function Section({ icon, label, desc, items, selected, onToggleItem, onToggleAll, onFinder }: SectionProps) {
  const [open, setOpen] = useState(false);
  if (items.length === 0) return null;

  const total = items.reduce((s, e) => s + e.size, 0);
  const selItems = items.filter(e => selected.has(e.id));
  const selSize = selItems.reduce((s, e) => s + e.size, 0);
  const allSelected = items.length > 0 && selItems.length === items.length;

  return (
    <div className={`category-row${open ? " expanded" : ""}`}>
      <div className="category-row-header">
        <input
          type="checkbox"
          className="cat-checkbox"
          checked={allSelected}
          ref={el => { if (el) el.indeterminate = selItems.length > 0 && !allSelected; }}
          onChange={e => onToggleAll(items.map(i => i.id), e.target.checked)}
          onClick={e => e.stopPropagation()}
        />
        <span className="cat-icon">{icon}</span>
        <div className="cat-info" onClick={() => setOpen(o => !o)}>
          <div className="cat-name">
            {label}
            {selItems.length > 0 && (
              <span className="cat-count"> {selItems.length}/{items.length} selected</span>
            )}
          </div>
          <div className="cat-desc">{desc}</div>
        </div>
        <div className="cat-meta" onClick={() => setOpen(o => !o)}>
          {selSize > 0 && selSize !== total ? (
            <div>
              <div className="cat-size">{fmt(selSize)}</div>
              <div className="cat-size-selected">/ {fmt(total)}</div>
            </div>
          ) : <div className="cat-size">{fmt(total)}</div>}
          <span className={`cat-chevron${open ? " open" : ""}`}>▾</span>
        </div>
      </div>

      {open && (
        <div className="item-list">
          {[...items].sort((a, b) => b.size - a.size).map(item => (
            <div key={item.id} className="item-row">
              <input
                type="checkbox"
                className="item-cb"
                checked={selected.has(item.id)}
                onChange={e => onToggleItem(item.id, e.target.checked)}
              />
              <div className="item-body">
                <div className="item-name">{item.label}</div>
                <div className="item-path">{shortPath(item.path)}</div>
              </div>
              <div className="item-right">
                <span className="item-size">{fmt(item.size)}</span>
                {item.last_modified && (
                  <span className="item-date">{item.last_modified}</span>
                )}
                <button
                  className="item-finder-btn"
                  title="Show in Finder"
                  onClick={() => onFinder(item.path)}
                >⬡</button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ── Main page ──────────────────────────────────────────────────────────────

export function SystemCleanPage() {
  const [state, setState] = useState<"idle"|"scanning"|"done"|"error">("idle");
  const [result, setResult] = useState<SystemScanResult | null>(null);
  const [err, setErr] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [dryRun, setDryRun] = useState(true);
  const [execState, setExecState] = useState<"idle"|"running"|"done"|"error">("idle");
  const [report, setReport] = useState<ExecReport | null>(null);
  const [showConfirm, setShowConfirm] = useState(false);

  useEffect(() => {
    loadSettings().then(s => setDryRun(s.default_dry_run));
    doScan();
  }, []);

  async function doScan() {
    setState("scanning");
    setSelected(new Set());
    setResult(null);
    try {
      const r = await api.scanSystem();
      setResult(r);
      setState("done");
      markScanned("system");
      // Auto-select crash reports and temp files (safe defaults)
      const autoSel = new Set<string>();
      for (const e of [...r.crash_reports, ...r.temp_files]) autoSel.add(e.id);
      setSelected(autoSel);
    } catch (e) { setErr(String(e)); setState("error"); }
  }

  function toggle(id: string, checked: boolean) {
    setSelected(prev => { const n = new Set(prev); checked ? n.add(id) : n.delete(id); return n; });
  }
  function toggleAll(ids: string[], checked: boolean) {
    setSelected(prev => {
      const n = new Set(prev);
      ids.forEach(id => checked ? n.add(id) : n.delete(id));
      return n;
    });
  }

  const allItems = useMemo(() => result
    ? [...result.crash_reports, ...result.system_logs, ...result.xcode_data,
       ...result.ios_backups, ...result.temp_files]
    : [], [result]);

  const selectedItems = allItems.filter(i => selected.has(i.id));
  const selectedBytes = selectedItems.reduce((s, i) => s + i.size, 0);

  async function doClean() {
    setShowConfirm(false);
    setExecState("running");
    try {
      const r = await api.execute(
        selectedItems.map(i => ({ id: i.id, path: i.path, action_type: "clean" as const, size: i.size })),
        dryRun,
      );
      setReport(r);
      if (!dryRun) await maybeEmptyTrash();
      setExecState("done");
    } catch (e) { setErr(String(e)); setExecState("error"); }
  }

  if (state === "scanning") return (
    <div className="scan-progress">
      <div className="spinner" />
      <h2>Scanning system junk…</h2>
      <p>Checking crash reports, Xcode data, iOS backups, temp files.</p>
    </div>
  );
  if (state === "error") return (
    <div className="empty-state">
      <div className="empty-icon">⚠️</div>
      <h2>Scan failed</h2>
      <pre className="error-pre">{err}</pre>
      <button className="btn-primary" onClick={doScan}>Retry</button>
    </div>
  );
  if (!result) return (
    <div className="empty-state">
      <div className="empty-icon">🖥</div>
      <h2>System Cleaner</h2>
      <p>Remove crash logs, Xcode derived data, iOS backups and temp files.</p>
      <button className="btn-primary" onClick={doScan}>Scan System</button>
    </div>
  );

  const sections: Parameters<typeof Section>[0][] = [
    { icon: "💥", label: "Crash Reports", desc: "App crash logs. Safe to delete.", items: result.crash_reports, selected, onToggleItem: toggle, onToggleAll: toggleAll, onFinder: p => api.openInFinder(p) },
    { icon: "📋", label: "Application Logs", desc: "App-generated log files.", items: result.system_logs, selected, onToggleItem: toggle, onToggleAll: toggleAll, onFinder: p => api.openInFinder(p) },
    { icon: "🔨", label: "Xcode Data", desc: "DerivedData, archives, device support — safe to regenerate.", items: result.xcode_data, selected, onToggleItem: toggle, onToggleAll: toggleAll, onFinder: p => api.openInFinder(p) },
    { icon: "📱", label: "iOS Backups", desc: "Old iPhone/iPad backups. Review before deleting.", items: result.ios_backups, selected, onToggleItem: toggle, onToggleAll: toggleAll, onFinder: p => api.openInFinder(p) },
    { icon: "🗑", label: "Temp Files", desc: "Temporary system files.", items: result.temp_files, selected, onToggleItem: toggle, onToggleAll: toggleAll, onFinder: p => api.openInFinder(p) },
  ];

  return (
    <>
      <div className="scan-summary-bar">
        <span className="scan-summary-total">Total: <strong>{fmt(result.total)}</strong></span>
        <button className="btn-secondary" onClick={doScan}>Rescan</button>
      </div>

      <div className="category-list">
        {sections.map(s => <Section key={s.label} {...s} />)}
      </div>

      {/* ── Action bar ── */}
      <div className="action-bar">
        <div className="action-bar-left">
          <span className="action-bar-selected">{selectedItems.length}/{allItems.length}</span> items selected
        </div>
        <div className="action-bar-right">
          <label className="dry-run-check">
            <input type="checkbox" checked={dryRun} onChange={e => setDryRun(e.target.checked)} />
            {dryRun ? "Preview only" : "Live mode"}
          </label>
          <button
            className="btn-clean"
            disabled={selectedItems.length === 0 || execState === "running"}
            onClick={() => dryRun ? doClean() : setShowConfirm(true)}
          >
            {execState === "running" ? "Cleaning…" : dryRun ? `Preview · ${fmt(selectedBytes)}` : `Move to Trash · ${fmt(selectedBytes)}`}
          </button>
        </div>
      </div>

      {showConfirm && (
        <div className="confirm-overlay">
          <div className="confirm-card">
            <div className="confirm-title">⚠️ Move to Trash</div>
            <div className="confirm-body">{selectedItems.length} items (~{fmt(selectedBytes)}) will be moved to Trash.</div>
            <div className="confirm-actions">
              <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
              <button className="btn-danger" onClick={doClean}>Move to Trash</button>
            </div>
          </div>
        </div>
      )}

      {(execState === "done" || execState === "error") && (
        <div className="exec-overlay">
          <div className="exec-card">
            <div className="exec-card-title">{execState === "done" ? (dryRun ? "Preview complete" : "Done!") : "Error"}</div>
            {report && (
              <div className="exec-card-stats">
                <div className="exec-stat"><span className="exec-stat-val">{report.trashed}</span><span className="exec-stat-label">{dryRun ? "would be trashed" : "moved to Trash"}</span></div>
                <div className="exec-stat"><span className="exec-stat-val">{fmt(report.freed_bytes)}</span><span className="exec-stat-label">{dryRun ? "would be reclaimed" : "reclaimed"}</span></div>
                {report.failed > 0 && <div className="exec-stat"><span className="exec-stat-val warn">{report.failed}</span><span className="exec-stat-label">failed</span></div>}
              </div>
            )}
            {execState === "error" && <div className="exec-output-box">{err}</div>}
            <div className="exec-card-actions">
              <button className="btn-secondary" onClick={() => {
                setExecState("idle"); setReport(null);
                if (!dryRun) doScan(); // refresh — trashed items must not be re-cleanable
              }}>Done</button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
