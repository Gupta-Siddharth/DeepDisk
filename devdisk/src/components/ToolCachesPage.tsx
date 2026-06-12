/// Dev Cache Flush center — npm, nvm, bun, pip, brew, go, docker and friends.
/// Each row runs the tool's OFFICIAL cache-clean command (safest possible
/// flush); dir-only caches are moved to Trash via the guarded pipeline.

import { useState, useEffect } from "react";
import { api } from "../lib/api";
import type { FlushResult, ToolCache } from "../lib/types";
import { fmt, shortPath } from "../lib/format";
import { markScanned } from "../lib/lastScan";

type RowState = { running: boolean; result?: FlushResult; error?: string };

export function ToolCachesPage({ onToast }: { onToast: (msg: string) => void }) {
  const [state, setState] = useState<"loading"|"done"|"error">("loading");
  const [tools, setTools] = useState<ToolCache[]>([]);
  const [err, setErr] = useState("");
  const [rows, setRows] = useState<Record<string, RowState>>({});
  const [flushingAll, setFlushingAll] = useState(false);
  const [showConfirmAll, setShowConfirmAll] = useState(false);

  useEffect(() => { load(); }, []);

  async function load() {
    setState("loading");
    try {
      const list = await api.listToolCaches();
      setTools(list);
      setState("done");
      markScanned("system");
    } catch (e) { setErr(String(e)); setState("error"); }
  }

  async function flushOne(id: string): Promise<number> {
    setRows(p => ({ ...p, [id]: { running: true } }));
    try {
      const r = await api.flushToolCache(id);
      setRows(p => ({ ...p, [id]: { running: false, result: r } }));
      // Update the size in place
      setTools(prev => prev.map(t =>
        t.id === id ? { ...t, cache_size: Math.max(t.cache_size - r.freed_bytes, 0) } : t));
      return r.ok ? r.freed_bytes : 0;
    } catch (e) {
      setRows(p => ({ ...p, [id]: { running: false, error: String(e) } }));
      return 0;
    }
  }

  async function flushAll() {
    setShowConfirmAll(false);
    setFlushingAll(true);
    let freed = 0;
    // Sequential — parallel npm+yarn+pnpm could fight over node/network
    for (const t of tools) {
      if (t.cache_size > 0 || t.method === "command") {
        freed += await flushOne(t.id);
      }
    }
    setFlushingAll(false);
    onToast(`✓ All caches flushed — ${fmt(freed)} freed`);
  }

  const total = tools.reduce((s, t) => s + t.cache_size, 0);

  if (state === "loading") return (
    <div className="scan-progress"><div className="spinner" />
      <h2>Detecting tool caches…</h2>
      <p>Sizing npm, pip, brew, gradle, docker and friends.</p></div>
  );
  if (state === "error") return (
    <div className="empty-state"><div className="empty-icon">⚠️</div>
      <pre className="error-pre">{err}</pre>
      <button className="btn-primary" onClick={load}>Retry</button></div>
  );

  return (
    <>
      <div className="scan-summary-bar">
        <span className="scan-summary-total">
          {tools.length} tools detected · <strong>{fmt(total)}</strong> in caches
        </span>
        <div style={{ display: "flex", gap: 8 }}>
          <button className="btn-secondary" onClick={load} disabled={flushingAll}>Rescan</button>
          <button className="btn-clean" style={{ padding: "7px 16px" }}
            disabled={flushingAll || total === 0}
            onClick={() => setShowConfirmAll(true)}>
            {flushingAll ? "Flushing…" : `Flush All · ${fmt(total)}`}
          </button>
        </div>
      </div>

      <div className="toolcache-list">
        {tools.map(t => {
          const row = rows[t.id];
          return (
            <div key={t.id} className="toolcache-row">
              <span className="toolcache-icon">{t.icon}</span>
              <div className="toolcache-info">
                <div className="toolcache-name">
                  {t.name}
                  <span className={`toolcache-method ${t.method}`}>
                    {t.method === "command" ? "official clean" : "→ Trash"}
                  </span>
                </div>
                <div className="toolcache-detail">
                  {t.action_label}
                  {t.cache_path && <> · {shortPath(t.cache_path)}</>}
                </div>
                {row?.result && (
                  <div className={`toolcache-result ${row.result.ok ? "ok" : "fail"}`}>
                    {row.result.ok
                      ? <>✓ Flushed{row.result.freed_bytes > 0 && <> — {fmt(row.result.freed_bytes)} freed</>}</>
                      : <>✗ {row.result.output.split("\n").slice(-1)[0]}</>}
                  </div>
                )}
                {row?.error && <div className="toolcache-result fail">✗ {row.error}</div>}
              </div>
              <span className="toolcache-size">{t.cache_size > 0 ? fmt(t.cache_size) : "—"}</span>
              <button className="btn-secondary toolcache-btn"
                disabled={row?.running || flushingAll}
                onClick={() => flushOne(t.id)}>
                {row?.running ? "…" : "Flush"}
              </button>
            </div>
          );
        })}
        {tools.length === 0 && (
          <div className="empty-state"><div className="empty-icon">✨</div>
            <h2>No tool caches found</h2></div>
        )}
      </div>

      {showConfirmAll && (
        <div className="confirm-overlay"><div className="confirm-card">
          <div className="confirm-title">⚠️ Flush all tool caches</div>
          <div className="confirm-body">
            Runs every tool's official cache-clean command and trashes plain cache
            dirs (~{fmt(total)}). Caches rebuild on next use — first builds/installs
            will be slower and may re-download.
          </div>
          <div className="confirm-actions">
            <button className="btn-secondary" onClick={() => setShowConfirmAll(false)}>Cancel</button>
            <button className="btn-danger" onClick={flushAll}>Flush All</button>
          </div>
        </div></div>
      )}
    </>
  );
}
