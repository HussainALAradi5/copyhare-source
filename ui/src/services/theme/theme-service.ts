import { savedChoice } from "../settings/saved-choice";

/** Light or dark: the owner's choice, no "follow the system" mode (decision 0012). */
export type Theme = "light" | "dark";

export const THEME_STORAGE_KEY = "copyhare.theme";
/** Carbon Desk is designed light first (decision 0012). */
export const DEFAULT_THEME: Theme = "light";
const THEME_FADE_MS = 300;

/** The saved theme (read before first paint by `public/theme-boot.js` too); anything else means light. */
export const themeChoice = savedChoice<Theme>(THEME_STORAGE_KEY, ["light", "dark"], DEFAULT_THEME);

export const getTheme = themeChoice.get;

function reducedMotion(): boolean {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/** Sets `data-theme` and the color scheme; colors cross-fade unless motion is reduced. */
export function applyTheme(theme: Theme, animate = true): void {
  const root = document.documentElement;
  if (animate && !reducedMotion()) {
    root.classList.add("theme-transition");
    window.setTimeout(() => root.classList.remove("theme-transition"), THEME_FADE_MS);
  }
  root.dataset.theme = theme;
}

/** Saves the theme and shows it. */
export function setTheme(theme: Theme): void {
  themeChoice.set(theme);
  applyTheme(theme);
}

/** Shows a theme chosen in the other window too; returns the cleanup. */
export function followTheme(): () => void {
  return themeChoice.subscribe(() => {
    const theme = getTheme();
    if (document.documentElement.dataset.theme !== theme) applyTheme(theme);
  });
}

/** The current theme, re-rendering when it changes. */
export const useTheme = themeChoice.use;
