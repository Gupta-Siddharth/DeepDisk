/// Disk Space Analyzer — CSS treemap visualization with drill-down.
/// Maps to §2, §5 (sunburst chart, folder size navigator, Show in Finder).

import { useState, useEffect, useMemo } from "react";
import { api } from "../lib/api";
import type { DiskTreeNode } from "../lib/types";
import { fmt, shortPath } from "../lib/format";
import { markScanned } from "../lib/lastScan";
import { loadSettings, maybeEmptyTrash } from "../lib/settings";
import { RootPicker } from "./RootPicker";

// ── Color palette for treemap tiles (cycles) ───────────────────────────────
const TILE_COLORS = [
  "#4a3328", "#1e3b2f", "#3b1e4f", "#3b2a1e", "#1e3535",
  "#2d1e3b", "#1e2d3b", "#3b3b1e", "#2a3b1e", "#3b1e1e",
];

function tileColor(idx: number, depth: number) {
  const base = TILE_COLORS[idx % TILE_COLORS.length];
  // Slightly lighter for deeper nodes
  return depth > 0 ? base + "cc" : base;
}

// ── Treemap ────────────────────────────────────────────────────────────────

interface TreemapProps {
  node: DiskTreeNode;
  onDrill: (node: DiskTreeNode) => void;
}

function Treemap({ node, onDrill }: TreemapProps) {
  if (!node.children || node.children.length === 0) return null;

  const total = node.children.reduce((s, c) => s + c.size, 0) || 1;

  return (
    <div className="treemap-container">
      {node.children.map((child, idx) => {
        const pct = (child.size / total) * 100;
        if (pct < 0.5) return null; // skip tiny tiles
        return (
          <div
            key={child.path}
            className={`treemap-tile${child.is_dir ? " dir" : ""}`}
            style={{
              width: `${Math.max(pct, 2)}%`,
              background: tileColor(idx, 0),
              flex: `0 0 ${Math.max(pct, 2)}%`,
            }}
            onClick={() => child.is_dir ? onDrill(child) : api.openInFinder(child.path)}
            title={`${child.name}\n${fmt(child.size)}`}
          >
            <div className="treemap-tile-name">{child.name}</div>
            <div className="treemap-tile-size">{fmt(child.size)}</div>
            {pct > 5 && (
              <div className="treemap-tile-pct">{pct.toFixed(0)}%</div>
            )}
          </div>
        );
      })}
    </div>
  );
}

// ── Sunburst view (DaisyDisk-style) ────────────────────────────────────────

const TAU = Math.PI * 2;

function arcPath(cx: number, cy: number, r0: number, r1: number, a0: number, a1: number): string {
  // Clamp to avoid full-circle arc rendering glitches
  if (a1 - a0 >= TAU - 0.0001) a1 = a0 + TAU - 0.0001;
  const large = a1 - a0 > Math.PI ? 1 : 0;
  const x0o = cx + r1 * Math.cos(a0), y0o = cy + r1 * Math.sin(a0);
  const x1o = cx + r1 * Math.cos(a1), y1o = cy + r1 * Math.sin(a1);
  const x0i = cx + r0 * Math.cos(a1), y0i = cy + r0 * Math.sin(a1);
  const x1i = cx + r0 * Math.cos(a0), y1i = cy + r0 * Math.sin(a0);
  return [
    `M ${x0o} ${y0o}`,
    `A ${r1} ${r1} 0 ${large} 1 ${x1o} ${y1o}`,
    `L ${x0i} ${y0i}`,
    `A ${r0} ${r0} 0 ${large} 0 ${x1i} ${y1i}`,
    "Z",
  ].join(" ");
}

function hue(i: number, n: number): string {
  return `hsl(${Math.round((i / Math.max(n, 1)) * 330)}, 78%, 55%)`;
}
function hueDim(i: number, n: number): string {
  return `hsl(${Math.round((i / Math.max(n, 1)) * 330)}, 65%, 42%)`;
}

function Sunburst({ node, onDrill }: { node: DiskTreeNode; onDrill: (n: DiskTreeNode) => void }) {
  const [hover, setHover] = useState<DiskTreeNode | null>(null);
  const size = 420, cx = size / 2, cy = size / 2;
  const total = node.children.reduce((s, c) => s + c.size, 0) || 1;
  const start = -Math.PI / 2; // 12 o'clock

  let angle = start;
  const inner: Array<{ n: DiskTreeNode; a0: number; a1: number; i: number }> = [];
  node.children.forEach((c, i) => {
    const span = (c.size / total) * TAU;
    if (span > 0.008) inner.push({ n: c, a0: angle, a1: angle + span, i });
    angle += span;
  });

  const active = hover ?? node;

  return (
    <div className="sunburst-wrap">
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`}>
        {/* Outer ring — grandchildren, subdividing each child's span honestly:
            unenumerated remainder of a folder stays unpainted */}
        {inner.map(seg => {
          const kids = seg.n.children ?? [];
          if (kids.length === 0) return null;
          let a = seg.a0;
          const span = seg.a1 - seg.a0;
          return kids.map((k, ki) => {
            const frac = seg.n.size > 0 ? k.size / seg.n.size : 0;
            const kSpan = Math.min(frac * span, seg.a1 - a);
            if (kSpan < 0.006) return null;
            const path = arcPath(cx, cy, 132, 178, a, a + kSpan);
            a += kSpan;
            return (
              <path key={`${seg.n.path}-${k.path}-${ki}`} d={path}
                fill={hueDim(seg.i, inner.length)}
                stroke="#1f1e1d" strokeWidth={1}
                style={{ cursor: k.is_dir ? "pointer" : "default", opacity: hover && hover !== k ? 0.45 : 1 }}
                onMouseEnter={() => setHover(k)}
                onMouseLeave={() => setHover(null)}
                onClick={() => k.is_dir ? onDrill(k) : api.openInFinder(k.path)}>
                <title>{`${k.name} — ${fmt(k.size)}`}</title>
              </path>
            );
          });
        })}

        {/* Inner ring — direct children */}
        {inner.map(seg => (
          <path key={seg.n.path}
            d={arcPath(cx, cy, 78, 128, seg.a0, seg.a1)}
            fill={hue(seg.i, inner.length)}
            stroke="#1f1e1d" strokeWidth={1.5}
            style={{ cursor: seg.n.is_dir ? "pointer" : "default", opacity: hover && hover !== seg.n ? 0.45 : 1 }}
            onMouseEnter={() => setHover(seg.n)}
            onMouseLeave={() => setHover(null)}
            onClick={() => seg.n.is_dir ? onDrill(seg.n) : api.openInFinder(seg.n.path)}>
            <title>{`${seg.n.name} — ${fmt(seg.n.size)}`}</title>
          </path>
        ))}

        {/* Center hub */}
        <circle cx={cx} cy={cy} r={72} fill="#4a3328" stroke="#d97757" strokeWidth={2} />
        <text x={cx} y={cy - 6} textAnchor="middle" fill="#faf9f5"
          fontSize="14" fontWeight="700">
          {(active.name || "/").slice(0, 14)}
        </text>
        <text x={cx} y={cy + 14} textAnchor="middle" fill="#e8a387" fontSize="12">
          {fmt(active.size)}
        </text>
      </svg>

      {/* Legend */}
      <div className="sunburst-legend">
        {inner.slice(0, 14).map(seg => (
          <div key={seg.n.path} className="sunburst-legend-row"
            onMouseEnter={() => setHover(seg.n)} onMouseLeave={() => setHover(null)}
            onClick={() => seg.n.is_dir && onDrill(seg.n)}>
            <span className="sunburst-dot" style={{ background: hue(seg.i, inner.length) }} />
            <span className="sunburst-legend-name">{seg.n.name}</span>
            <span className="sunburst-legend-size">{fmt(seg.n.size)}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

// ── Miller columns view (Finder-style) ─────────────────────────────────────

function ColumnsView({
  breadcrumb, onPick, checked, onCheck,
}: {
  breadcrumb: DiskTreeNode[];
  onPick: (levelIdx: number, child: DiskTreeNode) => void;
  checked: Record<string, number>;
  onCheck: (path: string, size: number, on: boolean) => void;
}) {
  return (
    <div className="miller-columns">
      {breadcrumb.map((node, idx) => {
        const selectedPath = breadcrumb[idx + 1]?.path;
        const children = [...node.children].sort((a, b) => b.size - a.size);
        if (children.length === 0) return null;
        const top = children[0]?.size || 1;
        return (
          <div key={node.path} className="miller-col">
            <div className="miller-col-title">{node.name || "/"}</div>
            {children.map(c => (
              <div key={c.path}
                className={`miller-row${selectedPath === c.path ? " selected" : ""}${checked[c.path] !== undefined ? " checked" : ""}`}
                onClick={() => c.is_dir ? onPick(idx, c) : api.openInFinder(c.path)}>
                <input type="checkbox" className="item-cb"
                  checked={checked[c.path] !== undefined}
                  onClick={e => e.stopPropagation()}
                  onChange={e => onCheck(c.path, c.size, e.target.checked)} />
                <span className="miller-icon">{c.is_dir ? "📁" : "📄"}</span>
                <div className="miller-row-main">
                  <div className="miller-row-top">
                    <span className="miller-name">{c.name}</span>
                    <span className="miller-size">{fmt(c.size)}</span>
                  </div>
                  <div className="miller-bar-track">
                    <div className="miller-bar-fill" style={{ width: `${Math.min((c.size / top) * 100, 100)}%` }} />
                  </div>
                </div>
                {c.is_dir && <span className="miller-chevron">›</span>}
              </div>
            ))}
          </div>
        );
      })}
    </div>
  );
}

// ── List view ──────────────────────────────────────────────────────────────

function ListView({ node, onDrill, checked, onCheck }: {
  node: DiskTreeNode;
  onDrill: (n: DiskTreeNode) => void;
  checked: Record<string, number>;
  onCheck: (path: string, size: number, on: boolean) => void;
}) {
  const total = node.size || 1;
  return (
    <div className="dsa-list">
      {node.children.map(child => {
        const pct = (child.size / total) * 100;
        return (
          <div key={child.path} className="dsa-row"
            onClick={() => child.is_dir ? onDrill(child) : api.openInFinder(child.path)}>
            <input type="checkbox" className="item-cb"
              checked={checked[child.path] !== undefined}
              onClick={e => e.stopPropagation()}
              onChange={e => onCheck(child.path, child.size, e.target.checked)} />
            <span className="dsa-icon">{child.is_dir ? "📁" : "📄"}</span>
            <div className="dsa-row-info">
              <div className="dsa-row-name">{child.name}</div>
              <div className="dsa-row-bar-track">
                <div className="dsa-row-bar-fill" style={{ width: `${Math.min(pct, 100)}%` }} />
              </div>
            </div>
            <span className="dsa-row-pct">{pct.toFixed(1)}%</span>
            <span className="dsa-row-size">{fmt(child.size)}</span>
            {!child.is_dir && (
              <button className="item-finder-btn" title="Quick Look"
                onClick={e => { e.stopPropagation(); api.quickLook(child.path); }}>👁</button>
            )}
            <button className="item-finder-btn" title="Show in Finder"
              onClick={e => { e.stopPropagation(); api.openInFinder(child.path); }}>⬡</button>
          </div>
        );
      })}
    </div>
  );
}

// ── Main page ──────────────────────────────────────────────────────────────

export function DiskSpacePage() {
  const [scanState, setScanState] = useState<"idle"|"scanning"|"done"|"error">("idle");
  const [root, setRoot] = useState<DiskTreeNode | null>(null);
  const [err, setErr] = useState("");
  const [breadcrumb, setBreadcrumb] = useState<DiskTreeNode[]>([]);
  const [view, setView] = useState<"sunburst"|"map"|"columns"|"list">("sunburst");
  const [customRoot, setCustomRoot] = useState("~");
  // Checkbox selection: path → size (List + Columns views)
  const [checked, setChecked] = useState<Record<string, number>>({});
  const [showConfirm, setShowConfirm] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [removeMsg, setRemoveMsg] = useState("");

  useEffect(() => {
    loadSettings().then(s => setCustomRoot(s.scan_root || "~"));
  }, []);

  function onCheck(path: string, size: number, on: boolean) {
    setChecked(prev => {
      const next = { ...prev };
      if (on) next[path] = size; else delete next[path];
      return next;
    });
  }

  const checkedPaths = Object.keys(checked);
  const checkedBytes = Object.values(checked).reduce((s, v) => s + v, 0);

  async function removeChecked() {
    setShowConfirm(false);
    setRemoving(true);
    setRemoveMsg("");
    try {
      const r = await api.execute(
        checkedPaths.map(p => ({ id: p, path: p, action_type: "clean" as const, size: checked[p] })),
        false, // explicit confirm already given
      );
      await maybeEmptyTrash();
      setRemoveMsg(
        r.failed > 0
          ? `Trashed ${r.trashed}, ${r.failed} failed (protected or in use) — ${fmt(r.freed_bytes)} freed`
          : `✓ ${r.trashed} item(s) moved to Trash — ${fmt(r.freed_bytes)} freed`,
      );
      setChecked({});
      await doScan(); // refresh tree — sizes changed
    } catch (e) {
      setRemoveMsg(`✗ ${e}`);
    } finally { setRemoving(false); }
  }

  const [drilling, setDrilling] = useState(false);

  async function doScan(r: string = customRoot) {
    setScanState("scanning"); setRoot(null); setBreadcrumb([]);
    try {
      const node = await api.getDiskTree(r, 3);
      setRoot(node);
      setBreadcrumb([node]);
      setScanState("done");
      markScanned("disk-space");
    } catch (e) { setErr(String(e)); setScanState("error"); }
  }

  async function drillDown(node: DiskTreeNode) {
    // At the scan-depth boundary children are empty — re-fetch a deeper tree
    // rooted at this node instead of dead-ending.
    if (node.is_dir && node.children.length === 0) {
      setDrilling(true);
      try {
        const fresh = await api.getDiskTree(node.path, 3);
        setBreadcrumb(prev => [...prev, fresh]);
      } catch { /* unreadable dir — ignore */ }
      finally { setDrilling(false); }
      return;
    }
    setBreadcrumb(prev => [...prev, node]);
  }

  function drillTo(idx: number) {
    setBreadcrumb(prev => prev.slice(0, idx + 1));
  }

  /** Columns view: clicking a child at level idx replaces deeper columns. */
  async function pickColumn(levelIdx: number, child: DiskTreeNode) {
    setBreadcrumb(prev => prev.slice(0, levelIdx + 1));
    await drillDown(child);
  }

  const current = breadcrumb[breadcrumb.length - 1] ?? root;

  const sortedCurrent = useMemo<DiskTreeNode | null>(() => {
    if (!current) return null;
    return {
      ...current,
      children: [...current.children].sort((a, b) => b.size - a.size),
    };
  }, [current]);

  return (
    <>
      {/* ── Scan bar ── */}
      <div className="dsa-toolbar">
        <div style={{ flex: 1, minWidth: 0 }}>
          <RootPicker value={customRoot} onChange={setCustomRoot}
            onScan={r => doScan(r)} scanning={scanState === "scanning"} />
        </div>
        <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
          <button className={`dsa-view-btn${view === "sunburst" ? " active" : ""}`} onClick={() => setView("sunburst")}>🌈 Sunburst</button>
          <button className={`dsa-view-btn${view === "columns" ? " active" : ""}`} onClick={() => setView("columns")}>🗂 Columns</button>
          <button className={`dsa-view-btn${view === "map" ? " active" : ""}`} onClick={() => setView("map")}>🗺 Map</button>
          <button className={`dsa-view-btn${view === "list" ? " active" : ""}`} onClick={() => setView("list")}>📋 List</button>
          <button className="btn-primary" style={{ width: "auto", padding: "6px 18px" }}
            disabled={scanState === "scanning"} onClick={() => doScan()}>
            {scanState === "scanning" ? "Scanning…" : "Analyze"}
          </button>
        </div>
      </div>

      {scanState === "scanning" && (
        <div className="scan-progress">
          <div className="spinner" />
          <h2>Analyzing disk space…</h2>
          <p>Computing folder sizes for <code>{customRoot}</code></p>
        </div>
      )}
      {scanState === "error" && (
        <div className="empty-state"><div className="empty-icon">⚠️</div><h2>Error</h2>
          <pre className="error-pre">{err}</pre>
          <button className="btn-primary" onClick={() => doScan()}>Retry</button></div>
      )}

      {scanState === "idle" && (
        <div className="empty-state">
          <div className="empty-icon">📊</div>
          <h2>Disk Space Analyzer</h2>
          <p>Visual treemap showing which folders eat the most space. Click tiles to drill down.</p>
          <button className="btn-primary" onClick={() => doScan()}>Analyze Home Directory</button>
        </div>
      )}

      {scanState === "done" && sortedCurrent && (
        <>
          {/* ── Breadcrumb ── */}
          <div className="dsa-breadcrumb">
            {breadcrumb.map((node, idx) => (
              <span key={node.path}>
                {idx > 0 && <span className="dsa-bc-sep">›</span>}
                <button className={`dsa-bc-btn${idx === breadcrumb.length - 1 ? " active" : ""}`}
                  onClick={() => drillTo(idx)}>
                  {node.name || shortPath(node.path)}
                </button>
              </span>
            ))}
            <span className="dsa-bc-total">{fmt(sortedCurrent.size)}</span>
          </div>

          {drilling ? (
            <div className="scan-progress"><div className="spinner" /><p>Loading folder…</p></div>
          ) : view === "sunburst" ? (
            <Sunburst node={sortedCurrent} onDrill={drillDown} />
          ) : view === "columns" ? (
            <ColumnsView breadcrumb={breadcrumb} onPick={pickColumn}
              checked={checked} onCheck={onCheck} />
          ) : view === "map" ? (
            <Treemap node={sortedCurrent} onDrill={drillDown} />
          ) : (
            <ListView node={sortedCurrent} onDrill={drillDown}
              checked={checked} onCheck={onCheck} />
          )}

          {removeMsg && (
            <div className="dsa-remove-msg">{removeMsg}</div>
          )}

          {sortedCurrent.children.length === 0 && (
            <div className="empty-state" style={{ marginTop: 32 }}>
              <div className="empty-icon">📭</div>
              <p>No sub-folders to display at this level.</p>
            </div>
          )}

          {/* ── Selection action bar ── */}
          {checkedPaths.length > 0 && (
            <div className="action-bar">
              <div className="action-bar-left">
                <span className="action-bar-selected">{checkedPaths.length}</span> selected
                · {fmt(checkedBytes)}
                <button className="btn-link" style={{ marginLeft: 10 }}
                  onClick={() => setChecked({})}>Clear</button>
              </div>
              <div className="action-bar-right">
                <button className="btn-clean"
                  disabled={removing}
                  onClick={() => setShowConfirm(true)}>
                  {removing ? "Removing…" : `Move to Trash · ${fmt(checkedBytes)}`}
                </button>
              </div>
            </div>
          )}

          {showConfirm && (
            <div className="confirm-overlay"><div className="confirm-card">
              <div className="confirm-title">⚠️ Move to Trash</div>
              <div className="confirm-body">
                <strong>{checkedPaths.length} item(s)</strong> (~{fmt(checkedBytes)}) will be
                moved to Trash. System-critical paths are blocked automatically.
              </div>
              <div className="confirm-actions">
                <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
                <button className="btn-danger" onClick={removeChecked}>Move to Trash</button>
              </div>
            </div></div>
          )}
        </>
      )}
    </>
  );
}
