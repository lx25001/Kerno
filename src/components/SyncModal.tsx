import { useEffect, useState } from "react";
import { Cloud, RefreshCw, X } from "lucide-react";
import { formatKernoError } from "../lib/errors";
import {
  syncConfigure,
  syncGetStatus,
  syncNow,
  type SyncPublicConfig,
  type SyncReport,
} from "../lib/tauri";

interface SyncModalProps {
  open: boolean;
  workspaceRoot: string | null;
  onClose: () => void;
  onSyncCompleted: (report: SyncReport) => void;
  onNotify: (msg: string) => void;
}

export function SyncModal({
  open,
  workspaceRoot,
  onClose,
  onSyncCompleted,
  onNotify,
}: SyncModalProps) {
  const [config, setConfig] = useState<SyncPublicConfig | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [serverUrl, setServerUrl] = useState("http://127.0.0.1:8787");
  const [deviceName, setDeviceName] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [lastReport, setLastReport] = useState<SyncReport | null>(null);

  useEffect(() => {
    if (!open) return;
    syncGetStatus()
      .then((cfg) => {
        setConfig(cfg);
        setEnabled(cfg.enabled);
        setServerUrl(cfg.server_url);
        setDeviceName(cfg.device_name);
        setToken("");
      })
      .catch((err) => onNotify(formatKernoError(err)));
  }, [open, onNotify]);

  if (!open) return null;

  const handleSave = async () => {
    setBusy(true);
    try {
      const updated = await syncConfigure(
        enabled,
        serverUrl,
        token.trim() ? token.trim() : null,
        deviceName
      );
      setConfig(updated);
      setToken("");
      onNotify("Kerno Sync 配置已保存");
    } catch (err) {
      onNotify(formatKernoError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSync = async () => {
    if (!workspaceRoot) {
      onNotify("请先打开工作区文件夹再执行同步");
      return;
    }
    setBusy(true);
    try {
      const report = await syncNow(workspaceRoot);
      setLastReport(report);
      onSyncCompleted(report);
      const summary = `同步完成：上传 ${report.pushed}、拉取 ${report.pulled}${
        report.conflicts.length > 0 ? `、冲突副本 ${report.conflicts.length}` : ""
      }`;
      onNotify(summary);
    } catch (err) {
      onNotify(formatKernoError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="kerno-palette-backdrop" onClick={onClose}>
      <div
        className="kerno-palette"
        style={{ maxWidth: 460, padding: 18 }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            marginBottom: 14,
          }}
        >
          <span style={{ display: "inline-flex", alignItems: "center", gap: 8, fontWeight: 600 }}>
            <Cloud size={16} />
            <span>Kerno Sync 自主同步服务</span>
          </span>
          <button className="kerno-icon-btn" onClick={onClose} title="关闭">
            <X size={14} />
          </button>
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 10, fontSize: 13 }}>
          <label style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <input
              type="checkbox"
              checked={enabled}
              onChange={(e) => setEnabled(e.target.checked)}
            />
            <span>启用 Kerno Sync 跨设备同步</span>
          </label>

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span>服务器地址 (kerno-sync-server)</span>
            <input
              type="text"
              value={serverUrl}
              onChange={(e) => setServerUrl(e.target.value)}
              placeholder="http://127.0.0.1:8787"
              style={{ padding: "6px 8px", borderRadius: 6, border: "1px solid var(--border-subtle)" }}
            />
          </label>

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span>设备名称</span>
            <input
              type="text"
              value={deviceName}
              onChange={(e) => setDeviceName(e.target.value)}
              placeholder="My MacBook"
              style={{ padding: "6px 8px", borderRadius: 6, border: "1px solid var(--border-subtle)" }}
            />
          </label>

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span>
              访问令牌 (Bearer Token){config?.has_token ? " — 已安全保存，留空不修改" : ""}
            </span>
            <input
              type="password"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder={config?.has_token ? "••••••••••••" : "输入 KERNO_SYNC_TOKEN"}
              style={{ padding: "6px 8px", borderRadius: 6, border: "1px solid var(--border-subtle)" }}
            />
          </label>

          {lastReport && (
            <div style={{ fontSize: 12, color: "var(--fg-muted)", paddingTop: 4 }}>
              上次同步：上传 {lastReport.pushed} · 拉取 {lastReport.pulled} · 删除同步{" "}
              {lastReport.deleted_local + lastReport.deleted_remote} · 冲突 {lastReport.conflicts.length}
            </div>
          )}

          <div style={{ display: "flex", gap: 8, justifyContent: "flex-end", marginTop: 8 }}>
            <button className="kerno-status-pill" onClick={handleSave} disabled={busy}>
              保存配置
            </button>
            <button className="kerno-primary-btn" onClick={handleSync} disabled={busy || !enabled}>
              <RefreshCw size={12} style={{ marginRight: 4 }} />
              {busy ? "同步中…" : "立即同步"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
