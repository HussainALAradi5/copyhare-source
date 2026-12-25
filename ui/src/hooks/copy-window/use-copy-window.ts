import { useCallback, useEffect, useState } from "react";
import { EVENTS } from "../../config/events";
import type { PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import type { TransferDetailDto, TransferJobDto, TransferProgressDto, TransferStatusEventDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { isActive } from "../../interfaces/enums/transfers/transfer-enums";
import { toAppError, type AppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { shellService } from "../../services/shell/shell-service";
import { transferService } from "../../services/transfers/transfer-service";
import { useSpeedSamples } from "../transfers/use-speed-samples";
import { withStatus } from "../../utilities/transfers/transfer-words";

/** One paste and its transfer, live. Events are heard before the first load, so none is missed. */
export function useCopyWindow(pasteId: string) {
  const [paste, setPaste] = useState<PasteDto | null>(null);
  const [detail, setDetail] = useState<TransferDetailDto | null>(null);
  const [progress, setProgress] = useState<Record<string, TransferProgressDto>>({});
  const [status, setStatus] = useState<Record<string, TransferStatusEventDto>>({});
  const [queue, setQueue] = useState<TransferJobDto[]>([]);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let active = true;
    const stops = [
      subscribe<PasteDto>(EVENTS.shell.paste, (next) => active && next.id === pasteId && setPaste(next)),
      subscribe<TransferProgressDto>(EVENTS.transfers.progress, (next) => active && setProgress((all) => ({ ...all, [next.id]: next }))),
      subscribe<TransferStatusEventDto>(EVENTS.transfers.status, (next) => {
        if (!active) return;
        setStatus((all) => ({ ...all, [next.id]: next }));
        setProgress((all) => {
          const last = all[next.id];
          return last ? { ...all, [next.id]: withStatus(last, next) } : all;
        });
      }),
      // Only the queue says what the user chose for the speed and, before the first progress, that it is pausing.
      subscribe<TransferJobDto[]>(EVENTS.transfers.queue, (next) => active && setQueue(next)),
    ];
    void Promise.all(stops)
      .then(() => shellService.getPaste(pasteId))
      .then(
        (loaded) => active && setPaste(loaded),
        (reason: unknown) => active && setError(toAppError(reason)),
      );
    return () => {
      active = false;
      stops.forEach((stop) => void stop.then((fn) => fn()));
    };
  }, [pasteId]);

  const jobId = paste?.job?.id;
  const lastStatus = jobId ? status[jobId]?.status : undefined;
  // The numbers of a finished transfer and its report come with a load, not with an event.
  useEffect(() => {
    if (!jobId) return;
    let active = true;
    transferService.get(jobId).then(
      (loaded) => active && setDetail(loaded),
      (reason: unknown) => active && setError(toAppError(reason)),
    );
    return () => {
      active = false;
    };
  }, [jobId, lastStatus]);

  const act = useCallback(async (action: () => Promise<unknown>) => {
    try {
      setError(null);
      await action();
    } catch (reason) {
      setError(toAppError(reason));
    }
  }, []);

  const loadedJob = detail?.job ?? paste?.job;
  const queued = queue.find((j) => j.id === loadedJob?.id);
  const job = loadedJob && {
    ...loadedJob,
    pausing: queued?.pausing ?? false,
    goesFirst: (queued ?? loadedJob).goesFirst,
    speedLimit: (queued ?? loadedJob).speedLimit,
  };
  const live = jobId ? (progress[jobId] ?? detail?.progress) : undefined;
  const samples = useSpeedSamples(detail?.samples, live?.sample);
  return {
    paste,
    job,
    samples: detail?.report?.speedSamples ?? samples,
    // After the end, the loaded job is newer than the last progress event.
    progress: job && isActive(job.status) ? live : undefined,
    report: detail?.report,
    error,
    act,
  };
}
