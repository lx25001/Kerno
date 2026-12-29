import { useEffect, useState } from "react";
import { Cloud, Lock, RefreshCw, ShieldAlert, Trash2, X } from "lucide-react";
import { formatKernoError } from "../lib/errors";
import {
  syncConfigure,
  syncGetStatus,
  syncListDevices,
  syncNow,
  syncRevokeDevice,
  syncTestConnection,
  type SyncDeviceInfo,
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
  const [serverUrl, setServerUrl] = useState("http://106.75.8.157:8787");
  const [deviceName, setDeviceName] = useState("");
  const [token, setToken] = useState("");
  const [e2eePassphrase, setE2eePassphrase] = useState("");
  const [clearE2ee, setClearE2ee] = useState(false);
  const [devices, setDevices] = useState<SyncDeviceInfo[]>([]);
  const [loadingDevices, setLoadingDevices] = useState(false);
  const [busy, setBusy] = useState(false);
  const [testMsg, setTestMsg] = useState<string | null>(null);
  const [lastReport, setLastReport] = useState<SyncReport | null>(null);

  const loadDevices = async () => {
    setLoadingDevices(true);
    try {
      const list = await syncListDevices();
      setDevices(list);
    } catch {
      setDevices([]);
    } finally {
      setLoadingDevices(false);
    }
  };

  useEffect(() => {
    if (!open) return;
    syncGetStatus()
      .then((cfg) => {
        setConfig(cfg);
        setEnabled(cfg.enabled);
        setServerUrl(cfg.server_url);
        setDeviceName(cfg.device_name);
        setToken("");
        setE2eePassphrase("");
        setClearE2ee(false);
        if (cfg.has_token && cfg.enabled) {
          void loadDevices();
        } else {
          setDevices([]);
        }
      })
      .catch((err) => onNotify(formatKernoError(err)));
  }, [open, onNotify]);

  if (!open) return null;

  const handleTest = async () => {
    setBusy(true);
    setTestMsg(null);
    try {
      const msg = await syncTestConnection(
        serverUrl,
        token.trim() ? token.trim() : null
      );
      setTestMsg(msg);
      onNotify(msg);
    } catch (err) {
      const msg = formatKernoError(err);
      setTestMsg(msg);
      onNotify(msg);
    } finally {
      setBusy(false);
    }
  };

  const handleSave = async () => {
    setBusy(true);
    try {
      const passArg = clearE2ee
        ? ""
        : e2eePassphrase.trim()
          ? e2eePassphrase.trim()
          : null;
      const updated = await syncConfigure(
        enabled,
        serverUrl,
        token.trim() ? token.trim() : null,
        deviceName,
        passArg
      );
      setConfig(updated);
      setToken("");
      setE2eePassphrase("");
      setClearE2ee(false);
      onNotify("Kerno Sync 配置已保存");
      if (updated.has_token && updated.enabled) {
        void loadDevices();
      }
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
      void loadDevices();
    } catch (err) {
      onNotify(formatKernoError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleRevoke = async (devId: string) => {
    setBusy(true);
    try {
      await syncRevokeDevice(devId);
      onNotify(`已撤销设备 ${devId} 的同步权限`);
      await loadDevices();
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
        style={{ maxWidth: 500, padding: 18, maxHeight: "85vh", overflowY: "auto" }}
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
            <span>启用 Kerno Sync 跨设备同步（支持 Markdown + 图片资源 + 断点续传）</span>
          </label>

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span>服务器地址 (kerno-sync-server)</span>
            <input
              type="text"
              value={serverUrl}
              onChange={(e) => setServerUrl(e.target.value)}
              placeholder="http://106.75.8.157:8787"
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

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
              <Lock size={12} />
              <span>
                端到端加密口令 (E2EE · AES-256-GCM)
                {config?.has_e2ee && !clearE2ee ? " — 已启用，留空保持不变" : " — 可选"}
              </span>
            </span>
            <input
              type="password"
              value={e2eePassphrase}
              disabled={clearE2ee}
              onChange={(e) => setE2eePassphrase(e.target.value)}
              placeholder={
                config?.has_e2ee && !clearE2ee
                  ? "••••••••••••（跨设备需一致）"
                  : "设置零知识加密口令，服务器仅见密文"
              }
              style={{ padding: "6px 8px", borderRadius: 6, border: "1px solid var(--border-subtle)" }}
            />
            {config?.has_e2ee && (
              <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12, color: "var(--fg-muted)" }}>
                <input
                  type="checkbox"
                  checked={clearE2ee}
                  onChange={(e) => setClearE2ee(e.target.checked)}
                />
                <span>保存时清除加密口令（关闭端到端加密）</span>
              </label>
            )}
          </label>

          {lastReport && (
            <div style={{ fontSize: 12, color: "var(--fg-muted)", paddingTop: 4 }}>
              上次同步：上传 {lastReport.pushed} · 拉取 {lastReport.pulled} · 删除同步{" "}
              {lastReport.deleted_local + lastReport.deleted_remote} · 冲突 {lastReport.conflicts.length}
            </div>
          )}

          {config?.has_token && (
            <div
              style={{
                borderTop: "1px solid var(--border-subtle)",
                paddingTop: 10,
                marginTop: 4,
                display: "flex",
                flexDirection: "column",
                gap: 6,
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <span style={{ fontWeight: 500, fontSize: 12 }}>已授权设备管理</span>
                <button
                  className="kerno-status-pill"
                  onClick={() => void loadDevices()}
                  disabled={loadingDevices}
                  style={{ fontSize: 11, padding: "2px 8px" }}
                >
                  {loadingDevices ? "刷新中…" : "刷新列表"}
                </button>
              </div>
              {devices.length === 0 ? (
                <div style={{ fontSize: 12, color: "var(--fg-muted)" }}>
                  暂无已注册设备记录（完成首次同步后显示）
                </div>
              ) : (
                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  {devices.map((dev) => {
                    const isSelf = dev.device_id === config.device_id;
                    return (
                      <div
                        key={dev.device_id}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          padding: "6px 8px",
                          borderRadius: 6,
                          border: "1px solid var(--border-subtle)",
                          fontSize: 12,
                        }}
                      >
                        <div>
                          <div style={{ fontWeight: 500 }}>
                            {dev.device_name}
                            {isSelf ? "（当前设备）" : ""}
                            {dev.revoked && (
                              <span style={{ color: "#e5484d", marginLeft: 6 }}>
                                <ShieldAlert size={11} style={{ verticalAlign: "middle" }} /> 已撤销
                              </span>
                            )}
                          </div>
                          <div style={{ fontSize: 11, color: "var(--fg-muted)" }}>{dev.device_id}</div>
                        </div>
                        {!dev.revoked && !isSelf && (
                          <button
                            className="kerno-icon-btn"
                            title="撤销此设备同步权限"
                            disabled={busy}
                            onClick={() => void handleRevoke(dev.device_id)}
                            style={{ color: "#e5484d" }}
                          >
                            <Trash2 size={13} />
                          </button>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {testMsg && (
            <div style={{ fontSize: 12, color: "var(--fg-muted)", paddingTop: 2 }}>
              {testMsg}
            </div>
          )}

          <div style={{ display: "flex", gap: 8, justifyContent: "flex-end", marginTop: 8 }}>
            <button className="kerno-status-pill" onClick={handleTest} disabled={busy}>
              测试连接
            </button>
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
