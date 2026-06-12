/// User files cleaner — Downloads, browser caches, Mail, iOS photo cache, Trash.
/// Maps to "User" in requirement §1 + "Browser Data / Mail / Trash" in §3.

import { useState, useEffect, useMemo } from "react";
import { api } from "../lib/api";
import type { CleanableEntry, ExecReport, LargeFileEntry, UserScanResult } from "../lib/types";
import { fmt, shortPath, TYPE_ICON } from "../lib/format";
import { markScanned } from "../lib/lastScan";
import { loadSettings, maybeEmptyTrash } from "../lib/settings";

type DownloadFilter = "all" | "video" | "image" | "archive" | "document" | "other";
type SortKey = "size" | "name" | "date";

// Known browser cache path fragments → process names (for "close X" warnings)
const BROWSER_PROCS: Array<[string, string]> = [
  ["com.google.Chrome", "Google Chrome"],
  ["com.brave.Browser", "Brave Browser"],
  ["com.microsoft.edgemac", "Microsoft Edge"],
  ["com.operasoftware.Opera", "Opera"],
  ["com.vivaldi.Vivaldi", "Vivaldi"],
  ["org.mozilla.firefox", "Firefox"],
  ["Firefox", "Firefox"],
  ["com.apple.Safari", "Safari"],
  ["com.apple.WebKit", "Safari"],
];

// ── Downloads section ──────────────────────────────────────────────────────

function DownloadsSection({
  files, selected, onToggle, onToggleAll, onFinder,
}: {
  files: LargeFileEntry[];
  selected: Set<string>;
  onToggle: (id: string, checked: boolean) => void;
  onToggleAll: (ids: string[], checked: boolean) => void;
  onFinder: (path: string) => void;
}) {
  const [filter, setFilter] = useState<DownloadFilter>("all");
  const [sort, setSort] = useState<SortKey>("size");
  const [open, setOpen] = useState(true);

  const filtered = useMemo(() => {
    let fs = filter === "all" ? files : files.filter(f => f.file_type === filter);
    if (sort === "name") fs = [...fs].sort((a, b) => a.name.localeCompare(b.name));
    else if (sort === "date") fs = [...fs].sort((a, b) =>
      (b.last_modified ?? "").localeCompare(a.last_modified ?? ""));
    else fs = [...fs].sort((a, b) => b.size - a.size);
    return fs;
  }, [files, filter, sort]);

  const totalDl = files.reduce((s, f) => s + f.size, 0);
  const selFiles = filtered.filter(f => selected.has(f.path));
  const selSize = files.filter(f => selected.has(f.path)).reduce((s, f) => s + f.size, 0);
  const allSelected = filtered.length > 0 && filtered.every(f => selected.has(f.path));

  if (files.length === 0) return null;

  return (
    <div className={`category-row${open ? " expanded" : ""}`}>
      <div className="category-row-header">
        <input
          type="checkbox"
          className="cat-checkbox"
          checked={allSelected}
          ref={el => { if (el) el.indeterminate = selFiles.length > 0 && !allSelected; }}
          onChange={e => onToggleAll(filtered.map(f => f.path), e.target.checked)}
          onClick={ev => ev.stopPropagation()}
        />
        <span className="cat-icon">⬇️</span>
        <div className="cat-info" onClick={() => setOpen(o => !o)}>
          <div className="cat-name">Downloads Folder
            {selFiles.length > 0 && <span className="cat-count"> {selFiles.length}/{filtered.length} selected</span>}
          </div>
          <div className="cat-desc">{files.length} files · review before removing</div>
        </div>
        <div className="cat-meta" onClick={() => setOpen(o => !o)}>
          {selSize > 0 ? (
            <div><div className="cat-size">{fmt(selSize)}</div><div className="cat-size-selected">/ {fmt(totalDl)}</div></div>
          ) : <div className="cat-size">{fmt(totalDl)}</div>}
          <span className={`cat-chevron${open ? " open" : ""}`}>▾</span>
        </div>
      </div>

      {open && (
        <div className="item-list">
          {/* Filter / sort toolbar */}
          <div className="item-list-header">
            <div className="dl-filter-row">
              {(["all","video","image","archive","document","other"] as DownloadFilter[]).map(t => (
                <button
                  key={t}
                  className={`dl-filter-btn${filter === t ? " active" : ""}`}
                  onClick={() => setFilter(t)}
                >
                  {t === "all" ? "All" : TYPE_ICON[t]} {t}
                </button>
              ))}
            </div>
            <select className="dl-sort-sel" value={sort} onChange={e => setSort(e.target.value as SortKey)}>
              <option value="size">Size ↓</option>
              <option value="name">Name</option>
              <option value="date">Date</option>
            </select>
          </div>

          {filtered.map(f => (
            <div key={f.path} className="item-row">
              <input type="checkbox" className="item-cb"
                checked={selected.has(f.path)}
                onChange={e => onToggle(f.path, e.target.checked)} />
              <span className="dl-type-icon">{TYPE_ICON[f.file_type] ?? "📎"}</span>
              <div className="item-body">
                <div className="item-name">{f.name}</div>
                <div className="item-path">{shortPath(f.path)}</div>
              </div>
              <div className="item-right">
                <span className="item-size">{fmt(f.size)}</span>
                {f.last_modified && <span className="item-date">{f.last_modified}</span>}
                <button className="item-finder-btn" title="Show in Finder" onClick={() => onFinder(f.path)}>⬡</button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ── Generic expandable cache section ───────────────────────────────────────

function CacheSection({
  icon, label, desc, items, selected, onToggle, onToggleAll, onFinder, defaultOpen = false,
}: {
  icon: string;
  label: string;
  desc: string;
  items: CleanableEntry[];
  selected: Set<string>;
  onToggle: (id: string, checked: boolean) => void;
  onToggleAll: (ids: string[], checked: boolean) => void;
  onFinder: (path: string) => void;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  if (items.length === 0) return null;
  const total = items.reduce((s, e) => s + e.size, 0);
  const sel = items.filter(e => selected.has(e.id));
  const selSize = sel.reduce((s, e) => s + e.size, 0);
  const allSel = sel.length === items.length;

  return (
    <div className={`category-row${open ? " expanded" : ""}`}>
      <div className="category-row-header">
        <input type="checkbox" className="cat-checkbox"
          checked={allSel}
          ref={el => { if (el) el.indeterminate = sel.length > 0 && !allSel; }}
          onChange={e => onToggleAll(items.map(i => i.id), e.target.checked)}
          onClick={ev => ev.stopPropagation()} />
        <span className="cat-icon">{icon}</span>
        <div className="cat-info" onClick={() => setOpen(o => !o)}>
          <div className="cat-name">{label}
            {sel.length > 0 && <span className="cat-count"> {sel.length}/{items.length} selected</span>}
          </div>
          <div className="cat-desc">{desc}</div>
        </div>
        <div className="cat-meta" onClick={() => setOpen(o => !o)}>
          {selSize > 0 && selSize !== total
            ? <div><div className="cat-size">{fmt(selSize)}</div><div className="cat-size-selected">/ {fmt(total)}</div></div>
            : <div className="cat-size">{fmt(total)}</div>}
          <span className={`cat-chevron${open ? " open" : ""}`}>▾</span>
        </div>
      </div>
      {open && (
        <div className="item-list">
          {[...items].sort((a, b) => b.size - a.size).map(item => (
            <div key={item.id} className="item-row">
              <input type="checkbox" className="item-cb"
                checked={selected.has(item.id)}
                onChange={e => onToggle(item.id, e.target.checked)} />
              <div className="item-body">
                <div className="item-name">{item.label}</div>
                <div className="item-path">{shortPath(item.path)}</div>
              </div>
              <div className="item-right">
                <span className="item-size">{fmt(item.size)}</span>
                <button className="item-finder-btn" title="Show in Finder" onClick={() => onFinder(item.path)}>⬡</button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ── Main page ──────────────────────────────────────────────────────────────

export function UserCleanPage() {
  const [state, setState] = useState<"idle"|"scanning"|"done"|"error">("idle");
  const [result, setResult] = useState<UserScanResult | null>(null);
  const [err, setErr] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [runningApps, setRunningApps] = useState<string[]>([]);
  const [dryRun, setDryRun] = useState(true);
  const [execState, setExecState] = useState<"idle"|"running"|"done"|"error">("idle");
  const [report, setReport] = useState<ExecReport | null>(null);
  const [showConfirm, setShowConfirm] = useState(false);
  const [trashFreed, setTrashFreed] = useState<number | null>(null);
  const [emptyingTrash, setEmptyingTrash] = useState(false);

  useEffect(() => {
    loadSettings().then(s => setDryRun(s.default_dry_run));
    doScan();
  }, []);

  async function doScan() {
    setState("scanning");
    setSelected(new Set()); setResult(null);
    try {
      const [r, running] = await Promise.all([
        api.scanUser(),
        api.getRunningApps().catch(() => [] as string[]),
      ]);
      setResult(r);
      setRunningApps(running);
      setState("done");
      markScanned("user");

      // Auto-select mail downloads + only caches of browsers that are CLOSED.
      // Cleaning a running browser's cache risks corrupting its active state.
      const autoSel = new Set<string>();
      for (const e of r.mail_downloads) autoSel.add(e.id);
      for (const e of r.browser_caches) {
        if (!cacheOwnerRunning(e, running)) autoSel.add(e.id);
      }
      setSelected(autoSel);
    } catch (e) { setErr(String(e)); setState("error"); }
  }

  function cacheOwnerRunning(entry: CleanableEntry, running: string[]): boolean {
    return BROWSER_PROCS.some(([fragment, proc]) =>
      entry.path.includes(fragment) && running.includes(proc));
  }

  /** Running browsers that hold caches found in this scan, with the bytes blocked. */
  const blockers = useMemo(() => {
    if (!result) return { names: [] as string[], bytes: 0 };
    const names = new Set<string>();
    let bytes = 0;
    for (const e of result.browser_caches) {
      for (const [fragment, proc] of BROWSER_PROCS) {
        if (e.path.includes(fragment) && runningApps.includes(proc)) {
          if (!names.has(proc)) names.add(proc);
          bytes += e.size;
          break;
        }
      }
    }
    return { names: [...names], bytes };
  }, [result, runningApps]);

  function toggle(id: string, checked: boolean) {
    setSelected(prev => { const n = new Set(prev); checked ? n.add(id) : n.delete(id); return n; });
  }
  function toggleAll(ids: string[], checked: boolean) {
    setSelected(prev => { const n = new Set(prev); ids.forEach(id => checked ? n.add(id) : n.delete(id)); return n; });
  }

  const allItems = useMemo(() => result ? [
    ...result.downloads.map(f => ({ id: f.path, path: f.path, size: f.size })),
    ...(result.installers ?? []).map(f => ({ id: f.path, path: f.path, size: f.size })),
    ...result.browser_caches.map(e => ({ id: e.id, path: e.path, size: e.size })),
    ...result.mail_downloads.map(e => ({ id: e.id, path: e.path, size: e.size })),
    ...result.ios_photo_cache.map(e => ({ id: e.id, path: e.path, size: e.size })),
  ] : [], [result]);

  const selItems = allItems.filter(i => selected.has(i.id));
  const selBytes = selItems.reduce((s, i) => s + i.size, 0);

  async function doClean() {
    setShowConfirm(false); setExecState("running"); setTrashFreed(null);
    try {
      const r = await api.execute(
        selItems.map(i => ({ id: i.id, path: i.path, action_type: "clean" as const, size: i.size })),
        dryRun,
      );
      setReport(r);
      if (!dryRun) setTrashFreed(await maybeEmptyTrash());
      setExecState("done");
    } catch (e) { setErr(String(e)); setExecState("error"); }
  }

  async function doEmptyTrash() {
    setEmptyingTrash(true);
    try {
      await api.emptyTrash();
      await doScan(); // refresh trash size
    } catch (e) { setErr(String(e)); }
    finally { setEmptyingTrash(false); }
  }

  if (state === "scanning") return <div className="scan-progress"><div className="spinner" /><h2>Scanning user files…</h2><p>Downloads, browser caches, Mail, Photos.</p></div>;
  if (state === "error") return <div className="empty-state"><div className="empty-icon">⚠️</div><h2>Scan failed</h2><pre className="error-pre">{err}</pre><button className="btn-primary" onClick={doScan}>Retry</button></div>;
  if (!result) return <div className="empty-state"><div className="empty-icon">👤</div><h2>User Cleaner</h2><button className="btn-primary" onClick={doScan}>Scan</button></div>;

  return (
    <>
      <div className="scan-summary-bar">
        <span className="scan-summary-total">Total: <strong>{fmt(result.total)}</strong></span>
        {result.trash_size > 0 && (
          <span className="trash-size-badge">🗑 Trash: {fmt(result.trash_size)}</span>
        )}
        <button className="btn-secondary" onClick={doScan}>Rescan</button>
      </div>

      {/* Running browser warning — mirrors "Close X to clean another N GB" */}
      {blockers.names.length > 0 && (
        <div className="blocker-banner">
          ⚠️ Close <strong>{blockers.names.join(", ")}</strong> to safely clean
          another <strong>{fmt(blockers.bytes)}</strong> of browser caches.
          Their caches were not auto-selected.
        </div>
      )}

      <div className="category-list">
        <DownloadsSection files={result.downloads} selected={selected} onToggle={toggle} onToggleAll={toggleAll} onFinder={p => api.openInFinder(p)} />
        <CacheSection icon="📦" label="Installer Files" desc=".dmg / .pkg / .iso / .xip — already installed? Safe to remove."
          items={(result.installers ?? []).map(f => ({
            id: f.path, path: f.path, label: f.name, size: f.size, last_modified: f.last_modified,
          }))}
          selected={selected} onToggle={toggle} onToggleAll={toggleAll} onFinder={p => api.openInFinder(p)} />
        <CacheSection icon="🌐" label="Browser Caches" desc="Chrome, Safari, Firefox, Edge and others"
          items={result.browser_caches} selected={selected} onToggle={toggle} onToggleAll={toggleAll} onFinder={p => api.openInFinder(p)} />
        <CacheSection icon="📧" label="Mail Downloads" desc="Downloaded email attachments — re-download from Mail"
          items={result.mail_downloads} selected={selected} onToggle={toggle} onToggleAll={toggleAll} onFinder={p => api.openInFinder(p)} />
        <CacheSection icon="📷" label="iOS Photo Cache" desc="Photo conversion and iCloud caches"
          items={result.ios_photo_cache} selected={selected} onToggle={toggle} onToggleAll={toggleAll} onFinder={p => api.openInFinder(p)} />

        {/* ── Trash bin ── */}
        <div className="category-row">
          <div className="category-row-header">
            <span className="cat-checkbox" style={{ width: 15 }} />
            <span className="cat-icon">🗑</span>
            <div className="cat-info">
              <div className="cat-name">Trash Bin</div>
              <div className="cat-desc">Permanently erase already-trashed files to reclaim the space.</div>
            </div>
            <div className="cat-meta">
              <div className="cat-size">{fmt(result.trash_size)}</div>
              <button className="btn-danger" style={{ padding: "5px 14px", fontSize: "0.7rem" }}
                disabled={emptyingTrash || result.trash_size === 0}
                onClick={doEmptyTrash}>
                {emptyingTrash ? "Emptying…" : "Empty Trash"}
              </button>
            </div>
          </div>
        </div>
      </div>

      <div className="action-bar">
        <div className="action-bar-left">
          <span className="action-bar-selected">{selItems.length}/{allItems.length}</span> items selected
        </div>
        <div className="action-bar-right">
          <label className="dry-run-check">
            <input type="checkbox" checked={dryRun} onChange={e => setDryRun(e.target.checked)} />
            {dryRun ? "Preview only" : "Live mode"}
          </label>
          <button className="btn-clean"
            disabled={selItems.length === 0 || execState === "running"}
            onClick={() => dryRun ? doClean() : setShowConfirm(true)}>
            {execState === "running" ? "Cleaning…" : dryRun ? `Preview · ${fmt(selBytes)}` : `Move to Trash · ${fmt(selBytes)}`}
          </button>
        </div>
      </div>

      {showConfirm && (
        <div className="confirm-overlay"><div className="confirm-card">
          <div className="confirm-title">⚠️ Confirm</div>
          <div className="confirm-body">{selItems.length} items (~{fmt(selBytes)}) will be moved to Trash.</div>
          <div className="confirm-actions">
            <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
            <button className="btn-danger" onClick={doClean}>Move to Trash</button>
          </div>
        </div></div>
      )}

      {(execState === "done" || execState === "error") && (
        <div className="exec-overlay"><div className="exec-card">
          <div className="exec-card-title">{execState === "done" ? (dryRun ? "Preview complete" : "Done!") : "Error"}</div>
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
        </div></div>
      )}
    </>
  );
}
