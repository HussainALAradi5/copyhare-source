import { motion } from "motion/react";
import type { TransferJobDto, TransferProgressDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { canPause, canResume, isActive } from "../../interfaces/enums/transfers/transfer-enums";
import { messageFor } from "../../services/feedback";
import { formatBytes } from "../../utilities/common/format-bytes";
import { isFromDevice } from "../../utilities/transfers/ends";
import { timeLeftWords, fraction, pausingOf, sourcesName, statusWords } from "../../utilities/transfers/transfer-words";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";
import { FirstButton } from "./first-button";
import { LimitMenu } from "./limit-menu";
import { SpeedBadges } from "./speed-badges";

export interface QueueItemProps {
  job: TransferJobDto;
  progress?: TransferProgressDto;
  position?: number;
  /** Another copy of its device is in the queue, so one can go first. */
  several?: boolean;
  onOpen: (job: TransferJobDto) => void;
  onPause: (job: TransferJobDto, now: boolean) => void;
  onResume: (job: TransferJobDto) => void;
  onCancel: (job: TransferJobDto) => void;
  onFirst: (job: TransferJobDto, first: boolean) => void;
  onLimit: (job: TransferJobDto, limit: number) => void;
}

/** One job: name, direction, device, status words, a thin bar, speed and time left, controls. */
export function QueueItem({ job, progress, position, several = false, onOpen, onPause, onResume, onCancel, onFirst, onLimit }: QueueItemProps) {
  const status = progress?.status ?? job.status;
  const share = fraction(job, progress);
  const percent = Math.round(share * 100);
  const name = sourcesName(job.sources);
  const fromDevice = isFromDevice(job.sources);
  const pausing = pausingOf(status, job, progress);
  const returned = status === "paused" && (progress?.errorCode ?? job.errorCode) === "DEVICE_RETURNED";
  const words = pausing ? `Pausing. ${pausing.detail}` : returned ? messageFor({ code: "DEVICE_RETURNED" }) : statusWords(status, job.mode, job.deviceName, fromDevice);
  const waiting = status === "waitingForDevice";
  return (
    <motion.li
      layout
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, height: 0 }}
      aria-label={`${name}, ${fromDevice ? "from" : "to"} ${job.deviceName ?? "device"}, ${words}, ${percent} percent`}
      className="sheet flex flex-col gap-2 rounded-lg p-4"
    >
      <div className="flex items-center gap-3">
        <AppIcon name={job.mode === "move" ? "cut" : "transfers"} />
        <button type="button" onClick={() => onOpen(job)} className="min-w-0 flex-1 text-left">
          <span className="block truncate font-display text-[18px] font-bold">{name}</span>
          <span className={`block truncate text-[13px] ${waiting ? "animate-pulse text-warning" : "text-muted"}`}>
            {position ? `${position}. ` : ""}
            {words}
          </span>
        </button>
        {isActive(status) && <SpeedBadges first={job.goesFirst} limit={job.speedLimit} />}
        <span className="tabular-nums text-[14px] font-medium">{percent}%</span>
        {isActive(status) && (
          <span className="flex shrink-0">
            {several && <FirstButton name={name} first={job.goesFirst} onFirst={(first) => onFirst(job, first)} />}
            <LimitMenu name={name} limit={job.speedLimit} onLimit={(limit) => onLimit(job, limit)} />
          </span>
        )}
        {pausing?.long && <Button onClick={() => onPause(job, true)}>Pause now</Button>}
        {canPause(status) && !pausing && (
          <Button label="Pause" onClick={() => onPause(job, false)}>
            <AppIcon name="pause" size={16} />
          </Button>
        )}
        {canResume(status) && (
          <Button label="Resume" onClick={() => onResume(job)}>
            <AppIcon name="play" size={16} />
          </Button>
        )}
        {isActive(status) && (
          <Button variant="ghost" label="Cancel" onClick={() => onCancel(job)}>
            <AppIcon name="close" size={16} />
          </Button>
        )}
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-line" aria-hidden>
        <div className="brand-bg h-full rounded-full transition-[width] duration-300" style={{ width: `${percent}%` }} />
      </div>
      {progress && status === "running" && (
        <p className="text-[12px] tabular-nums text-muted">
          {[`${formatBytes(progress.currentSpeed)}/s`, timeLeftWords(progress.eta)].filter(Boolean).join(" · ")}
        </p>
      )}
    </motion.li>
  );
}
