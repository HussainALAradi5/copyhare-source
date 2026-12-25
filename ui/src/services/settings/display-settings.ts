import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { backgroundChoice } from "../theme/background-service";
import { followTheme, setTheme, themeChoice } from "../theme/theme-service";
import { savedChoice } from "./saved-choice";

/** Percent of the normal size; Windows' own text size is applied on top. */
export type TextSize = "100" | "112" | "125" | "150";
/** How the copy window opens. */
export type CopyWindowView = "small" | "large";
/** The progress bar of the copy window. */
export type BarStyle = "plane" | "classic";

export const textSizeChoice = savedChoice<TextSize>("copyhare.textSize", ["100", "112", "125", "150"], "100");
export const copyViewChoice = savedChoice<CopyWindowView>("copyhare.copyView", ["small", "large"], "small");
export const barStyleChoice = savedChoice<BarStyle>("copyhare.barStyle", ["plane", "classic"], "plane");

const ALL = [themeChoice, backgroundChoice, textSizeChoice, copyViewChoice, barStyleChoice];

/** Zooms the whole window, so nothing in it keeps its old size. */
async function applyTextSize(): Promise<void> {
  if (!isTauri()) return;
  await getCurrentWebview()
    .setZoom(Number(textSizeChoice.get()) / 100)
    .catch((reason: unknown) => console.error("text size not applied", reason));
}

/** Applies the look before the first page shows, and follows changes made in either window. */
export async function startDisplay(): Promise<void> {
  followTheme();
  textSizeChoice.subscribe(() => void applyTextSize());
  if (textSizeChoice.get() !== textSizeChoice.standard) await applyTextSize();
}

/** Whether every choice here is the standard one, re-rendering when that changes. */
export function useIsStandardDisplay(): boolean {
  return [themeChoice.use() === themeChoice.standard, backgroundChoice.use() === backgroundChoice.standard, textSizeChoice.use() === textSizeChoice.standard, copyViewChoice.use() === copyViewChoice.standard, barStyleChoice.use() === barStyleChoice.standard].every(Boolean);
}

/** Every choice here back to the standard one. */
export function resetDisplay(): void {
  ALL.forEach((choice) => choice.clear());
  setTheme(themeChoice.standard);
}
