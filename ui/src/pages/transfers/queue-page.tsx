import { AnimatePresence } from "motion/react";
import { useNavigate } from "react-router";
import { Button } from "../../components/common/button/button";
import { EmptyState } from "../../components/common/feedback/empty-state";
import { ErrorState } from "../../components/common/feedback/error-state";
import { AppIcon } from "../../components/common/icon/app-icon";
import { Slide } from "../../components/common/motion/slide";
import { QueueItem } from "../../components/transfers/queue-item";
import { WaitingForDeviceCard } from "../../components/transfers/waiting-for-device-card";
import type { TransferJobDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { messageFor } from "../../services/feedback";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { deviceIdOf } from "../../utilities/transfers/ends";

/** Every active transfer, grouped by device (copyhare-docs: ui/pages/transfers/queue.md). */
export function QueuePage() {
  const navigate = useNavigate();
  const { queue, progress, loaded, error, reload, pause, resume, cancel, setFirst, setLimit, setEqualSpeed, openSheet } = useTransfersStore();
  const groups = new Map<string, TransferJobDto[]>();
  for (const job of queue) {
    const key = deviceIdOf(job) ?? job.destination.path;
    groups.set(key, [...(groups.get(key) ?? []), job]);
  }
  const interrupted = queue.filter((j) => j.status === "paused" && j.errorCode === "INTERRUPTED");
  const newTransfer = (
    <Button variant="primary" onClick={() => openSheet({ sources: [] })}>
      <AppIcon name="plus" size={16} /> New transfer
    </Button>
  );

  return (
    <div className="flex flex-col gap-6">
      <Slide className="flex flex-wrap items-end justify-between gap-4">
        <h1 className="font-display text-[34px] font-bold leading-tight">Transfers</h1>
        {queue.length > 0 && (
          <div className="flex gap-2">
            {queue.some((job) => job.goesFirst || job.speedLimit > 0) && <Button onClick={() => void setEqualSpeed()}>Equal speed</Button>}
            {newTransfer}
          </div>
        )}
      </Slide>
      {error && <ErrorState message={messageFor(error)} onRetry={() => void reload()} />}
      {loaded && !error && queue.length === 0 && (
        <EmptyState title="Nothing copying right now" text="Choose folders and where they go, or press F5 in Browse." action={newTransfer} />
      )}
      {interrupted.length > 0 && (
        <div role="status" className="sheet flex items-center justify-between gap-3 rounded-lg p-4">
          <span>
            {interrupted.length === 1 ? "A transfer was" : `${interrupted.length} transfers were`} interrupted when the app closed.
          </span>
          <Button variant="primary" onClick={() => interrupted.forEach((job) => void resume(job))}>
            Resume {interrupted.length === 1 ? "it" : "all"}
          </Button>
        </div>
      )}
      {[...groups.entries()].map(([key, jobs]) => {
        const device = jobs[0]?.deviceName ?? "Device";
        const waiting = jobs.some((j) => (progress[j.id]?.status ?? j.status) === "waitingForDevice");
        return (
          <section key={key} aria-label={device} className="flex flex-col gap-3">
            <h2 className="eyebrow">{device}</h2>
            {waiting && <WaitingForDeviceCard device={device} mode={jobs[0]!.mode} silent={jobs.some((j) => (progress[j.id]?.errorCode ?? j.errorCode) === "DEVICE_NOT_ANSWERING")} />}
            <ul className="flex flex-col gap-3">
              <AnimatePresence initial={false}>
                {jobs.map((job, index) => (
                  <QueueItem
                    key={job.id}
                    job={job}
                    progress={progress[job.id]}
                    position={job.status === "queued" ? jobs.slice(0, index + 1).filter((j) => j.status === "queued").length : undefined}
                    onOpen={(j) => void navigate(`/transfers/${j.id}`)}
                    onPause={(j, now) => void pause(j, now)}
                    onResume={(j) => void resume(j)}
                    onCancel={(j) => void cancel(j)}
                    several={jobs.length > 1}
                    onFirst={(j, first) => void setFirst(j, first)}
                    onLimit={(j, limit) => void setLimit(j, limit)}
                  />
                ))}
              </AnimatePresence>
            </ul>
          </section>
        );
      })}
    </div>
  );
}
