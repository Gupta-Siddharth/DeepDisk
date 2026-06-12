import { useState, useEffect, useRef, useMemo } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./lib/api";
import type {
  Action, AppEntry, ExecReport, HealthInfo, Inventory,
  RestoreEntry, SetupStatus, SystemStats, Verdict,
} from "./lib/types";
import { SystemCleanPage } from "./components/SystemCleanPage";
import { UserCleanPage } from "./components/UserCleanPage";
import { LargeFilesPage } from "./components/LargeFilesPage";
import { DuplicatesPage } from "./components/DuplicatesPage";
import { DiskSpacePage } from "./components/DiskSpacePage";
import { SettingsPage } from "./components/SettingsPage";
import { OptimizePage } from "./components/OptimizePage";
import { StatusPage } from "./components/StatusPage";
import { ToolCachesPage } from "./components/ToolCachesPage";
import { fmt, shortPath, timeAgo } from "./lib/format";
import { allLastScans, markScanned } from "./lib/lastScan";
import { loadSettings, maybeEmptyTrash, settings as settingsCache } from "./lib/settings";
import "./App.css";

// ── Category model ────────────────────────────────────────────────────────────

interface CleanItem {
  id: string;
  name: string;
  path: string;
  size: number;
  last_used?: string;
  safety: "safe" | "confirm" | "keep"; // default if no verdict
  verdict?: Verdict;
}

interface CleanCategory {
  id: string;
  icon: string;
  label: string;
  description: string;
  items: CleanItem[];
}

function buildCategories(inv: Inventory, verdicts: Verdict[]): CleanCategory[] {
  const vm = new Map(verdicts.map((v) => [v.id, v]));

  const item = (
    id: string,
    name: string,
    path: string,
    size: number,
    defaultSafety: "safe" | "confirm" | "keep",
    last_used?: string,
  ): CleanItem => {
    const v = vm.get(id);
    return {
      id, name, path, size, last_used,
      safety: v ? (v.safety as "safe" | "confirm" | "keep") : defaultSafety,
      verdict: v,
    };
  };

  return [
    {
      id: "dev-tools",
      icon: "⚙️",
      label: "Developer Tools",
      description: "Build caches, SDKs, language toolchains",
      // SAFETY: a toolchain root (.cargo, .rustup, .nvm, …) is NOT a cache.
      // Without an explicit AI verdict it must default to "confirm" — never
      // pre-checked for deletion. Only pure cache dirs default to "safe".
      items: inv.toolchains
        .filter((t) => !["model-weights", "config"].includes(t.marker ?? ""))
        .map((t) =>
          item(t.root, t.tool, t.root, t.size, t.marker === "cache" ? "safe" : "confirm", t.last_used),
        ),
    },
    {
      id: "app-caches",
      icon: "📦",
      label: "App Caches",
      description: "Application temporary files. Regenerated next launch.",
      items: inv.app_caches
        .filter((c) => !c.redownload_cost)
        .map((c) => item(c.root, c.name, c.root, c.size, "safe", c.last_used)),
    },
    {
      id: "ai-models",
      icon: "🤖",
      label: "AI & Models",
      description: "Local model weights — expensive to re-download.",
      items: inv.toolchains
        .filter((t) => t.marker === "model-weights")
        .map((t) => item(t.root, t.tool, t.root, t.size, "keep", t.last_used)),
    },
    {
      id: "projects",
      icon: "📁",
      label: "Project Artifacts",
      description: "node_modules, target/, dist/ — auto-regenerate.",
      items: inv.project_artifacts.map((p) =>
        item(p.path, p.marker ?? "artifact", p.path, p.size, "safe", p.last_modified),
      ),
    },
    {
      id: "orphans",
      icon: "👻",
      label: "Orphan Files",
      description: "Left behind by uninstalled apps.",
      items: inv.orphans.map((o) =>
        item(o.path, shortPath(o.path).split("/").pop() ?? "orphan", o.path, o.size, "confirm", o.last_modified),
      ),
    },
    {
      id: "unknown",
      icon: "❓",
      label: "Unknown Large Files",
      description: "Large files not matched by any known pattern.",
      items: inv.unknown
        .filter((u) => u.size >= 50_000_000)
        .map((u) =>
          item(u.path, shortPath(u.path).split("/").pop() ?? "file", u.path, u.size, "confirm", u.last_modified),
        ),
    },
  ].filter((cat) => cat.items.length > 0);
}

// Default selected IDs: all "safe" items
function defaultSelected(cats: CleanCategory[]): Set<string> {
  const ids = new Set<string>();
  for (const cat of cats) {
    for (const item of cat.items) {
      if (item.safety === "safe") ids.add(item.id);
    }
  }
  return ids;
}

// ── Sidebar ───────────────────────────────────────────────────────────────────

type Page =
  | "dashboard"
  | "smart-clean" | "dev-tools" | "app-caches" | "ai-models" | "projects" | "orphans"
  | "system" | "user" | "large-files" | "duplicates"
  | "apps" | "disk-space" | "history" | "optimize" | "settings" | "status"
  | "tool-caches";

interface SidebarProps {
  page: Page;
  onPage: (p: Page) => void;
  inventory: Inventory | null;
  systemStats: SystemStats | null;
  onScan: () => void;
  scanning: boolean;
}

function Sidebar({ page, onPage, inventory, systemStats, onScan, scanning }: SidebarProps) {
  function sizeOf(catId: string): number | null {
    if (!inventory) return null;
    switch (catId) {
      case "dev-tools":  return inventory.toolchains.filter(t => !["model-weights","config"].includes(t.marker??"")).reduce((s,t)=>s+t.size,0);
      case "app-caches": return inventory.app_caches.filter(c=>!c.redownload_cost).reduce((s,c)=>s+c.size,0);
      case "ai-models":  return inventory.toolchains.filter(t=>t.marker==="model-weights").reduce((s,t)=>s+t.size,0);
      case "projects":   return inventory.project_artifacts.reduce((s,p)=>s+p.size,0);
      case "orphans":    return inventory.orphans.reduce((s,o)=>s+o.size,0);
      default: return null;
    }
  }

  const totalSmartClean = inventory
    ? (sizeOf("dev-tools")??0)+(sizeOf("app-caches")??0)+(sizeOf("projects")??0)
    : null;

  const diskFreeLabel = systemStats?.volumes[0]
    ? fmt(systemStats.volumes[0].free)
    : null;

  const navItem = (id: Page, icon: string, label: string, badge?: string | null) => (
    <div className={`sidebar-item ${page===id?"active":""}`} onClick={()=>onPage(id)}>
      <span className="sidebar-item-icon">{icon}</span>
      <span className="sidebar-item-label">{label}</span>
      {badge && <span className="sidebar-size-badge">{badge}</span>}
    </div>
  );

  return (
    <aside className="sidebar">
      <div className="sidebar-logo">
        <div className="sidebar-logo-icon">💿</div>
        <span className="sidebar-logo-name">DevDisk</span>
      </div>

      {/* Disk free pill */}
      {diskFreeLabel && (
        <div className="sidebar-disk-pill">
          <div className="sidebar-disk-bar-track">
            <div className="sidebar-disk-bar-fill"
              style={{ width: `${Math.min(systemStats!.volumes[0].used_percent, 100)}%`,
                background: systemStats!.volumes[0].used_percent > 90 ? "#ef4444" : "#d97757" }} />
          </div>
          <div className="sidebar-disk-label">
            <span>{diskFreeLabel} free</span>
            <span>{systemStats!.volumes[0].used_percent.toFixed(0)}%</span>
          </div>
        </div>
      )}

      <div className="sidebar-section">
        {navItem("dashboard", "🏠", "Dashboard")}
      </div>

      <div className="sidebar-section">
        <div className="sidebar-section-label">Quick Cleanup</div>
        {navItem("system",      "🖥",  "System",      null)}
        {navItem("user",        "👤",  "User",        null)}
        {navItem("smart-clean", "⚡",  "Developer",   totalSmartClean ? fmt(totalSmartClean) : null)}
        {navItem("tool-caches", "🧰",  "Dev Caches",  null)}
      </div>

      <div className="sidebar-section">
        <div className="sidebar-section-label">Deep Removal</div>
        {navItem("large-files", "📄",  "Large Files", null)}
        {navItem("apps",        "💿",  "Applications",null)}
        {navItem("duplicates",  "🔍",  "Duplicates",  null)}
      </div>

      <div className="sidebar-section">
        <div className="sidebar-section-label">Analysis</div>
        {navItem("disk-space",  "📊",  "Disk Space",  null)}
        {navItem("status",      "📈",  "Status",      null)}
        {navItem("optimize",    "🚀",  "Optimize",    null)}
      </div>

      <div className="sidebar-section">
        <div className="sidebar-section-label">History</div>
        {navItem("history",     "📋",  "Cleanup Log", null)}
      </div>

      <div className="sidebar-section">
        {navItem("settings",    "⚙️",  "Settings",    null)}
      </div>

      <div className="sidebar-scan-btn">
        <button className="btn-scan" onClick={onScan} disabled={scanning}>
          {scanning ? "Scanning…" : "⚡ Smart Scan"}
        </button>
      </div>
    </aside>
  );
}

// ── Setup screen ──────────────────────────────────────────────────────────────

function SetupScreen({ onDone }: { onDone: () => void }) {
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [log, setLog] = useState<string[]>([]);
  const [working, setWorking] = useState(false);
  const [step, setStep] = useState("");
  const logRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const unsub = listen<string>("install-log", (e) => setLog((p) => [...p, e.payload]));
    api.checkSetup().then(setStatus).catch(() => {});
    return () => { unsub.then((f) => f()); };
  }, []);

  useEffect(() => {
    if (logRef.current) logRef.current.scrollTop = logRef.current.scrollHeight;
  }, [log]);

  async function runSetup() {
    setWorking(true); setLog([]);
    try {
      const s = await api.checkSetup(); setStatus(s);
      if (!s.homebrew_installed) { setStep("Install Homebrew first: brew.sh"); setWorking(false); return; }
      if (!s.mole_installed)     { setStep("Installing mole…");              await api.installMole(); }
      if (!s.ai_ready) {
        setStep("GPT engine missing — npm i -g @openai/codex && codex login (or set an OpenAI key in Settings)");
        setWorking(false); return;
      }
      setStep("");
      const updated = await api.checkSetup(); setStatus(updated);
      if (updated.all_ready) setTimeout(onDone, 600);
    } catch (e) { setLog((p) => [...p, `❌ ${e}`]); }
    finally { setWorking(false); setStep(""); }
  }

  const deps = status ? [
    { icon: "🍺", label: "Homebrew",         ok: status.homebrew_installed, detail: status.homebrew_path || "not found" },
    { icon: "🦠", label: "mole",             ok: status.mole_installed,     detail: status.mole_installed ? status.mole_version : "not installed" },
    { icon: "🧠", label: "GPT engine",       ok: status.ai_ready,           detail: status.ai_ready ? (status.codex_logged_in ? status.codex_detail : "OpenAI API key configured") : status.codex_detail },
    { icon: "🔒", label: "Full Disk Access", ok: status.full_disk_access,   detail: status.full_disk_access ? "granted" : "grant in System Settings" },
  ] : [];

  return (
    <div className="setup-fullscreen">
      <div className="setup-card">
        <div className="setup-globe">💿</div>
        <div className="setup-headline">Grant access to get started.</div>

        {deps.length > 0 && (
          <div className="setup-dep-list">
            {deps.map((d) => (
              <div key={d.label} className="setup-dep-row">
                <span className="setup-dep-icon">{d.icon}</span>
                <span className="setup-dep-label">{d.label}</span>
                <span className="setup-dep-detail">{d.detail}</span>
                <span className={`setup-dep-status ${d.ok ? "ok" : "fail"}`}>{d.ok ? "✓" : "✗"}</span>
              </div>
            ))}
          </div>
        )}

        {status && !status.full_disk_access && (
          <div className="setup-fda-note">
            <strong>Full Disk Access needed:</strong> System Settings → Privacy & Security
            → Full Disk Access → add DevDisk.app → re-open.
          </div>
        )}

        {log.length > 0 && (
          <div className="setup-log-box" ref={logRef}>
            {log.map((l, i) => <div key={i}>{l}</div>)}
          </div>
        )}

        {step && <div style={{ fontSize: "0.72rem", color: "#e8a387" }}>{step}</div>}

        {status?.all_ready ? (
          <button className="btn-primary" onClick={onDone}>Continue →</button>
        ) : status && !status.homebrew_installed ? (
          <div style={{ fontSize: "0.75rem", color: "#9b9990" }}>
            Install Homebrew first: <code style={{ color: "#e8a387" }}>brew.sh</code>
          </div>
        ) : (
          <button className="btn-primary" onClick={runSetup} disabled={working || !status}>
            {working ? "Installing…" : "Install missing dependencies"}
          </button>
        )}

        <button className="btn-link" onClick={() => api.checkSetup().then(setStatus).catch(() => {})}>
          Recheck
        </button>
      </div>
    </div>
  );
}

// ── Dashboard ─────────────────────────────────────────────────────────────────

function Dashboard({
  inventory, systemStats, health, onScan, scanning, onPurge, onEmptyTrash,
}: {
  inventory: Inventory | null;
  systemStats: SystemStats | null;
  health: HealthInfo | null;
  onScan: () => void;
  scanning: boolean;
  onPurge: () => void;
  onEmptyTrash: () => void;
}) {
  const vol = systemStats?.volumes[0] ?? inventory?.volumes[0];
  const mem = systemStats?.memory;
  const cpu = systemStats?.cpu_usage;
  const totalTools = inventory?.toolchains.reduce((s, t) => s + t.size, 0) ?? 0;
  const totalOrphans = inventory?.orphans.reduce((s, o) => s + o.size, 0) ?? 0;

  const healthColor = !health ? "#8a887e"
    : health.health_score >= 80 ? "#22c55e"
    : health.health_score >= 60 ? "#f59e0b"
    : "#ef4444";

  return (
    <div>
      {/* ── Health strip ── */}
      {health && (
        <div className="health-strip">
          <div className="health-score" style={{ borderColor: healthColor }}>
            <span className="health-score-num" style={{ color: healthColor }}>{health.health_score}</span>
            <span className="health-score-label">health</span>
          </div>
          <div className="health-info">
            <div className="health-msg">{health.health_msg || "System health"}</div>
            <div className="health-sub">
              Uptime {health.uptime}
              {health.swap_total > 0 && <> · Swap {fmt(health.swap_used)} / {fmt(health.swap_total)}</>}
            </div>
          </div>
          {health.trash_size > 0 && (
            <button className="btn-secondary" onClick={onEmptyTrash}>
              🗑 Empty Trash · {fmt(health.trash_size)}
            </button>
          )}
        </div>
      )}

      {/* ── Top 4 metric cards ── */}
      <div className="dashboard-grid-4">

        {/* Disk */}
        <div className="metric-card">
          <div className="metric-card-title">💾 Disk</div>
          {vol ? (
            <>
              <div className="metric-value">{fmt(vol.free)}</div>
              <div className="metric-sub">free on {vol.name}</div>
              <div className="disk-bar-container">
                <div className="disk-bar-track">
                  <div className="disk-bar-fill" style={{
                    width: `${Math.min(vol.used_percent, 100)}%`,
                    background: vol.used_percent > 90 ? "#ef4444" : vol.used_percent > 75 ? "#f59e0b" : "#d97757",
                  }} />
                </div>
                <div className="disk-bar-legend">
                  <span>{fmt(vol.total - vol.free)} used</span>
                  <span>{vol.used_percent.toFixed(0)}%</span>
                </div>
              </div>
            </>
          ) : (
            <div className="metric-value" style={{ fontSize: "0.8rem", color: "#8a887e" }}>—</div>
          )}
        </div>

        {/* Memory */}
        <div className="metric-card">
          <div className="metric-card-title">🧠 Memory</div>
          {mem ? (
            <>
              <div className="metric-value">{fmt(mem.available)}</div>
              <div className="metric-sub">available · {mem.used_percent.toFixed(0)}% used</div>
              <div className="disk-bar-container">
                <div className="disk-bar-track">
                  <div className="disk-bar-fill" style={{
                    width: `${Math.min(mem.used_percent, 100)}%`,
                    background: mem.used_percent > 85 ? "#ef4444" : mem.used_percent > 70 ? "#f59e0b" : "#d97757",
                  }} />
                </div>
                <div className="disk-bar-legend">
                  <span>{fmt(mem.used)} used</span>
                  <span>{fmt(mem.total)} total</span>
                </div>
              </div>
              <button className="metric-action-btn" onClick={onPurge}>Purge inactive</button>
            </>
          ) : (
            <div className="metric-value" style={{ fontSize: "0.8rem", color: "#8a887e" }}>—</div>
          )}
        </div>

        {/* CPU */}
        <div className="metric-card">
          <div className="metric-card-title">⚡ CPU</div>
          {cpu !== undefined && cpu !== null ? (
            <>
              <div className="metric-value">{cpu.toFixed(1)}%</div>
              <div className="metric-sub">total usage</div>
              <div className="disk-bar-container">
                <div className="disk-bar-track">
                  <div className="disk-bar-fill" style={{
                    width: `${Math.min(cpu, 100)}%`,
                    background: cpu > 80 ? "#ef4444" : cpu > 50 ? "#f59e0b" : "#22c55e",
                  }} />
                </div>
              </div>
            </>
          ) : (
            <div className="metric-value" style={{ fontSize: "0.8rem", color: "#8a887e" }}>—</div>
          )}
        </div>

        {/* Developer junk */}
        <div className="metric-card">
          <div className="metric-card-title">⚙️ Dev Junk</div>
          <div className="metric-value">{inventory ? fmt(totalTools) : "—"}</div>
          <div className="metric-sub">{inventory ? `${inventory.toolchains.length} toolchains · ${inventory.app_caches.length} caches` : "Run a scan"}</div>
          {inventory && <div className="metric-sub" style={{ marginTop: 4, color: "#f59e0b" }}>
            {fmt(totalOrphans)} in orphans
          </div>}
        </div>
      </div>

      {/* ── Action cards ── */}
      <div className="action-cards-grid">
        <div className="action-card">
          <div className="action-card-title">⚡ Developer Smart Clean</div>
          <div className="action-card-desc">AI-powered scan with GPT-5.5. Assigns safe / review / keep verdicts across all toolchains, caches, and project artifacts.</div>
          <button className="action-card-btn" onClick={onScan} disabled={scanning}>
            {scanning ? "Scanning…" : "⚡ Scan & Categorize"}
          </button>
        </div>
        <div className="action-card">
          <div className="action-card-title">🖥 System Cleaner</div>
          <div className="action-card-desc">Remove crash reports, Xcode DerivedData, iOS backups and temp files without touching your work.</div>
          <div style={{ fontSize: "0.72rem", color: "#db8a64" }}>→ use System in sidebar</div>
        </div>
        <div className="action-card">
          <div className="action-card-title">📄 Large Files</div>
          <div className="action-card-desc">Find top 100 files by size and top 100 oldest files. Filter by type: video, image, archive, document.</div>
          <div style={{ fontSize: "0.72rem", color: "#db8a64" }}>→ use Large Files in sidebar</div>
        </div>
        <div className="action-card">
          <div className="action-card-title">🔍 Duplicates</div>
          <div className="action-card-desc">MD5-based duplicate finder. Groups identical files by hash, keeps originals, moves extras to Trash.</div>
          <div style={{ fontSize: "0.72rem", color: "#db8a64" }}>→ use Duplicates in sidebar</div>
        </div>
        <div className="action-card">
          <div className="action-card-title">📊 Disk Analyzer</div>
          <div className="action-card-desc">Visual treemap of your folder sizes. Drill down through directories to find hidden space hogs.</div>
          <div style={{ fontSize: "0.72rem", color: "#db8a64" }}>→ use Disk Space in sidebar</div>
        </div>
        <div className="action-card">
          <div className="action-card-title">💿 App Uninstaller</div>
          <div className="action-card-desc">Deep-cleans app leftovers across all §5.1 scatter locations using AI classification.</div>
          <div style={{ fontSize: "0.72rem", color: "#db8a64" }}>→ use Applications in sidebar</div>
        </div>
      </div>

      {/* ── All volumes strip ── */}
      {systemStats && systemStats.volumes.length > 0 && (
        <div className="last-scan-section">
          <div className="last-scan-title">All Volumes</div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            {systemStats.volumes.map(v => (
              <div key={v.mount} className="metric-card" style={{ minWidth: 160, flex: "0 0 auto" }}>
                <div className="metric-card-title">{v.name}</div>
                <div className="metric-value" style={{ fontSize: "0.85rem" }}>{fmt(v.free)} free</div>
                <div className="disk-bar-track" style={{ marginTop: 6 }}>
                  <div className="disk-bar-fill" style={{
                    width: `${Math.min(v.used_percent, 100)}%`,
                    background: v.used_percent > 90 ? "#ef4444" : "#d97757",
                  }} />
                </div>
                <div style={{ fontSize: "0.68rem", color: "#8a887e", marginTop: 3 }}>{v.mount}</div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* ── Last scan dates per module ── */}
      <div className="last-scan-section">
        <div className="last-scan-title">Last Scan Dates</div>
        <div className="last-scan-items">
          {([
            ["smart-clean", "⚡", "Developer"],
            ["system",      "🖥", "System"],
            ["user",        "👤", "User"],
            ["large-files", "📄", "Large Files"],
            ["apps",        "💿", "Applications"],
            ["duplicates",  "🔍", "Duplicates"],
            ["disk-space",  "📊", "Disk Space"],
          ] as const).map(([id, icon, label]) => (
            <div key={id} className="last-scan-item">
              <div className="last-scan-item-label">{icon} {label}</div>
              <div className="last-scan-item-value" style={{ fontSize: "0.75rem" }}>
                {timeAgo(allLastScans()[id] ?? null)}
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* ── Last scan details ── */}
      {inventory && (
        <div className="last-scan-section">
          <div className="last-scan-title">Last Smart Scan</div>
          <div className="last-scan-items">
            {[
              { label: "Scanned at", value: new Date(inventory.scanned_at).toLocaleTimeString() },
              { label: "Apps",       value: `${inventory.apps.length}` },
              { label: "Toolchains", value: `${inventory.toolchains.length}` },
              { label: "App Caches", value: `${inventory.app_caches.length}` },
              { label: "Orphans",    value: `${inventory.orphans.length}` },
              { label: "Unknown",    value: `${inventory.unknown.length}` },
            ].map(item => (
              <div key={item.label} className="last-scan-item">
                <div className="last-scan-item-label">{item.label}</div>
                <div className="last-scan-item-value">{item.value}</div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

// ── Category cleaner (the "Ready to clean" accordion view) ────────────────────

interface CategoryCleanProps {
  categories: CleanCategory[];
  filterCatId?: string; // if set, show only that one category
  onRescan: () => void;
}

function CategoryClean({ categories, filterCatId, onRescan }: CategoryCleanProps) {
  const [selected, setSelected] = useState<Set<string>>(() => defaultSelected(categories));
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [dryRun, setDryRun] = useState(true);
  const [showConfirm, setShowConfirm] = useState(false);
  const [execState, setExecState] = useState<"idle" | "running" | "done" | "error">("idle");
  const [report, setReport] = useState<ExecReport | null>(null);
  const [execError, setExecError] = useState("");
  // Items already trashed in this session — hidden so they can't be re-cleaned
  const [removedIds, setRemovedIds] = useState<Set<string>>(new Set());
  // Item whose verdict-reason popover is open (ⓘ button)
  const [infoOpenId, setInfoOpenId] = useState<string | null>(null);

  const visible = useMemo(() => {
    const base = filterCatId ? categories.filter((c) => c.id === filterCatId) : categories;
    if (removedIds.size === 0) return base;
    return base
      .map((c) => ({ ...c, items: c.items.filter((i) => !removedIds.has(i.id)) }))
      .filter((c) => c.items.length > 0);
  }, [categories, filterCatId, removedIds]);

  // Re-apply defaults when categories change (new scan)
  useEffect(() => {
    setSelected(defaultSelected(categories));
    setRemovedIds(new Set());
  }, [categories]);

  // Apply user default for dry-run mode
  useEffect(() => {
    loadSettings().then(s => setDryRun(s.default_dry_run));
  }, []);

  const allItems = useMemo(() => visible.flatMap((c) => c.items), [visible]);
  const selectableItems = useMemo(() => allItems.filter((i) => i.safety !== "keep"), [allItems]);

  const selectedItems = useMemo(
    () => allItems.filter((i) => selected.has(i.id)),
    [allItems, selected],
  );
  const selectedBytes = useMemo(
    () => selectedItems.reduce((s, i) => s + i.size, 0),
    [selectedItems],
  );

  function toggleItem(id: string, checked: boolean) {
    setSelected((prev) => {
      const next = new Set(prev);
      checked ? next.add(id) : next.delete(id);
      return next;
    });
  }

  function toggleCategory(cat: CleanCategory, checked: boolean) {
    setSelected((prev) => {
      const next = new Set(prev);
      cat.items
        .filter((i) => i.safety !== "keep")
        .forEach((i) => (checked ? next.add(i.id) : next.delete(i.id)));
      return next;
    });
  }

  function catChecked(cat: CleanCategory): boolean {
    const sel = cat.items.filter((i) => selected.has(i.id)).length;
    return sel === cat.items.filter((i) => i.safety !== "keep").length && sel > 0;
  }
  function catIndeterminate(cat: CleanCategory): boolean {
    const sel = cat.items.filter((i) => selected.has(i.id)).length;
    const avail = cat.items.filter((i) => i.safety !== "keep").length;
    return sel > 0 && sel < avail;
  }

  async function handleClean() {
    setShowConfirm(false);
    setExecState("running");
    setReport(null);
    const actions: Action[] = selectedItems.map((i) => ({
      id: i.id, path: i.path, action_type: "clean", size: i.size,
    }));
    try {
      const r = await api.execute(actions, dryRun);
      setReport(r);
      setExecState("done");
      if (!dryRun) {
        await maybeEmptyTrash();
        // Hide the items we just trashed and deselect them
        const cleaned = new Set(selectedItems.map((i) => i.id));
        setRemovedIds((prev) => new Set([...prev, ...cleaned]));
        setSelected((prev) => {
          const next = new Set(prev);
          cleaned.forEach((id) => next.delete(id));
          return next;
        });
      }
    } catch (e) {
      setExecError(String(e));
      setExecState("error");
    }
  }

  if (visible.length === 0) {
    return (
      <div className="empty-state">
        <div className="empty-icon">🔍</div>
        <h2>Nothing found here</h2>
        <p>Run a scan first to populate this category.</p>
        <button className="btn-primary" onClick={onRescan}>Scan Now</button>
      </div>
    );
  }

  return (
    <>
      <div className="category-list">
        {visible.map((cat) => {
          const catSelected = cat.items.filter((i) => selected.has(i.id));
          const catSelectable = cat.items.filter((i) => i.safety !== "keep");
          const catTotalBytes = cat.items.reduce((s, i) => s + i.size, 0);
          const catSelectedBytes = catSelected.reduce((s, i) => s + i.size, 0);
          const isExpanded = expanded.has(cat.id);
          const checked = catChecked(cat);
          const indeterminate = catIndeterminate(cat);

          return (
            <div key={cat.id} className={`category-row ${isExpanded ? "expanded" : ""}`}>
              {/* ── Category header row ── */}
              <div className="category-row-header">
                <input
                  type="checkbox"
                  className="cat-checkbox"
                  checked={checked}
                  ref={(el) => { if (el) el.indeterminate = indeterminate; }}
                  onChange={(e) => toggleCategory(cat, e.target.checked)}
                  onClick={(e) => e.stopPropagation()}
                  disabled={catSelectable.length === 0}
                />

                <span className="cat-icon">{cat.icon}</span>

                <div
                  className="cat-info"
                  onClick={() => setExpanded((prev) => {
                    const next = new Set(prev);
                    next.has(cat.id) ? next.delete(cat.id) : next.add(cat.id);
                    return next;
                  })}
                >
                  <div className="cat-name">
                    {cat.label}
                    {catSelectable.length > 0 && (
                      <span className="cat-count">
                        {" "}{catSelected.length}/{cat.items.length} selected
                      </span>
                    )}
                  </div>
                  <div className="cat-desc">{cat.description}</div>
                </div>

                <div
                  className="cat-meta"
                  onClick={() => setExpanded((prev) => {
                    const next = new Set(prev);
                    next.has(cat.id) ? next.delete(cat.id) : next.add(cat.id);
                    return next;
                  })}
                >
                  <div>
                    {catSelected.length > 0 && catSelectedBytes !== catTotalBytes ? (
                      <>
                        <div className="cat-size">{fmt(catSelectedBytes)}</div>
                        <div className="cat-size-selected">/ {fmt(catTotalBytes)}</div>
                      </>
                    ) : (
                      <div className="cat-size">{fmt(catTotalBytes)}</div>
                    )}
                  </div>
                  <span className={`cat-chevron ${isExpanded ? "open" : ""}`}>▾</span>
                </div>
              </div>

              {/* ── Expanded item list ── */}
              {isExpanded && (
                <div className="item-list">
                  <div className="item-list-header">
                    <span style={{ fontSize: "0.7rem", color: "#807e74" }}>
                      {cat.items.length} items
                    </span>
                    <button className="item-sort">Sort by size ▾</button>
                  </div>
                  {[...cat.items].sort((a, b) => b.size - a.size).map((item) => (
                    <div key={item.id}>
                      <div className={`item-row ${item.safety === "keep" ? "keep" : ""}`}>
                        <input
                          type="checkbox"
                          className="item-cb"
                          checked={selected.has(item.id)}
                          onChange={(e) => toggleItem(item.id, e.target.checked)}
                          disabled={item.safety === "keep"}
                        />
                        <div className="item-body">
                          <div className="item-name">{item.name}</div>
                          <div className="item-path">{shortPath(item.path)}</div>
                        </div>
                        <div className="item-right">
                          <span className="item-size">{fmt(item.size)}</span>
                          <span className={`item-badge ${item.safety}`}>{item.safety}</span>
                          <button
                            className={`item-info-btn ${infoOpenId === item.id ? "open" : ""}`}
                            title="Why this verdict?"
                            onClick={() => setInfoOpenId((cur) => (cur === item.id ? null : item.id))}
                          >ⓘ</button>
                        </div>
                      </div>
                      {infoOpenId === item.id && (
                        <div className="item-verdict-info">
                          {item.verdict ? (
                            <>
                              <div className="item-verdict-reason">{item.verdict.reason || "No reason provided by the model."}</div>
                              <div className="item-verdict-meta">
                                <span>category: <strong>{item.verdict.category}</strong></span>
                                <span>confidence: <strong>{Math.round(item.verdict.confidence * 100)}%</strong></span>
                                {item.verdict.regen && <span>regenerate: <strong>{item.verdict.regen}</strong></span>}
                              </div>
                            </>
                          ) : (
                            <div className="item-verdict-reason">
                              The AI engines returned no verdict for this item, so the
                              conservative default ("{item.safety}") is applied. Check
                              Settings → AI Engine (Codex login / OpenAI key),
                              then rescan.
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* ── Action bar ── */}
      <div className="action-bar">
        <div className="action-bar-left">
          <span className="action-bar-selected">
            {selectedItems.length}/{selectableItems.length}
          </span>{" "}
          items selected
        </div>
        <div className="action-bar-right">
          <label className="dry-run-check">
            <input
              type="checkbox"
              checked={dryRun}
              onChange={(e) => setDryRun(e.target.checked)}
            />
            {dryRun ? "Preview only" : "Live mode"}
          </label>
          <button
            className="btn-clean"
            disabled={selectedItems.length === 0 || execState === "running"}
            onClick={() => dryRun ? handleClean() : setShowConfirm(true)}
          >
            {execState === "running"
              ? "Cleaning…"
              : dryRun
              ? `Preview · ${fmt(selectedBytes)}`
              : `Move to Trash · ${fmt(selectedBytes)}`}
          </button>
        </div>
      </div>

      {/* ── Confirm dialog ── */}
      {showConfirm && (
        <div className="confirm-overlay">
          <div className="confirm-card">
            <div className="confirm-title">⚠️ Confirm cleanup</div>
            <div className="confirm-body">
              <strong>{selectedItems.length} items</strong> (~{fmt(selectedBytes)}) will be moved
              to your Mac Trash. You can recover them later via Finder → Empty Trash.
            </div>
            <div className="confirm-actions">
              <button className="btn-secondary" onClick={() => setShowConfirm(false)}>Cancel</button>
              <button className="btn-danger" onClick={handleClean}>Move to Trash</button>
            </div>
          </div>
        </div>
      )}

      {/* ── Exec result overlay ── */}
      {(execState === "done" || execState === "error") && (
        <div className="exec-overlay">
          <div className="exec-card">
            <div className="exec-card-title">
              {execState === "done" ? (dryRun ? "Preview complete" : "Cleanup complete") : "Cleanup failed"}
            </div>
            {execState === "done" && report && (
              <>
                <div className="exec-card-stats">
                  <div className="exec-stat">
                    <span className="exec-stat-val">{report.trashed}</span>
                    <span className="exec-stat-label">{dryRun ? "would be trashed" : "moved to Trash"}</span>
                  </div>
                  <div className="exec-stat">
                    <span className="exec-stat-val">{fmt(report.freed_bytes)}</span>
                    <span className="exec-stat-label">{dryRun ? "would be reclaimed" : "reclaimed"}</span>
                  </div>
                  {report.skipped > 0 && (
                    <div className="exec-stat">
                      <span className="exec-stat-val">{report.skipped}</span>
                      <span className="exec-stat-label">skipped</span>
                    </div>
                  )}
                  {report.failed > 0 && (
                    <div className="exec-stat">
                      <span className="exec-stat-val warn">{report.failed}</span>
                      <span className="exec-stat-label">failed</span>
                    </div>
                  )}
                </div>
                {report.mole_output && (
                  <div className="exec-output-box">{report.mole_output}</div>
                )}
              </>
            )}
            {execState === "error" && (
              <div className="exec-output-box">{execError}</div>
            )}
            <div className="exec-card-actions">
              <button className="btn-secondary" onClick={() => { setExecState("idle"); setReport(null); }}>
                Done
              </button>
              {!dryRun && execState === "done" && (
                <button className="btn-secondary" onClick={onRescan}>Re-scan</button>
              )}
            </div>
          </div>
        </div>
      )}
    </>
  );
}

// ── Applications (uninstaller) page ──────────────────────────────────────────

function AppsPage({ apps }: { apps: AppEntry[] }) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<AppEntry | null>(null);
  const [planState, setPlanState] = useState<"idle"|"loading"|"ready"|"done"|"error">("idle");
  const [plan, setPlan] = useState<import("./lib/types").UninstallPlan | null>(null);
  const [dryRun, setDryRun] = useState(true);
  const [report, setReport] = useState<ExecReport | null>(null);
  const [err, setErr] = useState("");

  const filtered = apps.filter(
    (a) =>
      a.name.toLowerCase().includes(query.toLowerCase()) ||
      a.bundle_id.toLowerCase().includes(query.toLowerCase()),
  );

  async function pickApp(app: AppEntry) {
    setSelected(app); setPlanState("loading"); setPlan(null); setErr("");
    try {
      setPlan(await api.planUninstall(app.bundle_id));
      setPlanState("ready");
    } catch (e) { setErr(String(e)); setPlanState("error"); }
  }

  async function doUninstall() {
    if (!selected || !plan) return;
    setPlanState("loading");
    try {
      const r = await api.execute([{
        id: selected.bundle_id,
        path: selected.uninstall_name ?? selected.name,
        action_type: "uninstall",
        size: plan.total_reclaim,
      }], dryRun);
      setReport(r); setPlanState("done");
    } catch (e) { setErr(String(e)); setPlanState("error"); }
  }

  return (
    <div className="apps-layout">
      {/* App list */}
      <div className="apps-list-panel">
        <input
          className="app-search"
          placeholder="Search apps…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <div className="apps-list">
          {filtered.sort((a, b) => b.size - a.size).map((app) => (
            <div
              key={app.bundle_id}
              className={`app-row ${selected?.bundle_id === app.bundle_id ? "active" : ""}`}
              onClick={() => pickApp(app)}
            >
              <div className="app-row-icon">💿</div>
              <div className="app-row-info">
                <div className="app-row-name">{app.name}</div>
                <div className="app-row-size">{fmt(app.size)}</div>
                {app.last_opened && <div className="app-row-last">Last: {app.last_opened}</div>}
              </div>
            </div>
          ))}
          {filtered.length === 0 && <div className="app-row" style={{color:"#807e74",fontSize:"0.7rem",padding:"16px"}}>No apps match</div>}
        </div>
      </div>

      {/* Plan panel */}
      <div className="plan-panel">
        {planState === "idle" && (
          <div className="plan-empty">
            <div className="plan-empty-icon">🗑</div>
            <p>Select an app to analyse its leftover files across all §5.1 scatter locations.</p>
          </div>
        )}
        {planState === "loading" && (
          <div className="plan-empty">
            <div className="spinner" />
            <p>Globbing scatter locations &amp; asking AI…</p>
          </div>
        )}
        {planState === "error" && (
          <div className="plan-empty">
            <div className="plan-empty-icon">⚠️</div>
            <p style={{ color: "#fca5a5" }}>{err}</p>
            <button className="btn-secondary" onClick={() => selected && pickApp(selected)}>Retry</button>
          </div>
        )}
        {(planState === "ready" || planState === "done") && plan && (
          <>
            <div className="plan-app-header">
              <div className="plan-app-name">{plan.app}</div>
              <div className="plan-app-bid">{plan.bundle_id}</div>
              <div className="plan-app-reclaim">~{fmt(plan.total_reclaim)} total reclaimable</div>
            </div>

            {plan.delete.length > 0 && (
              <>
                <div className="plan-section-header delete">
                  <span style={{width:8,height:8,borderRadius:'50%',background:'#22c55e',display:'inline-block'}} />
                  Clearly owned ({plan.delete.length})
                </div>
                {plan.delete.map((p) => (
                  <div key={p.path} className="plan-entry">
                    <div className="plan-entry-info">
                      <div className="plan-entry-path">{shortPath(p.path)}</div>
                      <div className="plan-entry-reason">{p.reason}</div>
                    </div>
                    <div className="plan-entry-size">{fmt(p.size)}</div>
                  </div>
                ))}
              </>
            )}

            {plan.confirm.length > 0 && (
              <>
                <div className="plan-section-header confirm">
                  <span style={{width:8,height:8,borderRadius:'50%',background:'#f59e0b',display:'inline-block'}} />
                  May be shared — review ({plan.confirm.length})
                </div>
                {plan.confirm.map((p) => (
                  <div key={p.path} className="plan-entry">
                    <div className="plan-entry-info">
                      <div className="plan-entry-path">{shortPath(p.path)}</div>
                      <div className="plan-entry-reason" style={{ color: "#f59e0b" }}>{p.reason}</div>
                    </div>
                    <div className="plan-entry-size">{fmt(p.size)}</div>
                  </div>
                ))}
              </>
            )}

            {planState === "done" && report && (
              <div style={{ background:"#0d1a0d", border:"1px solid #166534", borderRadius:8, padding:"10px 14px" }}>
                <div style={{ fontSize:"0.72rem", color:"#22c55e", fontWeight:600 }}>
                  {dryRun ? "Preview: " : ""}{report.trashed} operations · {report.failed} failed
                  {dryRun ? " (nothing deleted)" : ""}
                </div>
                {report.mole_output && (
                  <pre style={{ fontSize:"0.68rem", color:"#9b9990", marginTop:6, whiteSpace:"pre-wrap" }}>
                    {report.mole_output}
                  </pre>
                )}
              </div>
            )}

            <div className="plan-controls">
              <label className="dry-run-check">
                <input type="checkbox" checked={dryRun} onChange={(e) => setDryRun(e.target.checked)} />
                {dryRun ? "Preview only" : "Live mode"}
              </label>
              <button className="btn-clean" style={{ width:"auto" }} onClick={doUninstall}>
                {dryRun ? "Preview uninstall" : `Uninstall ${plan.app}`}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

// ── History page ──────────────────────────────────────────────────────────────

function HistoryPage() {
  const [entries, setEntries] = useState<RestoreEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState("");

  useEffect(() => {
    api.readRestoreLog()
      .then(setEntries)
      .catch((e) => setErr(String(e)))
      .finally(() => setLoading(false));
  }, []);

  if (loading) return <div className="scan-progress"><div className="spinner" /><p>Loading history…</p></div>;
  if (err) return <div className="empty-state"><div className="empty-icon">⚠️</div><p style={{color:"#fca5a5"}}>{err}</p></div>;
  if (entries.length === 0) return (
    <div className="empty-state">
      <div className="empty-icon">📋</div>
      <h2>No history yet</h2>
      <p>Past cleanup sessions will appear here after you run a cleanup.</p>
    </div>
  );

  return (
    <div className="history-list">
      {entries.map((e, i) => (
        <div key={i} className="session-card">
          <span className={`session-cmd-badge ${e.command.split(" ")[0]}`}>
            {e.command.startsWith("devdisk") ? e.command : `mo ${e.command}`}
          </span>
          <div className="session-info">
            <div className="session-date">{new Date(e.started_at).toLocaleString()}</div>
            <div className="session-size-label">{e.size}</div>
          </div>
          <div className="session-pills">
            {e.actions.removed > 0  && <span className="session-pill" style={{color:"#22c55e",borderColor:"#166534"}}>{e.actions.removed} removed</span>}
            {e.actions.trashed > 0  && <span className="session-pill" style={{color:"#34d399",borderColor:"#065f46"}}>{e.actions.trashed} trashed</span>}
            {e.actions.skipped > 0  && <span className="session-pill" style={{color:"#9b9990",borderColor:"#76746a"}}>{e.actions.skipped} skipped</span>}
            {e.actions.failed  > 0  && <span className="session-pill" style={{color:"#ef4444",borderColor:"#7f1d1d"}}>{e.actions.failed} failed</span>}
          </div>
        </div>
      ))}
    </div>
  );
}

// ── Volume strip ──────────────────────────────────────────────────────────────

function VolumeStrip({ inventory }: { inventory: Inventory }) {
  return (
    <div className="volume-strip">
      {inventory.volumes.map((v) => {
        const color = v.used_percent > 90 ? "#ef4444" : v.used_percent > 75 ? "#f59e0b" : "#d97757";
        return (
          <div key={v.mount} className="volume-tile">
            <div className="vol-name">{v.name}</div>
            <div className="vol-bar-track">
              <div className="vol-bar-fill" style={{ width: `${Math.min(v.used_percent,100)}%`, background: color }} />
            </div>
            <div className="vol-stats">{fmt(v.free)} free / {fmt(v.total)} · {v.used_percent.toFixed(0)}%</div>
          </div>
        );
      })}
    </div>
  );
}

// ── Main app ──────────────────────────────────────────────────────────────────

type ScanState = "idle" | "scanning" | "categorizing" | "done" | "error";

function MainApp() {
  const [page, setPage] = useState<Page>("dashboard");
  const [scanState, setScanState] = useState<ScanState>("idle");
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [verdicts, setVerdicts] = useState<Verdict[]>([]);
  const [aiError, setAiError] = useState("");
  const [scanError, setScanError] = useState("");
  const [systemStats, setSystemStats] = useState<SystemStats | null>(null);
  const [toast, setToast] = useState("");

  function showToast(msg: string) {
    setToast(msg);
    setTimeout(() => setToast(""), 4000);
  }

  const [health, setHealth] = useState<HealthInfo | null>(null);
  const diskAlerted = useRef(false);

  // Disk-space threshold alert (requirement §3) — once per session
  function checkDiskAlert(stats: SystemStats) {
    if (diskAlerted.current) return;
    const threshold = settingsCache().disk_alert_percent;
    if (!threshold || threshold <= 0) return;
    const boot = stats.volumes.find(v => v.mount === "/") ?? stats.volumes[0];
    if (boot && boot.used_percent >= threshold) {
      diskAlerted.current = true;
      const msg = `Startup disk ${boot.used_percent.toFixed(0)}% full — only ${fmt(boot.free)} left`;
      showToast(`⚠️ ${msg}`);
      api.notify("DevDisk — disk almost full", msg).catch(() => {});
    }
  }

  // Load settings, system stats + health on mount; refresh stats every 30s
  useEffect(() => {
    loadSettings();
    api.getSystemStats().then(s => { setSystemStats(s); checkDiskAlert(s); }).catch(() => {});
    api.getHealth().then(setHealth).catch(() => {});
    const interval = setInterval(() => {
      api.getSystemStats().then(s => { setSystemStats(s); checkDiskAlert(s); }).catch(() => {});
    }, 30_000);
    return () => clearInterval(interval);
  }, []);

  async function handleEmptyTrash() {
    try {
      const freed = await api.emptyTrash();
      showToast(freed > 0 ? `✓ Trash emptied — ${fmt(freed)} reclaimed` : "✓ Trash emptied");
      api.getHealth().then(setHealth).catch(() => {});
    } catch (e) { showToast(`✗ Empty Trash failed: ${e}`); }
  }

  const categories = useMemo(
    () => (inventory ? buildCategories(inventory, verdicts) : []),
    [inventory, verdicts],
  );

  const scanning = scanState === "scanning" || scanState === "categorizing";

  async function runScan() {
    setScanState("scanning");
    setScanError("");
    setVerdicts([]);
    try {
      const inv = await api.scan();
      setInventory(inv);
      setScanState("categorizing");
      setAiError("");
      try { setVerdicts(await api.categorize(inv)); }
      catch (e) {
        console.warn("Categorize failed:", e);
        setAiError(String(e));
        showToast(`⚠️ AI analysis failed — ${String(e).slice(0, 160)}`);
      }
      markScanned("smart-clean");
      markScanned("apps");
      setScanState("done");
      setPage("smart-clean");
    } catch (e) {
      setScanError(String(e));
      setScanState("error");
    }
  }

  async function handlePurge() {
    try {
      await api.purgeMemory();
      showToast("✓ Inactive memory purged");
      // Refresh stats after purge
      setTimeout(() => api.getSystemStats().then(setSystemStats).catch(() => {}), 1500);
    } catch (e) {
      showToast(`Purge failed — ${String(e).includes("purge") ? "may require Xcode CLT or admin rights" : e}`);
    }
  }

  function handleRescan() {
    setInventory(null); setVerdicts([]); setScanState("idle"); setPage("dashboard");
  }

  const pageTitle: Record<Page, string> = {
    "dashboard":   "Dashboard",
    "system":      "System Cleaner",
    "user":        "User Files",
    "smart-clean": "Developer Clean",
    "dev-tools":   "Developer Tools",
    "app-caches":  "App Caches",
    "ai-models":   "AI Models",
    "projects":    "Project Artifacts",
    "orphans":     "Orphan Files",
    "large-files": "Large Files",
    "apps":        "Applications",
    "duplicates":  "Duplicate Files",
    "disk-space":  "Disk Space",
    "history":     "Cleanup History",
    "optimize":    "Optimize",
    "settings":    "Settings",
    "status":      "System Status",
    "tool-caches": "Dev Cache Flush",
  };

  const catIdMap: Partial<Record<Page, string>> = {
    "dev-tools":  "dev-tools",
    "app-caches": "app-caches",
    "ai-models":  "ai-models",
    "projects":   "projects",
    "orphans":    "orphans",
  };

  return (
    <div className="shell">
      <Sidebar
        page={page}
        onPage={setPage}
        inventory={inventory}
        systemStats={systemStats}
        onScan={runScan}
        scanning={scanning}
      />

      <div className="content">
        {/* ── Content header ── */}
        <div className="content-header">
          <div className="content-title">{pageTitle[page]}</div>
          {inventory && page === "smart-clean" && (
            <div className="content-subtitle">
              {verdicts.length > 0
                ? `${verdicts.length} AI verdicts · scanned ${new Date(inventory.scanned_at).toLocaleTimeString()}`
                : aiError
                ? `Scanned ${new Date(inventory.scanned_at).toLocaleTimeString()} · AI failed: ${aiError.slice(0, 120)}`
                : `Scanned ${new Date(inventory.scanned_at).toLocaleTimeString()} · no AI verdicts`}
            </div>
          )}
        </div>

        {/* ── Volume strip on cleaner pages ── */}
        {inventory && ["smart-clean","dev-tools","app-caches","ai-models","projects","orphans"].includes(page) && (
          <div style={{ padding: "10px 22px 0" }}>
            <VolumeStrip inventory={inventory} />
          </div>
        )}

        {/* ── Body ── */}
        <div className="content-body">

          {/* Dashboard */}
          {page === "dashboard" && (
            <Dashboard inventory={inventory} systemStats={systemStats} health={health}
              onScan={runScan} scanning={scanning} onPurge={handlePurge}
              onEmptyTrash={handleEmptyTrash} />
          )}

          {/* Quick Cleanup pages — standalone, no prior scan needed */}
          {page === "system" && <SystemCleanPage />}
          {page === "user"   && <UserCleanPage />}

          {/* Deep Removal — standalone */}
          {page === "large-files" && <LargeFilesPage />}
          {page === "duplicates"  && <DuplicatesPage />}

          {/* Analysis */}
          {page === "disk-space"  && <DiskSpacePage />}

          {/* Developer Smart Clean — needs mole scan + AI */}
          {["smart-clean", ...Object.keys(catIdMap)].includes(page) && (
            <>
              {scanState === "idle" && (
                <div className="empty-state">
                  <div className="empty-icon">⚡</div>
                  <h2>Developer Smart Clean</h2>
                  <p>Runs <code>mo analyze --json</code> across toolchains, caches and project artifacts, then asks GPT to categorise every item as safe / review / keep.</p>
                  <button className="btn-primary" onClick={runScan}>⚡ Scan &amp; Categorize</button>
                </div>
              )}
              {scanState === "scanning" && (
                <div className="scan-progress"><div className="spinner" />
                  <h2>Scanning…</h2>
                  <p>Running <code>mo analyze --json</code> across all disk roots.</p>
                </div>
              )}
              {scanState === "categorizing" && (
                <div className="scan-progress"><div className="spinner" />
                  <h2>Asking GPT…</h2>
                  <p>GPT-5.5 classifies the whole inventory in one call — usually under a minute.</p>
                </div>
              )}
              {scanState === "error" && (
                <div className="empty-state">
                  <div className="empty-icon">⚠️</div><h2>Scan failed</h2>
                  <pre className="error-pre">{scanError}</pre>
                  <button className="btn-primary" onClick={runScan}>Retry</button>
                </div>
              )}
              {scanState === "done" && categories.length > 0 && (
                <CategoryClean categories={categories}
                  filterCatId={catIdMap[page]} onRescan={handleRescan} />
              )}
            </>
          )}

          {/* Applications uninstaller */}
          {page === "apps" && (
            !inventory ? (
              <div className="empty-state">
                <div className="empty-icon">💿</div>
                <h2>Scan first</h2>
                <p>Run a Developer Smart Scan to populate the app list with usage data.</p>
                <button className="btn-primary" onClick={runScan}>⚡ Smart Scan</button>
              </div>
            ) : <AppsPage apps={inventory.apps} />
          )}

          {/* History */}
          {page === "history" && <HistoryPage />}

          {/* Status + Optimize + Settings */}
          {page === "status" && <StatusPage />}
          {page === "tool-caches" && <ToolCachesPage onToast={showToast} />}
          {page === "optimize" && <OptimizePage onToast={showToast} />}
          {page === "settings" && <SettingsPage onToast={showToast} />}
        </div>
      </div>

      {/* ── Toast ── */}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}

// ── Root ──────────────────────────────────────────────────────────────────────

export default function App() {
  const [screen, setScreen] = useState<"booting"|"setup"|"main">("booting");

  useEffect(() => {
    api.checkSetup()
      .then((s) => setScreen(s.all_ready ? "main" : "setup"))
      .catch(() => setScreen("setup"));
  }, []);

  if (screen === "booting") {
    return (
      <div style={{ height:"100vh", display:"flex", alignItems:"center", justifyContent:"center", background:"#1f1e1d", flexDirection:"column", gap:16 }}>
        <div className="spinner" />
        <span style={{ fontSize:"0.75rem", color:"#807e74" }}>DevDisk</span>
      </div>
    );
  }

  if (screen === "setup") return <SetupScreen onDone={() => setScreen("main")} />;

  return <MainApp />;
}
