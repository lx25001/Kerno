import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useAutoSave } from "../hooks/useAutoSave";
import * as tauri from "../lib/tauri";
import type { TabDoc } from "../types";

vi.mock("../lib/tauri", async () => {
  const actual = await vi.importActual<typeof import("../lib/tauri")>("../lib/tauri");
  return {
    ...actual,
    writeDocument: vi.fn(),
  };
});

describe("useAutoSave", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("saves dirty tab after debounce and updates saved snapshot", async () => {
    const writeMock = vi.mocked(tauri.writeDocument).mockResolvedValueOnce(undefined);
    const onSavedSnapshot = vi.fn();
    const onBeforeWrite = vi.fn();
    const onErrorToast = vi.fn();

    const tab: TabDoc = {
      id: "t1",
      title: "doc.md",
      path: "/ws/doc.md",
      content: "hello updated",
      savedContent: "hello",
    };

    renderHook(() =>
      useAutoSave({
        autoSave: true,
        activeTab: tab,
        normalizeKey: (p) => p,
        onBeforeWrite,
        onSavedSnapshot,
        onErrorToast,
        debounceMs: 300,
      })
    );

    await act(async () => {
      vi.advanceTimersByTime(350);
    });

    expect(writeMock).toHaveBeenCalledWith("/ws/doc.md", "hello updated");
    expect(onBeforeWrite).toHaveBeenCalledWith("/ws/doc.md");
    expect(onSavedSnapshot).toHaveBeenCalledWith("t1", "hello updated");
    expect(onErrorToast).not.toHaveBeenCalled();
  });

  it("preserves dirty state on failure, surfaces error, and supports manual retry", async () => {
    const writeMock = vi
      .mocked(tauri.writeDocument)
      .mockRejectedValueOnce(new Error("[FILE_LOCKED] busy"))
      .mockRejectedValueOnce(new Error("[FILE_LOCKED] still busy"))
      .mockResolvedValueOnce(undefined);

    const onSavedSnapshot = vi.fn();
    const onErrorToast = vi.fn();

    const tab: TabDoc = {
      id: "t2",
      title: "locked.md",
      path: "/ws/locked.md",
      content: "important notes",
      savedContent: "old",
    };

    const { result } = renderHook(() =>
      useAutoSave({
        autoSave: true,
        activeTab: tab,
        normalizeKey: (p) => p,
        onBeforeWrite: () => {},
        onSavedSnapshot,
        onErrorToast,
        debounceMs: 200,
        retryDelayMs: 500,
      })
    );

    // Initial debounced save fails
    await act(async () => {
      vi.advanceTimersByTime(250);
    });
    expect(result.current.activeSaveState.status).toBe("error");
    expect(onSavedSnapshot).not.toHaveBeenCalled();
    expect(onErrorToast).toHaveBeenCalled();

    // Automatic single retry also fails -> stays error & dirty
    await act(async () => {
      vi.advanceTimersByTime(550);
    });
    expect(writeMock).toHaveBeenCalledTimes(2);
    expect(result.current.activeSaveState.status).toBe("error");
    expect(onSavedSnapshot).not.toHaveBeenCalled();

    // Manual retry succeeds -> clears error and commits snapshot
    await act(async () => {
      await result.current.retrySaveTab(tab);
    });
    expect(writeMock).toHaveBeenCalledTimes(3);
    expect(result.current.activeSaveState.status).toBe("idle");
    expect(onSavedSnapshot).toHaveBeenCalledWith("t2", "important notes");
  });
});
