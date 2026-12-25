import { create } from "zustand";
import { EVENTS } from "../../config/events";
import type { UpdateProgressDto, UpdateStateDto } from "../../interfaces/dtos/updates/update-dtos";
import { toAppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { messageFor, notify } from "../../services/feedback";
import { updateService } from "../../services/updates/update-service";

interface UpdatesState extends UpdateStateDto {
  looking: boolean;
  installing: boolean;
  /** 0 to 1 while an update is downloaded; null when its size is not known. */
  share: number | null;
  /** "Later": the version not to mention again until CopyHare starts anew. */
  later: string | null;
  start: () => () => void;
  look: () => Promise<void>;
  install: () => Promise<void>;
  postpone: () => void;
  closeInstalled: () => Promise<void>;
}

const failed = (reason: unknown) => notify("error", messageFor(toAppError(reason)));

/** Whether a newer version is there, and getting it. */
export const useUpdatesStore = create<UpdatesState>((set, get) => {
  /** Replaces all of it, so that an update no longer there goes away. */
  const take = ({ lastLookAt, ready, installed }: UpdateStateDto) => set({ lastLookAt, ready, installed });
  return {
    looking: false,
    installing: false,
    share: null,
    later: null,

    start: () => {
      const stops = [
        subscribe<UpdateStateDto>(EVENTS.updates.state, take),
        subscribe<UpdateProgressDto>(EVENTS.updates.progress, ({ receivedBytes, totalBytes }) => set({ share: totalBytes ? Math.min(1, receivedBytes / totalBytes) : null })),
      ];
      // Nobody asked, so nothing is said when it fails.
      updateService.state().then(take).catch(() => undefined);
      return () => stops.forEach((stop) => void stop.then((fn) => fn()));
    },

    look: async () => {
      if (get().looking) return;
      set({ looking: true });
      try {
        take(await updateService.look());
        set({ later: null });
      } catch (reason) {
        failed(reason);
      } finally {
        set({ looking: false });
      }
    },

    install: async () => {
      if (get().installing) return;
      set({ installing: true, share: null });
      try {
        await updateService.install();
      } catch (reason) {
        failed(reason);
      } finally {
        set({ installing: false, share: null });
      }
    },

    closeInstalled: async () => {
      try {
        take(await updateService.closeInstalled());
      } catch (reason) {
        failed(reason);
      }
    },

    postpone: () => set((state) => ({ later: state.ready?.version ?? null })),
  };
});
