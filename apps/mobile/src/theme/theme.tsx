import AsyncStorage from "@react-native-async-storage/async-storage";
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { useColorScheme } from "react-native";
import { dark, light, type Colours } from "./tokens.generated";

export type Scheme = "light" | "dark";
type Theme = { scheme: Scheme; c: Colours; setOverride: (s: Scheme | null) => void; override: Scheme | null };

const ThemeContext = createContext<Theme | null>(null);

const KEY = "lorx-theme";

/** Follows the system appearance unless the user picks one in You → Appearance, which persists. */
export function ThemeProvider({ children }: { children: ReactNode }) {
  const system = useColorScheme() === "dark" ? "dark" : "light";
  const [override, setOverrideState] = useState<Scheme | null>(null);
  useEffect(() => {
    AsyncStorage.getItem(KEY)
      .then((v) => (v === "light" || v === "dark") && setOverrideState(v))
      .catch(() => {});
  }, []);
  const setOverride = useCallback((s: Scheme | null) => {
    setOverrideState(s);
    (s ? AsyncStorage.setItem(KEY, s) : AsyncStorage.removeItem(KEY)).catch(() => {});
  }, []);
  const scheme = override ?? system;
  const value = useMemo(() => ({ scheme, c: scheme === "dark" ? dark : light, setOverride, override }), [scheme, override, setOverride]);
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme(): Theme {
  const t = useContext(ThemeContext);
  if (!t) throw new Error("useTheme outside ThemeProvider");
  return t;
}

/** Mixes two #rrggbb colours in sRGB, like CSS color-mix(in srgb, a p%, b). */
export function mix(a: string, b: string, p: number): string {
  const h = (s: string) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));
  const [x, y] = [h(a), h(b)];
  return "#" + x.map((v, i) => Math.round(v * p + y[i] * (1 - p)).toString(16).padStart(2, "0")).join("");
}

/** #rrggbb with an alpha, for the design's `oklch(0 0 0 / .35)`-style overlays. */
export function alpha(hex: string, a: number): string {
  return hex.slice(0, 7) + Math.round(a * 255).toString(16).padStart(2, "0");
}
