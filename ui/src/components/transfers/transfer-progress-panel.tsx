import type { TransferJobDto, TransferProgressDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";
import { isFromDevice } from "../../utilities/transfers/ends";
import { timeLeftWords, fraction, statusWords } from "../../utilities/transfers/transfer-words";
import { SpeedRing } from "../common/feedback/speed-ring";
import { BottleneckHint } from "./bottleneck-hint";
import { LanesView } from "./lanes-view";

export interface TransferProgressPanelProps {
  job: TransferJobDto;
  progress?: TransferProgressDto;
}

const number = new Intl.NumberFormat();

/** The big view: ring with percent and speed, counters, current file, originals removed in a move, lanes. */
export function TransferProgressPanel({ job, progress }: TransferProgressPanelProps) {
  const status = progress?.status ?? job.status;
  const device = job.deviceName ?? "the device";
  const fromDevice = isFromDevice(job.sources);
  const sentFiles = progress?.sentFiles ?? job.sentFiles + job.alreadyThereFiles;
  const totalFiles = progress?.totalFiles ?? job.totalFiles;
  const left = progress ? timeLeftWords(progress.eta) : undefined;
  return (
    <section aria-label="Progress" className="flex flex-col items-center gap-5">
      <SpeedRing
        value={fraction(job, progress)}
        label={statusWords(status, job.mode, device, fromDevice)}
        speed={status === "running" && progress ? `${formatBytes(progress.currentSpeed)}/s` : undefined}
        detail={[`${number.format(sentFiles)} of ${number.format(totalFiles)} files`, status === "running" ? left : undefined]
          .filter(Boolean)
          .join(" · ")}
        size={180}
      />
      {progress?.currentItem && status === "running" && (
        <p className="max-w-full truncate text-[13px] text-muted" title={progress.currentItem}>
          {progress.currentItem}
        </p>
      )}
      <dl className="grid w-full max-w-md grid-cols-2 gap-x-4 gap-y-1 text-[14px]">
        <dt className="text-muted">{fromDevice ? "Received" : "Sent"}</dt>
        <dd className="tabular-nums">
          {formatBytes(progress?.sentBytes ?? job.sentBytes)} of {formatBytes(progress?.totalBytes ?? job.totalBytes)}
        </dd>
        {progress && progress.filesPerSecond > 0 && (
          <>
            <dt className="text-muted">Files per second</dt>
            <dd className="tabular-nums">{Math.round(progress.filesPerSecond)}</dd>
          </>
        )}
        {job.mode === "move" && (
          <>
            <dt className="text-muted">Originals removed</dt>
            <dd className="tabular-nums">{number.format(progress?.removedOriginals ?? job.removedOriginals)}</dd>
          </>
        )}
      </dl>
      {progress && status === "running" && <BottleneckHint bottleneck={progress.bottleneck} />}
      {progress && <LanesView lanes={progress.lanes} />}
    </section>
  );
}
