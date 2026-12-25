import clsx from "clsx";
import { barStyleChoice, type BarStyle } from "../../services/settings/display-settings";
import type { CopyPhase, Critter } from "../../utilities/copy-window/copy-view";
import type { CopyColor } from "../../utilities/devices/device-color";

export interface CopyBarProps {
  /** 0 to 1. */
  done: number;
  phase: CopyPhase;
  label: string;
  valueText: string;
  /** One of several copies: its own colour instead of the stripe. */
  color?: CopyColor;
  /** How fast it is: the classic stripes move with it. */
  critter?: Critter;
  /** The bar the user chose, unless given. */
  look?: BarStyle;
  /** The bar of the large view. */
  tall?: boolean;
  /** A picture in Settings, not the progress of a copy. */
  example?: boolean;
}

/** Seconds a stripe needs to move on by one. */
const STRIPE_SECONDS: Partial<Record<NonNullable<Critter>, number>> = { turtle: 1.6, rabbit: 0.8, fast: 0.4 };

/** The progress of a copy: a slim carbon stripe with the paper plane at its tip, or the classic moving stripes. */
export function CopyBar({ done, phase, label, valueText, color, critter, look, tall = false, example = false }: CopyBarProps) {
  const chosen = barStyleChoice.use();
  const classic = (look ?? chosen) === "classic";
  const percent = Math.round(done * 1000) / 10;
  const own = color && `var(--hd-copy-${color})`;
  const finished = phase === "done" || phase === "notes";
  const still = phase === "waiting" || phase === "failed" || phase === "paused" || phase === "cancelled";
  const progress = example
    ? {}
    : {
        role: "progressbar",
        "aria-label": label,
        "aria-valuemin": 0,
        "aria-valuemax": 100,
        "aria-valuenow": Math.floor(percent),
        "aria-valuetext": valueText,
      };
  return (
    <div {...progress} className={clsx("cw-bar relative rounded-full bg-line", tall ? "h-5" : classic ? "h-3" : "h-2")}>
      {/* Moving the clip instead of the width keeps the stripe's colours in place and costs no layout. */}
      <div className="absolute inset-0 overflow-hidden rounded-full">
        <div
          className={clsx("cw-fill relative size-full overflow-hidden rounded-full", finished ? "bg-success" : !own && (classic ? "bg-accent" : "carbon-stripe"), still && "opacity-55 grayscale")}
          style={{ clipPath: `inset(0 ${100 - percent}% 0 0 round 99px)`, backgroundColor: finished ? undefined : own }}
        >
          {classic && !finished && (
            <span
              aria-hidden
              className={clsx("cw-stripes absolute inset-y-0 -left-8 right-0", phase === "running" && "cw-stripes-move")}
              style={{ animationDuration: `${(critter && STRIPE_SECONDS[critter]) ?? 0.8}s` }}
            />
          )}
        </div>
      </div>
      {!finished && !classic && (
        <div className="cw-fill pointer-events-none absolute inset-0" style={{ transform: `translateX(${percent}%)` }}>
          {own && phase === "running" && [0, 0.9].map((delay) => (
            <span key={delay} className="cw-sheet absolute -left-7 -top-1 h-2.5 w-2 rounded-[1px]" style={{ backgroundColor: own, animationDelay: `-${delay}s` }} />
          ))}
          <svg viewBox="-20 -14 40 28" width="36" height="25" aria-hidden className={clsx("absolute -left-[18px] -top-[8.5px]", phase === "waiting" ? "cw-lost" : !still && "cw-bob")}>
            <path d="M-16 0 L10 -2.2 Q16 0 10 2.2 Z" fill="var(--hd-text)" />
            <path d="M-2 -1.5 L-8 -12 L-4 -12 L5 -1.5 Z M-2 1.5 L-8 12 L-4 12 L5 1.5 Z" fill={own ?? "var(--hd-brand-fill)"} />
            <path d="M-15 -1 L-18 -6 L-15.5 -6 L-11 -1 Z M-15 1 L-18 6 L-15.5 6 L-11 1 Z" fill={own ?? "var(--hd-brand-fill)"} />
          </svg>
        </div>
      )}
    </div>
  );
}
