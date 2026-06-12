/// Settings — AI engine, cleaning behaviour, scanning defaults, dependencies.
/// Persisted at ~/.devdisk/settings.json via get_settings / save_settings.

import { useState, useEffect } from "react";
import { api } from "../lib/api";
import type { AiTestResult, CodexStatus, Settings, SetupStatus } from "../lib/types";
import { DEFAULT_SETTINGS, loadSettings, saveSettings } from "../lib/settings";

export function SettingsPage({ onToast }: { onToast: (msg: string) => void }) {
  const [s, setS] = useState<Settings>({ ...DEFAULT_SETTINGS });
  const [codexModels, setCodexModels] = useState<string[]>([]);
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [codex, setCodex] = useState<CodexStatus | null>(null);
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [testing, setTesting] = useState(false);
  const [aiTest, setAiTest] = useState<AiTestResult | null>(null);

  useEffect(() => {
    loadSettings(true).then(loaded => setS({ ...loaded }));
    api.checkSetup().then(setSetup).catch(() => {});
    api.checkCodex().then(setCodex).catch(() => {});
    api.listCodexModels().then(setCodexModels).catch(() => {});
  }, []);

  function patch<K extends keyof Settings>(key: K, value: Settings[K]) {
    setS(prev => ({ ...prev, [key]: value }));
    setDirty(true);
    setAiTest(null); // provider/model/key changed — previous test is stale
  }

  async function testConnection() {
    setTesting(true);
    setAiTest(null);
    try {
      // Persist first so the backend tests exactly what the user configured.
      await saveSettings(s);
      setDirty(false);
      const r = await api.testAiConnection();
      setAiTest(r);
      onToast(r.ok ? `✓ ${r.provider} connected` : `✗ ${r.provider} test failed`);
      // Refresh the dependency badge too.
      api.checkSetup().then(setSetup).catch(() => {});
    } catch (e) {
      setAiTest({ ok: false, provider: "AI", detail: String(e) });
    } finally { setTesting(false); }
  }

  async function handleSave() {
    setSaving(true);
    try {
      await saveSettings(s);
      setDirty(false);
      onToast("✓ Settings saved");
    } catch (e) {
      onToast(`✗ Save failed: ${e}`);
    } finally { setSaving(false); }
  }

  const deps = setup ? [
    ["🍺", "Homebrew", setup.homebrew_installed, setup.homebrew_path || "not found"],
    ["🦠", "mole", setup.mole_installed, setup.mole_version || "not installed"],
    ["🧠", "GPT engine", setup.ai_ready, setup.ai_ready
      ? (setup.codex_logged_in ? setup.codex_detail : "OpenAI API key configured")
      : setup.codex_detail],
    ["🔒", "Full Disk Access", setup.full_disk_access, setup.full_disk_access ? "granted" : "grant in System Settings"],
  ] as const : [];

  return (
    <div className="settings-page">

      {/* ── AI Engine ── */}
      <div className="settings-section">
        <div className="settings-section-title">🤖 AI Engine</div>
        <div className="settings-section-desc">
          GPT classifies every scan result as safe / review / keep — directly,
          in a single call. Pick how to reach it.
        </div>

        <>
          <>
            {/* Provider choice */}
            <div className="settings-provider-row">
              <label className={`settings-provider${s.escalation_provider !== "openai" ? " active" : ""}`}>
                <input type="radio" name="esc-provider"
                  checked={s.escalation_provider !== "openai"}
                  onChange={() => patch("escalation_provider", "codex")} />
                <div>
                  <div className="settings-provider-name">Codex CLI — ChatGPT subscription</div>
                  <div className="settings-provider-desc">
                    OAuth login, no API key. Uses your ChatGPT Plus/Pro plan via <code>codex exec</code>.
                  </div>
                </div>
              </label>
              <label className={`settings-provider${s.escalation_provider === "openai" ? " active" : ""}`}>
                <input type="radio" name="esc-provider"
                  checked={s.escalation_provider === "openai"}
                  onChange={() => patch("escalation_provider", "openai")} />
                <div>
                  <div className="settings-provider-name">OpenAI API — key based</div>
                  <div className="settings-provider-desc">Pay-per-token Chat Completions API.</div>
                </div>
              </label>
            </div>

            {s.escalation_provider !== "openai" && (
              <>
                {codex && (
                  <div className={codex.found && codex.logged_in ? "settings-codex-ok" : "settings-warn"}>
                    {codex.found && codex.logged_in
                      ? <>✓ {codex.version} — {codex.auth_mode} · <span style={{ opacity: 0.7 }}>{codex.path}</span>
                         <div style={{ marginTop: 4, opacity: 0.8 }}>Login detected, but the session can still be expired — use <strong>Test connection</strong> below to verify.</div></>
                      : codex.found
                      ? <>⚠️ Codex CLI found but not logged in — run <code>codex login</code> in Terminal (opens browser OAuth).</>
                      : <>⚠️ Codex CLI not found — <code>npm i -g @openai/codex</code> then <code>codex login</code>. Or set the binary path below.</>}
                  </div>
                )}
                <div className="settings-row">
                  <label className="settings-label">Codex model
                    <span className="settings-hint">sent via codex exec -m · gpt-5.5 = latest ChatGPT model</span>
                  </label>
                  {codexModels.length > 0 ? (
                    <select className="settings-input" value={s.codex_model}
                      onChange={e => patch("codex_model", e.target.value)}>
                      <option value="">(Codex CLI default)</option>
                      {!codexModels.includes(s.codex_model) && s.codex_model !== "" && (
                        <option value={s.codex_model}>{s.codex_model} (custom)</option>
                      )}
                      {codexModels.map(m => <option key={m} value={m}>{m}</option>)}
                    </select>
                  ) : (
                    <input className="settings-input" value={s.codex_model}
                      placeholder="gpt-5.5"
                      onChange={e => patch("codex_model", e.target.value)} />
                  )}
                  <button className="btn-secondary"
                    onClick={() => api.listCodexModels().then(setCodexModels).catch(() => {})}>↻</button>
                </div>
                <div className="settings-row">
                  <label className="settings-label">Codex binary path
                    <span className="settings-hint">leave empty to auto-detect (brew, nvm, ~/.local)</span>
                  </label>
                  <input className="settings-input" value={s.codex_path}
                    placeholder="auto-detect"
                    onChange={e => patch("codex_path", e.target.value)} />
                  <button className="btn-secondary"
                    onClick={() => api.checkCodex().then(setCodex).catch(() => {})}>↻</button>
                </div>
              </>
            )}

            {s.escalation_provider === "openai" && (
              <>
                <div className="settings-row">
                  <label className="settings-label">OpenAI API key</label>
                  <input className="settings-input" type="password" value={s.openai_api_key}
                    placeholder="sk-…  (falls back to OPENAI_API_KEY env)"
                    onChange={e => patch("openai_api_key", e.target.value)} />
                </div>
                <div className="settings-row">
                  <label className="settings-label">OpenAI model</label>
                  <input className="settings-input" value={s.openai_model}
                    onChange={e => patch("openai_model", e.target.value)} />
                </div>
              </>
            )}

            {/* ── Live connection test ── */}
            <div className="settings-divider" />
            <div className="settings-row">
              <button className="btn-primary" style={{ width: "auto", padding: "8px 22px" }}
                disabled={testing} onClick={testConnection}>
                {testing ? "Testing…" : "Test connection"}
              </button>
              <span className="settings-hint" style={{ flex: 1 }}>
                Runs a real request to verify the engine actually works — catches
                expired logins that "login status" misses.
              </span>
            </div>
            {aiTest && (
              <div className={aiTest.ok ? "settings-codex-ok" : "settings-error"}>
                {aiTest.ok ? "✓ " : "✗ "}{aiTest.provider}: {aiTest.detail}
              </div>
            )}
          </>
        </>
      </div>

      {/* ── Cleaning ── */}
      <div className="settings-section">
        <div className="settings-section-title">🧹 Cleaning</div>
        <div className="settings-row">
          <label className="settings-toggle">
            <input type="checkbox" checked={s.default_dry_run}
              onChange={e => patch("default_dry_run", e.target.checked)} />
            Start every clean in Preview mode (recommended)
          </label>
        </div>
        <div className="settings-row">
          <label className="settings-toggle">
            <input type="checkbox" checked={s.empty_trash_after_clean}
              onChange={e => patch("empty_trash_after_clean", e.target.checked)} />
            Empty Trash automatically after each live clean
          </label>
        </div>
        {s.empty_trash_after_clean && (
          <div className="settings-warn">
            ⚠️ Space is reclaimed immediately, but cleaned items can no longer be
            recovered from the Trash.
          </div>
        )}
      </div>

      {/* ── Scanning ── */}
      <div className="settings-section">
        <div className="settings-section-title">🔍 Scanning</div>
        <div className="settings-row">
          <label className="settings-label">Default scan root</label>
          <input className="settings-input" value={s.scan_root}
            placeholder="~  or  /  for full system"
            onChange={e => patch("scan_root", e.target.value)} />
        </div>
        <div className="settings-row">
          <label className="settings-label">Large file threshold</label>
          <select className="settings-input" value={s.large_file_min_mb}
            onChange={e => patch("large_file_min_mb", Number(e.target.value))}>
            {[50, 100, 250, 500, 1000].map(mb => (
              <option key={mb} value={mb}>{mb >= 1000 ? "1 GB" : `${mb} MB`}</option>
            ))}
          </select>
        </div>
      </div>

      {/* ── Alerts ── */}
      <div className="settings-section">
        <div className="settings-section-title">🔔 Alerts</div>
        <div className="settings-row">
          <label className="settings-label">Low disk space alert
            <span className="settings-hint">macOS notification when startup disk exceeds this usage (0 = off)</span>
          </label>
          <input type="range" min={0} max={98} step={1}
            value={s.disk_alert_percent}
            onChange={e => patch("disk_alert_percent", Number(e.target.value))} />
          <span className="settings-value">
            {s.disk_alert_percent > 0 ? `${s.disk_alert_percent.toFixed(0)}%` : "off"}
          </span>
        </div>
      </div>

      {/* ── Dependencies ── */}
      <div className="settings-section">
        <div className="settings-section-title">🧩 Dependencies</div>
        {deps.map(([icon, label, ok, detail]) => (
          <div key={label} className="settings-dep-row">
            <span>{icon}</span>
            <span className="settings-dep-label">{label}</span>
            <span className="settings-dep-detail">{detail}</span>
            <span className={`setup-dep-status ${ok ? "ok" : "fail"}`}>{ok ? "✓" : "✗"}</span>
          </div>
        ))}
        <button className="btn-secondary" style={{ marginTop: 8 }}
          onClick={() => api.checkSetup().then(setSetup).catch(() => {})}>
          Recheck
        </button>
      </div>

      {/* ── Save bar ── */}
      <div className="settings-save-bar">
        {dirty && <span className="settings-dirty">Unsaved changes</span>}
        <button className="btn-primary" style={{ width: "auto", padding: "9px 28px" }}
          disabled={saving || !dirty} onClick={handleSave}>
          {saving ? "Saving…" : "Save Settings"}
        </button>
      </div>
    </div>
  );
}
