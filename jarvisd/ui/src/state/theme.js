import { writable } from "svelte/store";

export const ACCENTS = [
  { id: "orange", label: "Кварц", hex: "#d99b70" },
  { id: "smoked", label: "Дымка", hex: "#f4f1ea" },
  { id: "emerald", label: "Хвоя", hex: "#94d6b0" },
  { id: "blue", label: "Вечер", hex: "#9cc4f2" },
  { id: "violet", label: "Сумерки", hex: "#c0aeec" },
  { id: "rose", label: "Угли", hex: "#eb9e96" },
];

const THEME_KEY = "jarvis.theme";
const ACCENT_KEY = "jarvis.accent";
const VALID_ACCENTS = new Map(ACCENTS.map((a) => [a.id, a.hex]));

export const themeState = writable({ mode: "dark", accent: "orange" });

function applyDom(mode, accent) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.dataset.theme = mode === "light" ? "light" : "dark";
  if (accent && accent !== "orange") root.dataset.accent = accent;
  else delete root.dataset.accent;

  const metaTheme = document.querySelector('meta[name="theme-color"]');
  if (metaTheme) metaTheme.setAttribute("content", mode === "light" ? "#f1efe8" : "#121110");
  const metaScheme = document.querySelector('meta[name="color-scheme"]');
  if (metaScheme) metaScheme.setAttribute("content", mode === "light" ? "light" : "dark");

  const hex = VALID_ACCENTS.get(accent) || "#d99b70";
  document.querySelectorAll("#spark-fill stop").forEach((stop) => {
    stop.setAttribute("stop-color", hex);
  });
}

export function initTheme() {
  let mode = "dark";
  let accent = "orange";
  try {
    const savedMode = localStorage.getItem(THEME_KEY);
    if (savedMode === "light" || savedMode === "dark") mode = savedMode;
    const savedAccent = localStorage.getItem(ACCENT_KEY);
    if (savedAccent && VALID_ACCENTS.has(savedAccent)) accent = savedAccent;
  } catch { /* ignore storage errors */ }
  applyDom(mode, accent);
  themeState.set({ mode, accent });
}

export function setThemeMode(mode) {
  const nextMode = mode === "light" ? "light" : "dark";
  try { localStorage.setItem(THEME_KEY, nextMode); } catch { /* ignore */ }
  themeState.update((cur) => {
    applyDom(nextMode, cur.accent);
    return { ...cur, mode: nextMode };
  });
}

export function toggleThemeMode() {
  themeState.update((cur) => {
    const nextMode = cur.mode === "dark" ? "light" : "dark";
    try { localStorage.setItem(THEME_KEY, nextMode); } catch { /* ignore */ }
    applyDom(nextMode, cur.accent);
    return { ...cur, mode: nextMode };
  });
}

export function setAccent(accent) {
  const next = VALID_ACCENTS.has(accent) ? accent : "orange";
  try { localStorage.setItem(ACCENT_KEY, next); } catch { /* ignore */ }
  themeState.update((cur) => {
    applyDom(cur.mode, next);
    return { ...cur, accent: next };
  });
}
