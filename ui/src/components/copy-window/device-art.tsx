import type { ReactNode } from "react";
import { artKind, type ArtKind } from "../../utilities/copy-window/copy-view";
import type { DriveMedia } from "../../interfaces/dtos/shell/shell-dtos";

const line = { stroke: "currentColor", strokeWidth: 2, fill: "var(--hd-surface-raised)", strokeLinejoin: "round" as const };
const screen = { fill: "currentColor", fillOpacity: 0.18 };
const thin = { stroke: "currentColor", strokeWidth: 1.8, fill: "none", strokeLinecap: "round" as const };

const ART: Record<ArtKind, ReactNode> = {
  phone: (
    <>
      <rect x="11" y="2" width="18" height="36" rx="4" {...line} />
      <rect x="14" y="7" width="12" height="24" rx="1.5" {...screen} />
      <circle cx="20" cy="34.5" r="1.4" fill="currentColor" />
    </>
  ),
  handheld: (
    <>
      <path d="M8 4 h24 a3 3 0 0 1 3 3 v12 h-30 v-12 a3 3 0 0 1 3 -3z" {...line} />
      <rect x="10" y="7" width="20" height="10" rx="1.2" {...screen} />
      <path d="M3 21 h34 a2 2 0 0 1 2 2 v8 a6 6 0 0 1 -6 6 h-28 a6 6 0 0 1 -6 -6 v-8 a2 2 0 0 1 2 -2z" {...line} />
      <rect x="14" y="23" width="12" height="9" rx="1" {...screen} />
      <circle cx="7.5" cy="27" r="3" fill="none" stroke="currentColor" strokeWidth="1.8" />
      {[[32.5, 25], [35, 27.5], [30, 27.5], [32.5, 30]].map(([x, y]) => (
        <circle key={`${x}-${y}`} cx={x} cy={y} r="1.1" fill="currentColor" />
      ))}
    </>
  ),
  usbStick: (
    <>
      <path d="M14 3 h12 v11 h-12z" {...line} />
      <path d="M18 7 v3 M22 7 v3" {...thin} />
      <rect x="11" y="14" width="18" height="23" rx="4" {...line} />
      <rect x="15" y="19" width="10" height="9" rx="1.5" {...screen} />
      <circle cx="20" cy="32.5" r="1.4" fill="currentColor" />
    </>
  ),
  sdCard: (
    <>
      <path d="M9 11 l7 -8 h13 a2 2 0 0 1 2 2 v30 a2 2 0 0 1 -2 2 h-18 a2 2 0 0 1 -2 -2z" {...line} />
      <path d="M18 7 v5 M22 7 v5 M26 7 v5" {...thin} />
      <rect x="13" y="19" width="14" height="12" rx="1.5" {...screen} />
    </>
  ),
  ssd: (
    <>
      <rect x="3" y="11" width="34" height="18" rx="2.5" {...line} />
      <rect x="8" y="15.5" width="9" height="9" rx="1" {...screen} />
      <rect x="19.5" y="15.5" width="9" height="9" rx="1" {...screen} />
      <path d="M33 15.5 v9" {...thin} />
    </>
  ),
  hdd: (
    <>
      <rect x="6" y="3" width="28" height="34" rx="3.5" {...line} />
      <circle cx="20" cy="17" r="10" {...screen} />
      <circle cx="20" cy="17" r="10" {...thin} />
      <circle cx="20" cy="17" r="2" fill="currentColor" />
      <path d="M29 32 L22.5 21" {...thin} />
    </>
  ),
};

/** The destination drawn in the current colour: a two-screen handheld, a phone, or what kind of drive it is. */
export function DeviceArt({ name, media, size = 22 }: { name: string; media?: DriveMedia; size?: number }) {
  return (
    <svg viewBox="0 0 40 40" width={size} height={size} aria-hidden className="shrink-0">
      {ART[artKind(name, media)]}
    </svg>
  );
}
