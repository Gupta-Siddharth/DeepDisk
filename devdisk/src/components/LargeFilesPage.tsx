/// Large Files page — find the biggest and oldest files.
/// Maps to "Large Files" in requirement §1, §3 (>100MB), §4 (Top 100 by size/oldest).

import { useState, useEffect, useMemo } from "react";
import { api } from "../lib/api";
import type { ExecReport, LargeFileEntry, LargeFilesScanResult } from "../lib/types";
import { fmt, shortPath, TYPE_ICON } from "../lib/format";
import { markScanned } from "../lib/lastScan";
import { loadSettings, maybeEmptyTrash } from "../lib/settings";
import { RootPicker } from "./RootPicker";

type SortKey = "size" | "name" | "date";
type FilterType = "all" | "video" | "image" | "archive" | "document" | "app" | "other";

export function LargeFilesPage() {
  const [scanState, setScanState] = useState<"idle"|"scanning"|"done"|"error">("idle");
  const [result, setResult] = useState<LargeFilesScanResult | null>(null);
  const [err, setErr] = useState("");
  const [minMb, setMinMb] = useState(100);
  const [root, setRoot] = useState("~");
  const [sort, setSort] = useState<SortKey>("size");
  const [filterType, setFilterType] = useState<FilterType>("all");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [tab, setTab] = useState<"biggest"|"oldest">("biggest");
  const [query, setQuery] = useState("");
  const [dryRun, setDryRun] = useState(true);
  const [execState, setExecState] = useState<"idle"|"running"|"done"|"error">("idle");
  const [report, setReport] = useState<ExecReport | null>(null);
  const [showConfirm, setShowConfirm] = useState(false);
  const [trashFreed, setTrashFreed] = useState<number | null>(null);

  // Apply user defaults from Settings
  useEffect(() => {
    loadSettings().then(s => {
      setDryRun(s.default_dry_run);
      setMinMb(s.large_file_min_mb);
      setRoot(s.scan_root || "~");
    });
  }, []);

  async function doScan(scanRoot: string = root) {
    setScanState("scanning"); setResult(null); setSelected(new Set());
    try {
      const r = await api.scanLargeFiles(scanRoot, minMb);
      setResult(r); setScanState("done");
      markScanned("large-files");
    } catch (e) { setErr(String(e)); setScanState("error"); }
  }

  /** File-type summary: count + bytes per type (requirement §4 report). */
  const typeSummary = useMemo(() => {
    if (!result) return [];
    const map = new Map<string, { count: number; bytes: number }>();
    for (const f of result.files) {
      const e = map.get(f.file_type) ?? { count: 0, bytes: 0 };
      e.count += 1; e.bytes += f.size;
      map.set(f.file_type, e);
    }
    return [...map.entries()].sort((a, b) => b[1].bytes - a[1].bytes);
  }, [result]);

  const displayFiles = useMemo<LargeFileEntry[]>(() => {
    if (!result) return [];
    let files = filterType === "all" ? result.files : result.files.filter(f => f.file_type === filterType);
    if (query.trim()) {
      const q = query.trim().toLowerCase();
      files = files.filter(f => f.name.toLowerCase().includes(q) || f.path.toLowerCase().includes(q));
    }
    if (tab === "oldest") {
      files = [...files].sort((a, b) =>
        (a.last_accessed ?? a.last_modified ?? "").localeCompare(b.last_accessed ?? b.last_modified ?? "")
      );
    } else {
      if (sort === "name") files = [...files].sort((a, b) => a.name.localeCompare(b.name));
      else if (sort === "date") files = [...files].sort((a, b) =>
        (b.last_modified ?? "").localeCompare(a.last_modified ?? ""));
      else files = [...files].sort((a, b) => b.size - a.size);
    }
    return files.slice(0, 100);
  }, [result, sort, filterType, tab, query]);

  function toggle(path: string, checked: boolean) {
    setSelected(prev => { const n = new Set(prev); checked ? n.add(path) : n.delete(path); return n; });
  }
  const selFiles = displayFiles.filter(f => selected.has(f.path));
  const selBytes = selFiles.reduce((s, f) => s + f.size, 0);

  async function doClean() {
    setShowConfirm(false); setExecState("running"); setTrashFreed(null);
    try {
      const r = await api.execute(
        selFiles.map(f => ({ id: f.path, path: f.path, action_type: "clean" as const, size: f.size })),
        dryRun,
      );
      setReport(r);
      if (!dryRun) setTrashFreed(await maybeEmptyTrash());
      setExecState("done");
    } catch (e) { setErr(String(e)); setExecState("error"); }
  }

  return (
    <>
      {/* ── Scan controls ── */}
      <div className="lf-controls">
        <div className="lf-controls-left">
          <label className="lf-label">Min size</label>
          <div className="lf-size-btns">
            {[50, 100, 250, 500, 1000].map(mb => (
              <button key={mb} className={`lf-size-btn${minMb === mb ? " active" : ""}`}
                onClick={() => setMinMb(mb)}>{mb >= 1000 ? "1 GB" : `${mb} MB`}</button>
            ))}
          </div>
        </div>
        <button className="btn-primary" style={{ width: "auto", padding: "8px 22px" }}
          disabled={scanState === "scanning"} onClick={() => doScan()}>
          {scanState === "scanning" ? "Scanning…" : "Find Large Files"}
        </button>
      </div>

      <RootPicker value={root} onChange={setRoot}
        onScan={r => doScan(r)} scanning={scanState === "scanning"} />

      {scanState === "scanning" && (
        <div className="scan-progress"><div className="spinner" /><h2>Scanning for large files…</h2>
          <p>Walking <code>{root}</code> for files ≥ {minMb} MB{root === "/" ? " — full system scans take a few minutes" : ""}.</p></div>
      )}
      {scanState === "error" && (
        <div className="empty-state"><div className="empty-icon">⚠️</div><pre className="error-pre">{err}</pre>
          <button className="btn-primary" onClick={() => doScan()}>Retry</button></div>
      )}

      {scanState === "done" && result && (
        <>
          {/* ── Tab + filter row ── */}
          <div className="lf-table-header">
            <div className="lf-tabs">
              <button className={`lf-tab${tab === "biggest" ? " active" : ""}`} onClick={() => setTab("biggest")}>
                📊 Top 100 by size
              </button>
              <button className={`lf-tab${tab === "oldest" ? " active" : ""}`} onClick={() => setTab("oldest")}>
                🕰 Top 100 oldest
              </button>
            </div>
            <div className="lf-filters">
              {(["all","video","image","archive","document","app","other"] as FilterType[]).map(t => (
                <button key={t} className={`dl-filter-btn${filterType === t ? " active" : ""}`}
                  onClick={() => setFilterType(t)}>
                  {t === "all" ? "All" : TYPE_ICON[t]}
                </button>
              ))}
              {tab === "biggest" && (
                <select className="dl-sort-sel" value={sort} onChange={e => setSort(e.target.value as SortKey)}>
                  <option value="size">Size ↓</option>
                  <option value="name">Name</option>
                  <option value="date">Modified ↓</option>
                </select>
              )}
            </div>
          </div>

          {/* ── Summary bar + search ── */}
          <div className="scan-summary-bar">
            <span className="scan-summary-total">
              {result.files.length} files ≥ {minMb} MB · <strong>{fmt(result.total_size)}</strong> total
            </span>
            <input className="lf-search" placeholder="🔍 Search name or path…"
              value={query} onChange={e => setQuery(e.target.value)} />
            <button className="btn-secondary" onClick={() => doScan()}>Rescan</button>
          </div>

          {/* ── File-type summary report ── */}
          <div className="lf-type-summary">
            {typeSummary.map(([type, info]) => (
              <button key={type}
                className={`lf-type-chip${filterType === type ? " active" : ""}`}
                onClick={() => setFilterType(filterType === type ? "all" : type as FilterType)}>
                <span>{TYPE_ICON[type] ?? "📎"} {type}</span>
                <span className="lf-type-chip-meta">{info.count} · {fmt(info.bytes)}</span>
              </button>
            ))}
          </div>

          {/* ── File table ── */}
          <div className="lf-table">
            <div className="lf-table-head">
              <span style={{ width: 28 }}></span>
              <span style={{ flex: 1 }}>Name</span>
              <span style={{ width: 100 }}>Modified</span>
              <span style={{ width: 80, textAlign: "right" }}>Size</span>
              <span style={{ width: 32 }}></span>
            </div>
            {displayFiles.map(f => (
              <div key={f.path} className={`lf-row${selected.has(f.path) ? " selected" : ""}`}>
                <input type="checkbox" className="item-cb"
                  checked={selected.has(f.path)}
                  onChange={e => toggle(f.path, e.target.checked)} />
                <span className="lf-type-icon">{TYPE_ICON[f.file_type] ?? "📎"}</span>
                <div className="lf-name-col">
                  <div className="lf-file-name">{f.name}</div>
                  <div className="lf-file-path">{shortPath(f.path)}</div>
                </div>
                <span className="lf-date">{tab === "oldest" ? (f.last_accessed ?? f.last_modified ?? "—") : (f.last_modified ?? "—")}</span>
                <span className="lf-size">{fmt(f.size)}</span>
                <button className="item-finder-btn" title="Quick Look" onClick={() => api.quickLook(f.path)}>👁</button>
                <button className="item-finder-btn" title="Show in Finder" onClick={() => api.openInFinder(f.path)}>⬡</button>
              </div>
            ))}
            {displayFiles.length === 0 && (
              <div style={{ padding: "32px", textAlign: "center", color: "#807e74", fontSize: "0.75rem" }}>
                No files found with this filter.
              </div>
            )}
          </div>
        </>
      )}

      {scanState === "idle" && (
        <div className="empty-state">
          <div className="empty-icon">📄</div>
          <h2>Find large files</h2>
          <p>Locate the biggest space consumers on your disk. Filter by type, sort by size or date, remove what you no longer need.</p>
          <button className="btn-primary" onClick={() => doScan()}>Scan for large files ≥ {minMb} MB</button>
        </div>
      )}

      {/* ── Action bar ── */}
      {scanState === "done" && (
        <div className="action-bar">
          <div className="action-bar-left">
            <span className="action-bar-selected">{selFiles.length}</span> selected
          </div>
          <div className="action-bar-right">
            <label className="dry-run-check">
              <input type="checkbox" checked={dryRun} onChange={e => setDryRun(e.target.checked)} />
              {dryRun ? "Preview only" : "Live mode"}
            </label>
            <button className="btn-clean"
              disabled={selFiles.length === 0 || execState === "running"}
              onClick={() => dryRun ? doClean() : setShowConfirm(true)}>
              {execState === "running" ? "…" : dryRun ? `Preview · ${fmt(selBytes)}` : `Move to Trash · ${fmt(selBytes)}`}
            </button>
          </div>
        </div>
      )}

      {showConfirm && <div className="confirm-overlay"><div className="confirm-card">
        <div className="confirm-title">⚠️ Move to Trash</div>
        <div className="confirm-body">{selFiles.length} files (~{fmt(selBytes)}) → Trash.</div>
        <div className="confirm-actions">
          <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
          <button className="btn-danger" onClick={doClean}>Move</button>
        </div>
      </div></div>}

      {(execState === "done" || execState === "error") && <div className="exec-overlay"><div className="exec-card">
        <div className="exec-card-title">{execState === "done" ? (dryRun ? "Preview" : "Done!") : "Error"}</div>
        {report && <div className="exec-card-stats">
          <div className="exec-stat"><span className="exec-stat-val">{report.trashed}</span><span className="exec-stat-label">{dryRun ? "would trash" : "trashed"}</span></div>
          <div className="exec-stat"><span className="exec-stat-val">{fmt(report.freed_bytes)}</span><span className="exec-stat-label">{dryRun ? "would reclaim" : "reclaimed"}</span></div>
          {report.failed > 0 && <div className="exec-stat"><span className="exec-stat-val warn">{report.failed}</span><span className="exec-stat-label">failed</span></div>}
        </div>}
        {trashFreed !== null && (
          <div style={{ fontSize: "0.7rem", color: "#22c55e" }}>
            🗑 Trash emptied automatically — space reclaimed immediately.
          </div>
        )}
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
