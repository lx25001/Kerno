import { useEffect, useState } from "react";
import { getSystemTheme, onSystemThemeChanged, setWindowTheme } from "../lib/tauri";
import type { ResolvedTheme, ThemePreference } from "../types";

function getFallbackMediaTheme(): ResolvedTheme {
  if (typeof window === "undefined" || !window.matchMedia) return "light";
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function useTheme() {
  const [themePref, setThemePref] = useState<ThemePreference>(() => {
    try {
      const saved = localStorage.getItem("kerno-theme");
      if (saved === "light" || saved === "dark" || saved === "system") return saved;
    } catch {
      // Ignore storage access errors in restricted environments
    }
    return "system";
  });
  const [osTheme, setOsTheme] = useState<ResolvedTheme>(getFallbackMediaTheme);
  const resolvedTheme: ResolvedTheme = themePref === "system" ? osTheme : themePref;

  useEffect(() => {
    let unlistenNative: (() => void) | null = null;
    const refreshOsTheme = () => {
      getSystemTheme().then((detected) => setOsTheme(detected));
    };

    refreshOsTheme();
    onSystemThemeChanged((detected) => setOsTheme(detected)).then((fn) => {
      unlistenNative = fn;
    });

    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", refreshOsTheme);
    window.addEventListener("focus", refreshOsTheme);

    return () => {
      unlistenNative?.();
      mq.removeEventListener("change", refreshOsTheme);
      window.removeEventListener("focus", refreshOsTheme);
    };
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem("kerno-theme", themePref);
    } catch {
      // Ignore storage errors
    }
    setWindowTheme(themePref).then((detectedOs) => {
      setOsTheme(detectedOs);
    });
  }, [themePref]);

  useEffect(() => {
    document.documentElement.dataset.theme = resolvedTheme;
  }, [resolvedTheme]);

  return {
    themePref,
    setThemePref,
    resolvedTheme,
  };
}
