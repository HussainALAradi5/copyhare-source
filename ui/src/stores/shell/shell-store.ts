import { create } from "zustand";
import { EVENTS } from "../../config/events";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { ExplorerPasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import { toAppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { messageFor, notify } from "../../services/feedback";
import { shellService } from "../../services/shell/shell-service";

interface ShellState {
  /** The switch "Replace Windows copy"; null until loaded. */
  explorerPaste: ExplorerPasteDto["state"] | null;
  /** Why it is off although the user turned it on. */
  explorerPasteError: string | null;
  changing: boolean;
  /** The device folder open in Browse, offered first when files are dropped. */
  openFolder: LocationDto | null;
  setOpenFolder: (folder: LocationDto | null) => void;
  /** Loads the switch and follows it (the tray can change it too); returns the cleanup. */
  start: () => () => void;
  setExplorerPaste: (on: boolean) => Promise<void>;
}

export const useShellStore = create<ShellState>((set) => ({
  explorerPaste: null,
  explorerPasteError: null,
  changing: false,
  openFolder: null,
  setOpenFolder: (openFolder) => set({ openFolder }),

  start: () => {
    let active = true;
    const stop = subscribe<ExplorerPasteDto>(EVENTS.shell.explorerPaste, ({ state, errorCode }) => active && set({ explorerPaste: state, explorerPasteError: errorCode ?? null }));
    shellService.getExplorerPaste().then(
      ({ state, errorCode }) => {
        if (!active) return;
        set({ explorerPaste: state, explorerPasteError: errorCode ?? null });
        if (errorCode) notify("error", messageFor({ code: errorCode }));
      },
      (reason: unknown) => notify("error", messageFor(toAppError(reason))),
    );
    return () => {
      active = false;
      void stop.then((fn) => fn());
    };
  },

  setExplorerPaste: async (on) => {
    set({ changing: true });
    try {
      const { state } = await shellService.setExplorerPaste(on);
      set({ explorerPaste: state, explorerPasteError: null });
      notify("success", on ? "CopyHare now does the copying when you paste onto your device in Explorer." : "Windows does the copying again.");
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    } finally {
      set({ changing: false });
    }
  },
}));
