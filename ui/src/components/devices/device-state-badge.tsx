import clsx from "clsx";
import type { DeviceState } from "../../interfaces/enums/devices/device-state";
import { stateWords } from "../../utilities/devices/device-words";

export interface DeviceStateBadgeProps {
  state: DeviceState;
  problem?: string;
}

const TONE: Record<DeviceState, string> = {
  connected: "bg-success",
  busy: "bg-copy-yellow",
  unauthorized: "bg-warning",
  offline: "bg-muted",
  needsSetup: "bg-warning",
};

/** Waiting states pulse softly, still with reduced motion. */
export function DeviceStateBadge({ state, problem }: DeviceStateBadgeProps) {
  const waiting = state === "unauthorized" || state === "offline";
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full border border-line px-2.5 py-0.5 text-[12px] font-medium">
      <span className={clsx("size-1.5 rounded-full", TONE[state], waiting && "animate-pulse motion-reduce:animate-none")} aria-hidden />
      {stateWords(state, problem)}
    </span>
  );
}
