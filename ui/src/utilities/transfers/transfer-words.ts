import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { FileIssueDto, TransferJobDto, TransferProgressDto, TransferStatusEventDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { Bottleneck, FileIssueKind, TransferMode, TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";

/** A status in a few words, for queue rows and the detail heading. `fromDevice`: the files come to this PC. */
export function statusWords(status: TransferStatus, mode: TransferMode, device = "the device", fromDevice = false): string {
  const sending = mode === "move" ? "Moving" : "Copying";
  switch (status) {
    case "queued":
      return "Queued";
    case "preparing":
      return fromDevice ? `Listing the files on ${device}` : `Checking what is already on ${device}`;
    case "running":
      return `${sending} ${fromDevice ? "from" : "to"} ${device}`;
    case "paused":
      return "Paused";
    case "waitingForDevice":
      return `Waiting for ${device}`;
    case "verifying":
      return "Checking every file";
    case "completed":
      return mode === "move" ? "Moved" : "Done";
    case "completedWithIssues":
      return "Done, with notes";
    case "failed":
      return "Stopped";
    case "cancelled":
      return "Cancelled";
  }
}

/** One plain sentence for what limits the speed. */
export function bottleneckWords(bottleneck: Bottleneck): string | null {
  switch (bottleneck) {
    case "pcReads":
      return "The PC's disk is the limit: many small files take time to open.";
    case "link":
      return "The cable is the limit. A USB 3 cable and port would be faster.";
    case "deviceStorage":
      return "The device's storage is the limit: it works as fast as it can.";
    case "pcWrites":
      return "The PC's disk is the limit while writing.";
    case "none":
      return null;
  }
}

export const ISSUE_WORDS: Record<FileIssueKind, string> = {
  locked: "Open in another program",
  changed: "Changed while copying",
  accessDenied: "No permission to read",
  tooLarge: "Over 4 GB for FAT32",
  skippedLink: "A link, not copied",
  skippedHidden: "Hidden, not copied",
  renamed: "Renamed",
  mismatch: "Copy did not match",
  originalChanged: "Original kept: it changed after copying",
  originalNotRemoved: "Original kept: it could not be removed",
};

/** Why a file is on the notes list. */
export function issueWords({ kind, code, newName }: FileIssueDto): string {
  if (kind === "renamed" && newName) return `Now ${newName}: Windows does not allow the name`;
  if (code === "NAME_TAKEN") return "Original kept: on Windows its name is the same as another file's";
  return ISSUE_WORDS[kind];
}

/** `2 h 5 min`, `9 min`, `40 s`. */
export function formatDuration(seconds: number | undefined): string {
  if (seconds === undefined || !Number.isFinite(seconds)) return "";
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s} s`;
  const minutes = Math.round(s / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest ? `${hours} h ${rest} min` : `${hours} h`;
}

/** 0 to 1, from the live progress when there is one. */
export function fraction(job: Pick<TransferJobDto, "sentBytes" | "totalBytes">, progress?: TransferProgressDto): number {
  const sent = progress?.sentBytes ?? job.sentBytes;
  const total = progress?.totalBytes ?? job.totalBytes;
  if (total <= 0) return job.sentBytes > 0 || (progress && progress.totalFiles === 0) ? 1 : 0;
  return Math.min(1, Math.max(0, sent / total));
}

/** The last part of a path, PC or device. */
export function baseName(path: string): string {
  const parts = path.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** "Island" or "Island and 2 more". */
export function sourcesName(sources: LocationDto[]): string {
  if (sources.length === 0) return "Nothing";
  const first = baseName(sources[0]!.path);
  return sources.length === 1 ? first : `${first} and ${sources.length - 1} more`;
}

/** From this many seconds on, waiting for the current file is worth a choice. */
const LONG_FILE_SECONDS = 3;

export interface Pausing {
  /** Shown while the current files end. */
  detail: string;
  /** Whether to offer Pause now. */
  long: boolean;
}

/** Whether a transfer is between Pause and Paused, and what to say meanwhile. */
export function pausingOf(status: TransferStatus | undefined, job?: Pick<TransferJobDto, "pausing">, progress?: TransferProgressDto): Pausing | null {
  if (status !== "preparing" && status !== "running") return null;
  if (!progress?.pausing && !job?.pausing) return null;
  const seconds = progress?.pauseSeconds ?? 0;
  if (seconds <= LONG_FILE_SECONDS) return { detail: "Finishing the current file", long: false };
  return { detail: `This file ends in ${formatDuration(seconds)}. Pause now copies it again from its start.`, long: true };
}

/** A status event is newer than the last progress, which may say the opposite until the next one. */
export function withStatus(progress: TransferProgressDto, event: TransferStatusEventDto): TransferProgressDto {
  return { ...progress, status: event.status, errorCode: event.errorCode, pausing: false, pauseSeconds: undefined };
}

/** For a running copy: the time left, or that it is not known yet. */
export function timeLeftWords(seconds?: number): string {
  if (seconds === undefined) return "working out the time";
  const left = formatDuration(seconds);
  return left && `${left} left`;
}
