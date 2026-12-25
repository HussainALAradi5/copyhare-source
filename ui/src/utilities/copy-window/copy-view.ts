import type { DriveMedia, PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import type { TransferJobDto, TransferProgressDto, TransferReportDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { canPause, type TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";
import { messageFor } from "../../services/feedback/messages";
import { formatBytes } from "../common/format-bytes";
import { keepWords } from "../transfers/already-there";
import { isFromDevice, placeWords } from "../transfers/ends";
import { formatDuration, fraction, pausingOf, sourcesName, timeLeftWords } from "../transfers/transfer-words";

export type CopyPhase = "preparing" | "conflict" | "noSpace" | "tooLarge" | "running" | "queued" | "paused" | "waiting" | "done" | "notes" | "failed" | "cancelled";
export type Critter = "turtle" | "rabbit" | "fast" | "unplugged" | "flag" | null;

/** Everything the copy window shows, in words. */
export interface CopyView {
  phase: CopyPhase;
  verb: string;
  /** 0 to 1. */
  done: number;
  headline: string;
  detail: string;
  critter: Critter;
  /** Which button stands beside Cancel: Pause, Pause now, or none. */
  pause?: "pause" | "now";
  /** The device came back, and the copy waits for a yes. */
  asks?: boolean;
  /** The current files are ending. */
  pausing?: boolean;
  /** Seconds until the window closes by itself. */
  closesIn?: number;
}

const SLOW = 20_000_000;
const FAST = 80_000_000;

function phaseOf(paste: PasteDto, status: TransferStatus | undefined): CopyPhase {
  if (paste.state === "planning") return "preparing";
  if (paste.state === "failed") return "failed";
  if (paste.state === "needsChoice") {
    if (paste.plan?.destinationExists) return "conflict";
    return paste.plan && paste.plan.shortfallBytes > 0 ? "noSpace" : "tooLarge";
  }
  switch (status) {
    case "queued":
      return "queued";
    case "running":
    case "verifying":
      return "running";
    case "paused":
      return "paused";
    case "waitingForDevice":
      return "waiting";
    case "completed":
      return "done";
    case "completedWithIssues":
      return "notes";
    case "failed":
      return "failed";
    case "cancelled":
      return "cancelled";
    default:
      return "preparing";
  }
}

const count = (n: number) => n.toLocaleString("en");
const files = (n: number) => `${count(n)} ${n === 1 ? "file" : "files"}`;

/** Turns a paste and its transfer into one view. `job` is the newest known, `progress` the live numbers. */
export function copyView(paste: PasteDto, job?: TransferJobDto, progress?: TransferProgressDto, report?: TransferReportDto): CopyView {
  const status = progress?.status ?? job?.status;
  const phase = phaseOf(paste, status);
  const device = paste.deviceName;
  const move = paste.mode === "move";
  const done = job ? fraction(job, progress) : 0;
  const percent = `${Math.floor(done * 100)}%`;
  const name = sourcesName(paste.sources);
  const ended = phase === "done" || phase === "notes";
  const fromDevice = isFromDevice(paste.sources);
  const place = placeWords(paste, device);
  const verb = `${move ? (ended ? "Moved" : "Moving") : ended ? "Copied" : "Copying"} ${fromDevice ? "from" : "to"}`;
  const sentFiles = progress?.sentFiles ?? job?.sentFiles ?? 0;
  const totalFiles = progress?.totalFiles ?? job?.totalFiles ?? 0;
  const pausing = job && pausingOf(status, job, progress);
  const pause = pausing ? (pausing.long ? ("now" as const) : undefined) : job && status && canPause(status) ? ("pause" as const) : undefined;
  const base = { phase, verb, done, critter: null as Critter, pause, pausing: Boolean(pausing) };
  if (pausing) return { ...base, headline: `${percent} · pausing`, detail: pausing.detail };

  switch (phase) {
    case "preparing":
      return { ...base, done: 0, headline: "Getting ready", detail: `Skipping files already ${place}` };
    case "conflict":
      return { ...base, done: 0, headline: `${name} ${paste.sources.length > 1 ? "are" : "is"} already ${place}`, detail: keepWords(paste.plan, paste.mode) };
    case "noSpace":
      return {
        ...base,
        done: 0,
        headline: `Not enough space ${place}`,
        detail: `${formatBytes(paste.plan?.shortfallBytes ?? 0)} more is needed. Nothing was copied yet.`,
      };
    case "tooLarge":
      return { ...base, done: 0, headline: "Some files are over 4 GB", detail: "The destination uses FAT32, which cannot hold them. Nothing was copied yet." };
    case "queued":
      return { ...base, headline: "Waiting its turn", detail: `Starts when another copy with ${device} ends` };
    case "running": {
      const speed = progress?.currentSpeed ?? 0;
      const left = timeLeftWords(progress?.eta);
      if (status === "verifying") return { ...base, headline: `${percent} · checking every file`, detail: `${files(totalFiles)} ${place}`, critter: "rabbit" };
      const slow = speed < SLOW;
      const counted = `${count(sentFiles)} of ${files(totalFiles)}`;
      const more = move ? `${count(progress?.removedOriginals ?? 0)} originals removed` : slow && totalFiles > 1000 ? "lots of small files" : (progress?.currentItem ?? "");
      return {
        ...base,
        headline: [percent, `${formatBytes(speed)}/s`, left].filter(Boolean).join(" · "),
        detail: [counted, progress?.photoMode ? `${device} is back in Explorer when this ends` : more].filter(Boolean).join(" · "),
        critter: slow ? "turtle" : speed < FAST ? "rabbit" : "fast",
      };
    }
    case "waiting":
      if ((progress?.errorCode ?? job?.errorCode) === "DEVICE_NOT_ANSWERING") {
        return { ...base, headline: `${percent} · ${device} does not answer`, detail: "It goes on by itself. If not, unplug it and plug it back in", critter: "unplugged" };
      }
      return {
        ...base,
        headline: `${percent} · waiting for ${device}`,
        detail: move ? `Originals not yet checked stay ${fromDevice ? `on ${device}` : "where they are"}` : "Not cancelled: plug it back in to go on",
        critter: "unplugged",
      };
    case "paused": {
      const code = progress?.errorCode ?? job?.errorCode;
      if (code === "DEVICE_RETURNED") return { ...base, headline: `${device} is back`, detail: `Resume from where it stopped? ${percent} is done`, asks: true };
      return { ...base, headline: `${percent} · paused`, detail: code ? messageFor({ code }) : "Resume to copy what is left" };
    }
    case "done":
    case "notes": {
      const sent = report?.sentFiles ?? sentFiles;
      if (sent === 0 && phase === "done") {
        return { ...base, done: 1, headline: "Nothing to copy", detail: `Everything is already ${place}`, critter: "flag", closesIn: 4 };
      }
      const word = move ? "Moved" : "Copied";
      const time = formatDuration(report ? report.durationMs / 1000 : undefined);
      const speed = report && report.averageSpeed > 0 ? `${formatBytes(report.averageSpeed)}/s` : "";
      const notes = (report?.issues.length ?? 0) + (report?.moreIssues ?? 0);
      return {
        ...base,
        done: 1,
        headline: `${word} ${formatBytes(report?.sentBytes ?? job?.sentBytes ?? 0)} · every file checked`,
        detail:
          phase === "notes"
            ? `${files(sent)} · ${notes === 1 ? "1 item needs" : `${count(notes)} items need`} a look`
            : [files(sent) + (time && ` in ${time}`), speed].filter(Boolean).join(" · "),
        critter: "flag",
        closesIn: phase === "done" ? 6 : undefined,
      };
    }
    case "failed": {
      const code = paste.errorCode ?? progress?.errorCode ?? job?.errorCode ?? "INTERNAL_ERROR";
      return { ...base, headline: job ? `${percent} · stopped` : "Could not start", detail: messageFor({ code }) };
    }
    case "cancelled":
      return { ...base, headline: "Cancelled", detail: `Files already ${place} stay there`, closesIn: 3 };
  }
}

export type ArtKind = "handheld" | "phone" | "usbStick" | "sdCard" | "ssd" | "hdd";

/** The drawing for a copy's other end; a drive that does not say what it is looks like a hard disk. */
export function artKind(name: string, media?: DriveMedia): ArtKind {
  if (media) return media === "unknown" ? "hdd" : media;
  return deviceKind(name);
}

/** Handhelds with sticks and buttons get their own drawing; every other Android device a phone. */
export function deviceKind(name: string): "handheld" | "phone" {
  return /\b(ayn|thor|odin|retroid|anbernic|ayaneo|logitech g|razer edge)\b/i.test(name) ? "handheld" : "phone";
}
