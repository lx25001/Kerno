import { useCallback, useEffect, useRef, useState } from "react";
import { formatKernoError } from "../lib/errors";
import { writeDocument } from "../lib/tauri";
import type { TabDoc } from "../types";

export type SaveStatusKind = "idle" | "saving" | "error";

export interface TabSaveState {
  status: SaveStatusKind;
  errorMessage: string | null;
}

interface UseAutoSaveOptions {
  autoSave: boolean;
  activeTab: TabDoc;
  normalizeKey: (path: string) => string;
  onBeforeWrite: (normalizedPathKey: string) => void;
  onSavedSnapshot: (tabId: string, snapshot: string) => void;
  onErrorToast: (msg: string) => void;
  debounceMs?: number;
  retryDelayMs?: number;
}

/**
 * Reliable per-tab auto-save hook:
 * - Tracks monotonic revision per tab to prevent stale async saves from clearing newer dirty edits
 * - Serializes overlapping saves per tab
 * - Never clears dirty state on failure; surfaces error state and supports automatic + manual retry
 */
export function useAutoSave({
  autoSave,
  activeTab,
  normalizeKey,
  onBeforeWrite,
  onSavedSnapshot,
  onErrorToast,
  debounceMs = 900,
  retryDelayMs = 1500,
}: UseAutoSaveOptions) {
  const [saveStates, setSaveStates] = useState<Record<string, TabSaveState>>({});
  const revisionRef = useRef<Map<string, number>>(new Map());
  const inFlightRef = useRef<Set<string>>(new Set());
  const retryTimerRef = useRef<Map<string, number>>(new Map());

  const setTabSaveState = useCallback((tabId: string, next: TabSaveState) => {
    setSaveStates((prev) => {
      const cur = prev[tabId];
      if (cur?.status === next.status && cur?.errorMessage === next.errorMessage) {
        return prev;
      }
      return { ...prev, [tabId]: next };
    });
  }, []);

  const performSave = useCallback(
    async (tab: TabDoc | undefined, allowRetry: boolean): Promise<boolean> => {
      if (!tab?.path || tab.content === tab.savedContent) return true;
      const tabId = tab.id;
      const targetPath = tab.path;
      const snapshot = tab.content;

      if (inFlightRef.current.has(tabId)) {
        return false;
      }

      const existingRetry = retryTimerRef.current.get(tabId);
      if (existingRetry) {
        window.clearTimeout(existingRetry);
        retryTimerRef.current.delete(tabId);
      }

      const nextRev = (revisionRef.current.get(tabId) ?? 0) + 1;
      revisionRef.current.set(tabId, nextRev);
      inFlightRef.current.add(tabId);
      setTabSaveState(tabId, { status: "saving", errorMessage: null });

      try {
        onBeforeWrite(normalizeKey(targetPath));
        await writeDocument(targetPath, snapshot);
        if (revisionRef.current.get(tabId) === nextRev) {
          onSavedSnapshot(tabId, snapshot);
          setTabSaveState(tabId, { status: "idle", errorMessage: null });
        }
        return true;
      } catch (err) {
        const readable = formatKernoError(err);
        setTabSaveState(tabId, { status: "error", errorMessage: readable });
        onErrorToast(`自动保存失败: ${readable}`);

        if (allowRetry) {
          const timer = window.setTimeout(() => {
            retryTimerRef.current.delete(tabId);
            void performSave(tab, false);
          }, retryDelayMs);
          retryTimerRef.current.set(tabId, timer);
        }
        return false;
      } finally {
        inFlightRef.current.delete(tabId);
      }
    },
    [normalizeKey, onBeforeWrite, onErrorToast, onSavedSnapshot, retryDelayMs, setTabSaveState]
  );

  const flushAutoSaveTab = useCallback(
    async (tab: TabDoc | undefined) => {
      if (!autoSave) return;
      await performSave(tab, false);
    },
    [autoSave, performSave]
  );

  const retrySaveTab = useCallback(
    async (tab: TabDoc | undefined) => {
      await performSave(tab, false);
    },
    [performSave]
  );

  useEffect(() => {
    if (!autoSave || !activeTab.path) return;
    if (activeTab.content === activeTab.savedContent) return;

    const snapshotTab = activeTab;
    const timer = window.setTimeout(() => {
      void performSave(snapshotTab, true);
    }, debounceMs);

    return () => window.clearTimeout(timer);
  }, [autoSave, activeTab, debounceMs, performSave]);

  useEffect(() => {
    const timers = retryTimerRef.current;
    return () => {
      for (const timer of timers.values()) {
        window.clearTimeout(timer);
      }
      timers.clear();
    };
  }, []);

  const activeSaveState: TabSaveState = saveStates[activeTab.id] ?? {
    status: "idle",
    errorMessage: null,
  };

  return {
    activeSaveState,
    flushAutoSaveTab,
    retrySaveTab,
  };
}
