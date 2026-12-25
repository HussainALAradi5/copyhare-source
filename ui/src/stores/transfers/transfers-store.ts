import { create } from "zustand";
import { EVENTS } from "../../config/events";
import type {
  TransferJobDto,
  TransferProgressDto,
  TransferStatusEventDto,
} from "../../interfaces/dtos/transfers/transfer-dtos";
import { toAppError, type AppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { confirm, messageFor, notify } from "../../services/feedback";
import { transferService } from "../../services/transfers/transfer-service";
import { isFromDevice } from "../../utilities/transfers/ends";
import { baseName, statusWords, withStatus } from "../../utilities/transfers/transfer-words";
import { announce } from "../common/announcer-store";

interface TransfersState {
  /** Active jobs in queue order, grouped by device. */
  queue: TransferJobDto[];
  /** Latest progress per job id. */
  progress: Record<string, TransferProgressDto>;
  /** The last status event per job, finished ones included, so a detail page sees the end. */
  lastStatus: Record<string, TransferStatusEventDto>;
  loaded: boolean;
  error: AppError | null;
  /** The new transfer sheet's starting values, when it is open. */
  sheet: { sources: TransferJobDto["sources"]; destination?: TransferJobDto["destination"]; mode?: TransferJobDto["mode"] } | null;
  start: () => () => void;
  reload: () => Promise<void>;
  resume: (job: TransferJobDto) => Promise<void>;
  pause: (job: TransferJobDto, now?: boolean) => Promise<void>;
  setFirst: (job: TransferJobDto, first: boolean) => Promise<void>;
  setLimit: (job: TransferJobDto, limit: number) => Promise<void>;
  setEqualSpeed: () => Promise<void>;
  cancel: (job: TransferJobDto) => Promise<void>;
  openSheet: (sheet: TransfersState["sheet"]) => void;
  closeSheet: () => void;
}

/** Status events say what changed in a sentence for the live region. */
function spoken(event: TransferStatusEventDto, job?: TransferJobDto): string {
  return statusWords(event.status, event.mode, job?.deviceName, job && isFromDevice(job.sources));
}

export const useTransfersStore = create<TransfersState>((set, get) => {
  /** The queue event brings the result; an error is shown and the queue read again. */
  const run = async (action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
      void get().reload();
    }
  };
  return {
  queue: [],
  progress: {},
  lastStatus: {},
  loaded: false,
  error: null,
  sheet: null,

  start: () => {
    let active = true;
    const stops = [
      subscribe<TransferJobDto[]>(EVENTS.transfers.queue, (queue) => active && set({ queue, loaded: true })),
      subscribe<TransferProgressDto>(EVENTS.transfers.progress, (progress) => {
        if (active) set({ progress: { ...get().progress, [progress.id]: progress } });
      }),
      subscribe<TransferStatusEventDto>(EVENTS.transfers.status, (event) => {
        if (!active) return;
        const job = get().queue.find((j) => j.id === event.id);
        const last = get().progress[event.id];
        set({
          lastStatus: { ...get().lastStatus, [event.id]: event },
          ...(last && { progress: { ...get().progress, [event.id]: withStatus(last, event) } }),
        });
        announce(spoken(event, job));
        if (event.status === "failed" && event.errorCode) notify("error", messageFor({ code: event.errorCode }));
      }),
    ];
    void get().reload();
    return () => {
      active = false;
      stops.forEach((stop) => void stop.then((fn) => fn()));
    };
  },

  reload: async () => {
    try {
      set({ queue: await transferService.queue(), loaded: true, error: null });
    } catch (reason) {
      set({ error: toAppError(reason), loaded: true });
    }
  },

  resume: (job) => run(() => transferService.resume(job.id)),
  pause: (job, now = false) => run(() => transferService.pause(job.id, now)),
  setFirst: (job, first) => run(() => transferService.setFirst(job.id, first)),
  setLimit: (job, limit) => run(() => transferService.setSpeedLimit(job.id, limit)),
  setEqualSpeed: () => run(() => transferService.setEqualSpeed()),

  cancel: async (job) => {
    const moving = job.mode === "move";
    const device = job.deviceName ?? "the device";
    const [to, from] = isFromDevice(job.sources) ? [baseName(job.destination.path), device] : [device, "this PC"];
    const ok = await confirm({
      title: "Cancel this transfer?",
      message: moving
        ? `Files already moved to ${to} stay there. Every original not yet removed stays on ${from}.`
        : `Files already copied to ${to} stay there.`,
      confirmLabel: "Cancel transfer",
      cancelLabel: moving ? "Keep moving" : "Keep copying",
      danger: true,
    });
    if (!ok) return;
    try {
      await transferService.cancel(job.id);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
    void get().reload();
  },

  openSheet: (sheet) => set({ sheet }),
  closeSheet: () => set({ sheet: null }),
  };
});
