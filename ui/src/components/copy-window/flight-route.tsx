import clsx from "clsx";
import type { CopyPhase } from "../../utilities/copy-window/copy-view";

/** From the From card down through the bowl and up to the To card, in a 508 by 96 drawing. */
const ROUTE = "M 113 4 C 113 70, 200 82, 254 82 S 395 70, 395 4";
/** The plane is 54 long, so it starts and lands this far (in % of the route) from the cards and never covers their text. */
const CLEAR_OF_CARDS = 9;
const SHEETS = ["red", "yellow", "teal", "blue", "purple"];

export interface FlightRouteProps {
  /** 0 to 1. */
  done: number;
  phase: CopyPhase;
  label: string;
  valueText: string;
}

/** The flight from From to To: the plane is as far along the route as the copy is. */
export function FlightRoute({ done, phase, label, valueText }: FlightRouteProps) {
  const percent = Math.min(100, Math.round(done * 1000) / 10);
  const landed = phase === "done" || phase === "notes";
  const flying = phase === "running";
  const lost = phase === "waiting";
  const still = lost || phase === "failed" || phase === "paused" || phase === "cancelled";
  const plane = CLEAR_OF_CARDS + (percent * (100 - 2 * CLEAR_OF_CARDS)) / 100;
  const at = (distance: number) => ({ offsetPath: `path("${ROUTE}")`, offsetDistance: `${Math.max(0, distance)}%` });
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.floor(percent)}
      aria-valuetext={valueText}
      className="relative mx-auto h-24 w-[508px] shrink-0"
    >
      <svg viewBox="0 0 508 96" className="absolute inset-0 overflow-visible" aria-hidden>
        <defs>
          <linearGradient id="cw-stripe" gradientUnits="userSpaceOnUse" x1="113" x2="395" y1="0" y2="0">
            {["red", "yellow", "teal", "blue", "purple"].map((color, i) => (
              <stop key={color} offset={i / 4} stopColor={`var(--hd-copy-${color})`} />
            ))}
          </linearGradient>
        </defs>
        <path d={ROUTE} fill="none" stroke="var(--hd-text-muted)" strokeOpacity="0.45" strokeWidth="3" strokeDasharray="2 8" strokeLinecap="round" />
        {percent > 0 && (
          <path
            d={ROUTE}
            pathLength={100}
            className={clsx("cw-route", still && "opacity-55 grayscale")}
            fill="none"
            stroke={landed ? "var(--hd-success)" : "url(#cw-stripe)"}
            strokeWidth="7"
            strokeLinecap="round"
            strokeDasharray={`${landed ? 100 : plane} 200`}
          />
        )}
        <circle cx="113" cy="4" r="5" fill="var(--hd-copy-yellow)" />
        <circle cx="395" cy="4" r="5" fill={lost ? "var(--hd-error)" : "var(--hd-copy-teal)"} />
      </svg>
      {flying &&
        percent > 4 &&
        SHEETS.map((color, i) => (
          <span key={color} aria-hidden className="cw-route absolute left-0 top-0" style={at(plane - 4)}>
            <span className="cw-sheet block h-[9px] w-[7px] rounded-[1.5px]" style={{ background: `var(--hd-copy-${color})`, animationDelay: `${i * -0.36}s` }} />
          </span>
        ))}
      <span aria-hidden data-plane className="cw-route absolute left-0 top-0" style={at(plane)}>
        <svg viewBox="-20 -14 40 28" width="54" height="38" className={clsx("block", lost ? "cw-lost" : !still && !landed && "cw-bob", landed && "scale-75")}>
          <path d="M-16 0 L10 -2.2 Q16 0 10 2.2 Z" fill="var(--hd-text)" />
          <path d="M-2 -1.5 L-8 -12 L-4 -12 L5 -1.5 Z M-2 1.5 L-8 12 L-4 12 L5 1.5 Z" fill="var(--hd-brand-fill)" />
          <path d="M-15 -1 L-18 -6 L-15.5 -6 L-11 -1 Z M-15 1 L-18 6 L-15.5 6 L-11 1 Z" fill="var(--hd-brand-fill)" />
        </svg>
      </span>
      <p aria-hidden className={clsx("absolute inset-x-0 top-3.5 text-center text-[30px] font-bold leading-none tracking-tight tabular-nums", landed ? "text-success" : still && "text-muted")}>
        {landed ? "Landed" : `${Math.floor(percent)}%`}
      </p>
    </div>
  );
}
