import { create } from "zustand";
import type { Settings, SettingsDto } from "../../interfaces/dtos/settings/settings-dto";
import { toAppError, type AppError } from "../../services/common/app-error";
import { confirm, messageFor, notify } from "../../services/feedback";
import { historyService } from "../../services/history/history-service";
import { resetDisplay } from "../../services/settings/display-settings";
import { settingsService } from "../../services/settings/settings-service";
import { historyWords } from "../../utilities/settings/settings-words";

interface SettingsState {
  settings: SettingsDto | null;
  error: AppError | null;
  load: () => Promise<void>;
  /** Shows the new value at once and saves it; when that fails the old one comes back, with the message. */
  change: <K extends keyof Settings>(key: K, value: Settings[K]) => Promise<void>;
  /** A shorter time asks first when copies would go now. */
  keepHistory: (days: number) => Promise<void>;
  /** Asks, then everything goes back to how it was at first. */
  reset: () => Promise<void>;
}

const failed = (reason: unknown) => notify("error", messageFor(toAppError(reason)));

export const useSettingsStore = create<SettingsState>((set, get) => ({
  settings: null,
  error: null,

  load: async () => {
    try {
      set({ settings: await settingsService.load(), error: null });
    } catch (reason) {
      set({ error: toAppError(reason) });
    }
  },

  change: async (key, value) => {
    const before = get().settings;
    if (!before || before[key] === value) return;
    set({ settings: { ...before, [key]: value } });
    try {
      const saved = await settingsService.update(key, value);
      // Only this one: another change may be on its way.
      set((state) => ({ settings: state.settings && { ...state.settings, [key]: saved[key] } }));
    } catch (reason) {
      set((state) => ({ settings: state.settings && { ...state.settings, [key]: before[key] } }));
      failed(reason);
    }
  },

  keepHistory: async (days) => {
    try {
      const old = days > 0 ? await historyService.countOld(days) : 0;
      if (old > 0) {
        const ok = await confirm({
          title: "Remove older copies from history?",
          message: `${old === 1 ? "1 copy is" : `${old.toLocaleString("en")} copies are`} older than ${historyWords(days)}. The copied files stay where they are.`,
          confirmLabel: "Remove",
          danger: true,
        });
        if (!ok) return;
      }
    } catch (reason) {
      failed(reason);
      return;
    }
    await get().change("historyDays", days);
  },

  reset: async () => {
    const ok = await confirm({
      title: "Return everything to default?",
      message: "The look and every setting on this page go back to how they were at first. Replace Windows copy, the adb.exe you chose, presets, bookmarks, and history stay as they are.",
      confirmLabel: "Return to default",
    });
    if (!ok) return;
    try {
      set({ settings: await settingsService.reset(), error: null });
      resetDisplay();
      notify("success", "Everything is back to default.");
    } catch (reason) {
      failed(reason);
    }
  },
}));
