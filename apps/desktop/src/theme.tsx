import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

export type ThemeChoice = "system" | "light" | "dark";
export type ThemeMode = "light" | "dark";

const STORAGE_KEY = "pcuc-theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

const ThemeContext = createContext<{
  choice: ThemeChoice;
  mode: ThemeMode;
  setChoice: (choice: ThemeChoice) => void;
} | null>(null);

function readChoice(): ThemeChoice {
  const saved = localStorage.getItem(STORAGE_KEY);
  return saved === "light" || saved === "dark" ? saved : "system";
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [choice, setChoice] = useState(readChoice);
  const [systemDark, setSystemDark] = useState(() => matchMedia(DARK_QUERY).matches);
  const mode: ThemeMode = choice === "system" ? (systemDark ? "dark" : "light") : choice;

  useEffect(() => {
    const query = matchMedia(DARK_QUERY);
    const update = () => setSystemDark(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = mode;
    localStorage.setItem(STORAGE_KEY, choice);
    if (isTauri()) {
      void getCurrentWindow().setTheme(choice === "system" ? null : mode);
    }
  }, [choice, mode]);

  const value = useMemo(() => ({ choice, mode, setChoice }), [choice, mode]);
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme() {
  const theme = useContext(ThemeContext);
  if (!theme) {
    throw new Error("useTheme must be used inside ThemeProvider");
  }
  return theme;
}
