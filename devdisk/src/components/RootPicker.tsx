/// Shared scan-root selector — Home, Full System (/), every mounted volume,
/// plus a free-text custom path. Replaces the old hardcoded path buttons.

import { useState, useEffect } from "react";
import { api } from "../lib/api";
import type { VolumeInfo } from "../lib/types";
import { settings } from "../lib/settings";

export function RootPicker({
  value, onChange, onScan, scanning,
}: {
  value: string;
  onChange: (root: string) => void;
  /** If provided, picking a quick option triggers a scan immediately. */
  onScan?: (root: string) => void;
  scanning?: boolean;
}) {
  const [volumes, setVolumes] = useState<VolumeInfo[]>([]);

  useEffect(() => {
    api.getSystemStats().then(s => setVolumes(s.volumes)).catch(() => {});
  }, []);

  const quicks: Array<{ label: string; root: string }> = [
    { label: "🏠 Home", root: "~" },
    { label: "💻 Full System", root: "/" },
    ...volumes
      .filter(v => v.mount !== "/")
      .map(v => ({ label: `💾 ${v.name}`, root: v.mount })),
  ];

  function pick(root: string) {
    onChange(root);
    onScan?.(root);
  }

  return (
    <div className="root-picker">
      <div className="root-picker-quicks">
        {quicks.map(q => (
          <button key={q.root}
            className={`root-pick-btn${value === q.root ? " active" : ""}`}
            disabled={scanning}
            onClick={() => pick(q.root)}>
            {q.label}
          </button>
        ))}
      </div>
      <input
        className="root-picker-input"
        value={value}
        placeholder={settings().scan_root || "~ or /path"}
        disabled={scanning}
        onChange={e => onChange(e.target.value)}
        onKeyDown={e => { if (e.key === "Enter") onScan?.(value); }}
      />
    </div>
  );
}
