import { useEffect } from "react";
import { AlertCircle, AlertTriangle, Info, X } from "lucide-react";

export type AlertDialogTone = "error" | "warning" | "info";

export interface AlertDialogState {
  title: string;
  badge?: string;
  message: string;
  tone?: AlertDialogTone;
}

interface AlertModalProps {
  dialog: AlertDialogState | null;
  onClose: () => void;
}

export function AlertModal({ dialog, onClose }: AlertModalProps) {
  useEffect(() => {
    if (!dialog) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Enter") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [dialog, onClose]);

  if (!dialog) return null;

  const tone = dialog.tone ?? "error";
  const Icon =
    tone === "info" ? Info : tone === "warning" ? AlertTriangle : AlertCircle;

  return (
    <div
      className="kerno-palette-backdrop kerno-alert-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="kerno-alert-title"
      onClick={onClose}
    >
      <div
        className="kerno-palette kerno-alert-dialog"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="kerno-alert-header">
          <div className={`kerno-alert-title-row is-${tone}`}>
            <Icon size={17} className="kerno-alert-icon" />
            <h3 id="kerno-alert-title" className="kerno-alert-title">
              {dialog.title}
            </h3>
            {dialog.badge && (
              <span className="kerno-alert-badge">{dialog.badge}</span>
            )}
          </div>
          <button
            type="button"
            className="kerno-icon-btn"
            onClick={onClose}
            title="关闭"
            aria-label="关闭提示"
          >
            <X size={14} />
          </button>
        </div>

        <p className="kerno-alert-message">{dialog.message}</p>

        <div className="kerno-alert-footer">
          <button
            type="button"
            className="kerno-alert-confirm"
            onClick={onClose}
            autoFocus
          >
            知道了
          </button>
        </div>
      </div>
    </div>
  );
}
