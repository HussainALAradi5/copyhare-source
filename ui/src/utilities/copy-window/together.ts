import { COPY_COLORS, type CopyColor } from "../devices/device-color";
import { formatBytes } from "../common/format-bytes";
import { formatDuration } from "../transfers/transfer-words";
import type { CopyPhase } from "./copy-view";

/** What the window needs to know about one of several copies. */
export interface LaneState {
  name: string;
  color: CopyColor;
  phase: CopyPhase;
  /** 0 to 1. */
  done: number;
  totalBytes: number;
  speed: number;
  /** Seconds left, when known. */
  eta?: number;
  jobId?: string;
  canPause: boolean;
  /** Ends its current files before it is paused. */
  pausing: boolean;
  /** Shows a row of buttons. */
  asking: boolean;
  /** "to AYN Thor". */
  target: string;
  goesFirst: boolean;
  speedLimit: number;
}

/** One copy's part of the speed now. */
export interface SpeedShare {
  jobId: string;
  name: string;
  color: CopyColor;
  /** 0 to 1. */
  part: number;
}

const LIVE: CopyPhase[] = ["preparing", "running", "queued"];
const NOT_ENDED: CopyPhase[] = [...LIVE, "waiting", "paused"];

/** All copies as one: how far, how fast, and what the button for all of them does. */
export function together(lanes: LaneState[]) {
  // At 100% the files are only checked: no speed, no time left.
  const moving = lanes.filter((lane) => lane.phase === "running" && lane.done < 1);
  const speed = moving.reduce((sum, lane) => sum + lane.speed, 0);
  const total = lanes.reduce((sum, lane) => sum + lane.totalBytes, 0);
  const sent = lanes.reduce((sum, lane) => sum + lane.done * lane.totalBytes, 0);
  const eta = Math.max(0, ...moving.map((lane) => lane.eta ?? 0));
  const known = moving.length > 0 && moving.every((lane) => lane.eta !== undefined) && !lanes.some((lane) => lane.phase === "queued");
  const left = known ? formatDuration(eta) : "";
  // Waiting ones first, so none starts in the place another leaves.
  const waitsFirst = (lane: LaneState) => (lane.phase === "queued" ? 0 : 1);
  const pausable = lanes.filter((lane) => lane.canPause && lane.jobId).sort((a, b) => waitsFirst(a) - waitsFirst(b));
  const paused = lanes.filter((lane) => lane.phase === "paused" && lane.jobId);
  const going = lanes.filter((lane) => NOT_ENDED.includes(lane.phase));
  const shares: SpeedShare[] = moving.flatMap(({ jobId, name, color, speed: own }) => (jobId && own > 0 ? [{ jobId, name, color, part: own / speed }] : []));
  const target = lanes[0]?.target ?? "";
  return {
    /** Which device, when it is the same for all. */
    target: lanes.every((lane) => lane.target === target) ? target : "at once",
    done: total > 0 ? sent / total : 0,
    words:
      speed > 0
        ? [`${formatBytes(speed)}/s together`, left && `all done in ${left}`].filter(Boolean).join(" · ")
        : lanes.some((lane) => LIVE.includes(lane.phase))
          ? "Getting ready"
          : paused.length > 0
            ? "Paused"
            : lanes.some((lane) => lane.phase === "waiting")
              ? "Waiting for the device"
              : "",
    /** Pausing comes first: one button never pauses some and resumes others. No Resume while one is still pausing: it would be left behind. */
    all: pausable.length > 0 ? ("pause" as const) : paused.length > 0 && !lanes.some((lane) => lane.pausing) ? ("resume" as const) : null,
    jobIds: (pausable.length > 0 ? pausable : paused).map((lane) => lane.jobId!),
    moving: moving.length > 0,
    running: going.length > 0,
    /** Only then one can go before another. */
    several: going.length > 1,
    shares,
    /** The user chose a speed, so "Equal speed" has something to clear. */
    changed: going.some((lane) => lane.goesFirst || lane.speedLimit > 0),
  };
}

/** The device keeps teal; each lane takes the next of the other colours. */
export function laneColor(index: number): CopyColor {
  const colors = COPY_COLORS.filter((color) => color !== "teal");
  return colors[index % colors.length] ?? "red";
}
