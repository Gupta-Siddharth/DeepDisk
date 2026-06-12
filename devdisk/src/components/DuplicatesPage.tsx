/// Duplicates finder — MD5-based group view with "keep first, trash rest" logic.
/// Maps to "Duplicates" in requirement §1 (Disk Diag) + §4 (Disk Analyzer Pro).

import { useState, useEffect, useMemo } from "react";
import { api } from "../lib/api";
import type { DuplicateGroup, DuplicateScanResult, ExecReport } from "../lib/types";
import { fmt, shortPath } from "../lib/format";
import { markScanned } from "../lib/lastScan";
import { loadSettings, maybeEmptyTrash } from "../lib/settings";
import { RootPicker } from "./RootPicker";

// ── Duplicate group card ───────────────────────────────────────────────────

function DupGroupCard({
  group, toDelete, onTogglePath,
}: {
  group: DuplicateGroup;
  toDelete: Set<string>;
  onTogglePath: (path: string, checked: boolean) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const deletedCount = group.paths.filter(p => toDelete.has(p)).length;

  return (
    <div className={`dup-card${deletedCount > 0 ? " has-sel" : ""}`}>
      <div className="dup-card-header" onClick={() => setExpanded(e => !e)}>
        <span className="dup-name">{group.name}</span>
        <span className="dup-meta">
          <span className="dup-count">{group.count} copies</span>
          <span className="dup-each">{fmt(group.size_each)} each</span>
          <span className="dup-waste">~{fmt(group.total_waste)} wasted</span>
          <span className="dup-hash">{group.hash.slice(0, 8)}</span>
        </span>
        <span className={`cat-chevron${expanded ? " open" : ""}`}>▾</span>
      </div>

      {expanded && (
        <div className="dup-paths">
          {group.paths.map((path, idx) => (
            <div key={path} className={`dup-path-row${toDelete.has(path) ? " marked" : ""}`}>
              <input
                type="checkbox"
                className="item-cb"
                checked={toDelete.has(path)}
                disabled={idx === 0 && group.paths.filter(p => !toDelete.has(p)).length === 1}
                onChange={e => onTogglePath(path, e.target.checked)}
              />
              <div className="dup-path-info">
                <div className="dup-path-name">{path.split("/").pop()}</div>
                <div className="dup-path-dir">{shortPath(path)}</div>
              </div>
              <div style={{ display: "flex", gap: 4 }}>
                {idx === 0 && <span className="dup-keep-badge">keep</span>}
                <button className="item-finder-btn" onClick={() => api.openInFinder(path)}>⬡</button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ── Main page ──────────────────────────────────────────────────────────────

export function DuplicatesPage() {
  const [scanState, setScanState] = useState<"idle"|"scanning"|"done"|"error">("idle");
  const [result, setResult] = useState<DuplicateScanResult | null>(null);
  const [err, setErr] = useState("");
  const [root, setRoot] = useState("~");
  const [toDelete, setToDelete] = useState<Set<string>>(new Set());
  const [dryRun, setDryRun] = useState(true);
  const [execState, setExecState] = useState<"idle"|"running"|"done"|"error">("idle");
  const [report, setReport] = useState<ExecReport | null>(null);
  const [showConfirm, setShowConfirm] = useState(false);

  useEffect(() => {
    loadSettings().then(s => {
      setDryRun(s.default_dry_run);
      setRoot(s.scan_root || "~");
    });
  }, []);

  async function doScan(scanRoot: string = root) {
    setScanState("scanning"); setResult(null); setToDelete(new Set());
    try {
      const r = await api.scanDuplicates(scanRoot);
      setResult(r); setScanState("done");
      markScanned("duplicates");
    } catch (e) { setErr(String(e)); setScanState("error"); }
  }

  function selectAll() {
    if (!result) return;
    const next = new Set<string>();
    for (const g of result.groups) {
      // Keep first path in each group, mark rest for deletion
      g.paths.slice(1).forEach(p => next.add(p));
    }
    setToDelete(next);
  }

  function togglePath(path: string, checked: boolean) {
    setToDelete(prev => { const n = new Set(prev); checked ? n.add(path) : n.delete(path); return n; });
  }

  const selSize = useMemo(() => {
    if (!result) return 0;
    let s = 0;
    for (const g of result.groups) {
      const cnt = g.paths.filter(p => toDelete.has(p)).length;
      s += cnt * g.size_each;
    }
    return s;
  }, [result, toDelete]);

  async function doClean() {
    setShowConfirm(false); setExecState("running");
    if (!result) return;
    const actions = [];
    for (const g of result.groups) {
      for (const path of g.paths) {
        if (toDelete.has(path)) {
          actions.push({ id: path, path, action_type: "clean" as const, size: g.size_each });
        }
      }
    }
    try {
      const r = await api.execute(actions, dryRun);
      setReport(r);
      if (!dryRun) await maybeEmptyTrash();
      setExecState("done");
    } catch (e) { setErr(String(e)); setExecState("error"); }
  }

  if (scanState === "scanning") return (
    <div className="scan-progress">
      <div className="spinner" />
      <h2>Finding duplicates…</h2>
      <p>Grouping files in <code>{root}</code> by size, then computing MD5 hashes. This may take a minute.</p>
    </div>
  );

  return (
    <>
      <RootPicker value={root} onChange={setRoot}
        onScan={r => doScan(r)} scanning={false} />

      {scanState === "idle" && (
        <div className="empty-state">
          <div className="empty-icon">🔍</div>
          <h2>Find Duplicate Files</h2>
          <p>DevDisk groups files by size then verifies with MD5 hashing. Pick a scan root above. Large files (&gt;200 MB) are skipped for speed.</p>
          <button className="btn-primary" onClick={() => doScan()}>Scan for Duplicates</button>
        </div>
      )}

      {scanState === "error" && (
        <div className="empty-state">
          <div className="empty-icon">⚠️</div><h2>Scan failed</h2>
          <pre className="error-pre">{err}</pre>
          <button className="btn-primary" onClick={() => doScan()}>Retry</button>
        </div>
      )}

      {scanState === "done" && result && (
        <>
          <div className="scan-summary-bar">
            <span className="scan-summary-total">
              {result.groups.length} duplicate groups · <strong>{fmt(result.total_waste)}</strong> wasted
              <span style={{ color: "#8a887e", marginLeft: 8 }}>({result.files_scanned.toLocaleString()} files scanned)</span>
            </span>
            <div style={{ display: "flex", gap: 8 }}>
              <button className="btn-secondary" onClick={selectAll}>Auto-select duplicates</button>
              <button className="btn-secondary" onClick={() => doScan()}>Rescan</button>
            </div>
          </div>

          {result.groups.length === 0 ? (
            <div className="empty-state" style={{ marginTop: 40 }}>
              <div className="empty-icon">✅</div>
              <h2>No duplicates found</h2>
              <p>Your home directory has no duplicate files above 8 KB.</p>
            </div>
          ) : (
            <div className="dup-list">
              {result.groups.map(g => (
                <DupGroupCard key={g.hash} group={g} toDelete={toDelete} onTogglePath={togglePath} />
              ))}
            </div>
          )}
        </>
      )}

      {/* ── Action bar ── */}
      {scanState === "done" && (
        <div className="action-bar">
          <div className="action-bar-left">
            <span className="action-bar-selected">{toDelete.size}</span> files selected
          </div>
          <div className="action-bar-right">
            <label className="dry-run-check">
              <input type="checkbox" checked={dryRun} onChange={e => setDryRun(e.target.checked)} />
              {dryRun ? "Preview only" : "Live mode"}
            </label>
            <button className="btn-clean"
              disabled={toDelete.size === 0 || execState === "running"}
              onClick={() => dryRun ? doClean() : setShowConfirm(true)}>
              {execState === "running" ? "Cleaning…" : dryRun ? `Preview · ${fmt(selSize)}` : `Move to Trash · ${fmt(selSize)}`}
            </button>
          </div>
        </div>
      )}

      {showConfirm && <div className="confirm-overlay"><div className="confirm-card">
        <div className="confirm-title">⚠️ Remove duplicates</div>
        <div className="confirm-body">{toDelete.size} duplicate files (~{fmt(selSize)}) → Trash. Original copies kept.</div>
        <div className="confirm-actions">
          <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
          <button className="btn-danger" onClick={doClean}>Move to Trash</button>
        </div>
      </div></div>}

      {(execState === "done" || execState === "error") && <div className="exec-overlay"><div className="exec-card">
        <div className="exec-card-title">{execState === "done" ? (dryRun ? "Preview" : "Done!") : "Error"}</div>
        {report && <div className="exec-card-stats">
          <div className="exec-stat"><span className="exec-stat-val">{report.trashed}</span><span className="exec-stat-label">{dryRun ? "would trash" : "trashed"}</span></div>
          <div className="exec-stat"><span className="exec-stat-val">{fmt(report.freed_bytes)}</span><span className="exec-stat-label">{dryRun ? "would reclaim" : "reclaimed"}</span></div>
          {report.failed > 0 && <div className="exec-stat"><span className="exec-stat-val warn">{report.failed}</span><span className="exec-stat-label">failed</span></div>}
        </div>}
        {execState === "error" && <div className="exec-output-box">{err}</div>}
        <div className="exec-card-actions">
          <button className="btn-secondary" onClick={() => {
            setExecState("idle"); setReport(null);
            if (!dryRun) doScan(); // refresh after a real clean
          }}>Done</button>
        </div>
      </div></div>}
    </>
  );
}
