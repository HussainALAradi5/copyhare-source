import clsx from "clsx";
import type { ReactNode } from "react";
import { AppIcon } from "../common/icon/app-icon";

export interface EndCardProps {
  tag: string;
  name: string;
  /** Shown in full on hover. */
  path: string;
  icon: ReactNode;
  /** The device or drive: its own colour, and it can be unplugged. */
  isDevice?: boolean;
  offline?: boolean;
  /** Everything has arrived here. */
  landed?: boolean;
}

/** One end of the flight: where the files come from, or where they go. */
export function EndCard({ tag, name, path, icon, isDevice, offline, landed }: EndCardProps) {
  const color = offline ? "text-error" : isDevice ? "text-teal-text" : "text-warning";
  return (
    <div
      className={clsx(
        "relative flex w-[44.5%] min-w-0 items-center gap-2.5 overflow-hidden rounded-[14px] border bg-surface-raised px-3 py-2.5",
        offline ? "border-dashed border-error" : "border-line",
      )}
    >
      <span aria-hidden className={clsx("absolute inset-y-0 left-0 w-[5px] bg-current", color)} />
      <span className={clsx("grid size-10 shrink-0 place-items-center rounded-[10px]", color)}>{icon}</span>
      <div className="min-w-0 flex-1">
        <p className={clsx("text-[9.5px] font-extrabold uppercase tracking-[0.14em]", color)}>{offline ? "Unplugged" : tag}</p>
        <p className="truncate text-[13.5px] font-bold" title={name}>{name}</p>
        <p className="truncate text-[11px] text-muted" title={path}>{path}</p>
      </div>
      {landed && (
        <span className="absolute right-2 top-2 grid size-[22px] place-items-center rounded-full bg-success text-surface">
          <AppIcon name="check" size={14} />
        </span>
      )}
    </div>
  );
}
