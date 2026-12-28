import { useEffect } from "react";

interface UseKeyboardShortcutsOptions {
  isMac: boolean;
  activeTabId: string;
  canCloseTab: () => boolean;
  onSave: (saveAs: boolean) => void;
  onOpenFile: () => void;
  onNewTab: () => void;
  onCloseTab: (id: string) => void;
  onTogglePalette: () => void;
  onToggleFocus: () => void;
  onToggleSidebar: () => void;
  onCycleMode: () => void;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onZoomReset: () => void;
}

export function useKeyboardShortcuts({
  isMac,
  activeTabId,
  canCloseTab,
  onSave,
  onOpenFile,
  onNewTab,
  onCloseTab,
  onTogglePalette,
  onToggleFocus,
  onToggleSidebar,
  onCycleMode,
  onZoomIn,
  onZoomOut,
  onZoomReset,
}: UseKeyboardShortcutsOptions) {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = isMac ? e.metaKey : e.ctrlKey;
      if (!mod) return;

      const key = e.key.toLowerCase();
      if (key === "s" && e.shiftKey) {
        e.preventDefault();
        onSave(true);
      } else if (key === "s") {
        e.preventDefault();
        onSave(false);
      } else if (key === "o") {
        e.preventDefault();
        onOpenFile();
      } else if (key === "n") {
        e.preventDefault();
        onNewTab();
      } else if (key === "w") {
        if (canCloseTab()) {
          e.preventDefault();
          onCloseTab(activeTabId);
        }
      } else if (key === "p") {
        e.preventDefault();
        onTogglePalette();
      } else if (key === "f" && e.shiftKey) {
        e.preventDefault();
        onToggleFocus();
      } else if (key === "\\") {
        e.preventDefault();
        onToggleSidebar();
      } else if (key === "/") {
        e.preventDefault();
        onCycleMode();
      } else if (key === "=" || key === "+") {
        e.preventDefault();
        onZoomIn();
      } else if (key === "-") {
        e.preventDefault();
        onZoomOut();
      } else if (key === "0") {
        e.preventDefault();
        onZoomReset();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    isMac,
    activeTabId,
    canCloseTab,
    onSave,
    onOpenFile,
    onNewTab,
    onCloseTab,
    onTogglePalette,
    onToggleFocus,
    onToggleSidebar,
    onCycleMode,
    onZoomIn,
    onZoomOut,
    onZoomReset,
  ]);
}
