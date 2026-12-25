import type { Critter } from "../../utilities/copy-window/copy-view";

const INK = "var(--hd-text)";
const PAPER = "var(--hd-surface-raised)";

function Turtle() {
  return (
    <g transform="translate(6 18)">
      <ellipse cx="40" cy="46" rx="30" ry="4" fill="var(--hd-line)" />
      <rect className="cw-step" x="20" y="34" width="8" height="10" rx="4" fill="var(--hd-copy-green)" />
      <rect className="cw-step cw-other" x="50" y="34" width="8" height="10" rx="4" fill="var(--hd-copy-green)" />
      <g className="cw-nod">
        <circle cx="68" cy="30" r="8" fill="var(--hd-copy-green)" />
        <circle cx="71" cy="28" r="1.8" fill={INK} />
        <path d="M70 33 q3 1 5 -1" stroke={INK} strokeWidth="1.2" fill="none" strokeLinecap="round" />
      </g>
      <path d="M14 36 Q16 10 40 10 Q64 10 66 36 Z" fill="color-mix(in srgb, var(--hd-copy-green) 70%, var(--hd-text))" />
      <path d="M26 34 L30 20 L40 16 L50 20 L54 34 M30 20 L40 26 L50 20 M40 26 L40 34" stroke="var(--hd-copy-yellow)" strokeWidth="2" fill="none" strokeLinejoin="round" />
    </g>
  );
}

function Rabbit({ fast }: { fast: boolean }) {
  const body = { fill: PAPER, stroke: INK, strokeWidth: 1.6 };
  return (
    <g transform="translate(10 6)">
      <ellipse cx="44" cy="62" rx="20" ry="3.5" fill="var(--hd-line)" />
      {fast &&
        [0, 1, 2].map((i) => (
          <path key={i} className="cw-wind" style={{ animationDelay: `${i * -0.12}s` }} d={`M-4 ${30 + i * 8} h${12 + i * 3}`} stroke="var(--hd-copy-teal)" strokeWidth="2.4" strokeLinecap="round" />
        ))}
      <g className={fast ? "cw-hop cw-fast" : "cw-hop"}>
        <ellipse cx="28" cy="10" rx="4" ry="13" transform={`rotate(${fast ? -38 : -14} 30 20)`} {...body} />
        <ellipse cx="36" cy="10" rx="4" ry="13" transform={`rotate(${fast ? -28 : 8} 36 22)`} {...body} />
        <ellipse cx="38" cy="44" rx="20" ry="13" {...body} />
        <circle cx="56" cy="32" r="11" {...body} />
        <circle cx="60" cy="30" r="1.9" fill={INK} />
        <circle cx="66" cy="34" r="1.8" fill="var(--hd-copy-red)" />
        <circle cx="18" cy="42" r="5" {...body} />
        <path d="M44 56 q-4 3 -10 2 M28 54 q-6 2 -10 -1" stroke={INK} strokeWidth="1.6" fill="none" strokeLinecap="round" />
      </g>
    </g>
  );
}

/** The plug hangs away from the device, swaying. */
function Unplugged() {
  return (
    <g>
      <g className="cw-sway">
        <path d="M-6 62 C 16 62, 14 36, 32 36" stroke={INK} strokeWidth="3" fill="none" strokeLinecap="round" />
        <rect x="30" y="30" width="14" height="12" rx="3" fill={PAPER} stroke={INK} strokeWidth="1.8" />
        <rect x="44" y="33.5" width="6" height="5" rx="1.2" fill={INK} />
      </g>
      <g transform="translate(60 12) scale(1.15)" stroke="var(--hd-text-muted)" strokeWidth="2" fill={PAPER}>
        <rect x="6" y="2" width="20" height="36" rx="4" />
        <rect x="9.5" y="7" width="13" height="24" rx="1.5" fill="var(--hd-line)" stroke="none" />
      </g>
      <g className="cw-alert" transform="translate(92 14)">
        <circle r="8" fill="var(--hd-error)" />
        <path d="M0 -4 v4.5 M0 3.5 v0.5" stroke="var(--hd-ground)" strokeWidth="2.4" strokeLinecap="round" />
      </g>
    </g>
  );
}

function Flag() {
  return (
    <g transform="translate(30 6)">
      <path d="M6 4 V62" stroke={INK} strokeWidth="2.4" strokeLinecap="round" />
      <g className="cw-wave">
        {Array.from({ length: 16 }, (_, i) => (
          <rect key={i} x={8 + (i % 4) * 8} y={6 + Math.floor(i / 4) * 7} width="8" height="7" fill={(Math.floor(i / 4) + i) % 2 ? INK : PAPER} />
        ))}
      </g>
    </g>
  );
}

/** A turtle when it is slow, a rabbit when it is quick, running with wind lines when it flies. Decorative. */
export function SpeedCritter({ critter, large }: { critter: Critter; large?: boolean }) {
  if (!critter) return null;
  return (
    <svg viewBox="-6 0 110 74" width={large ? 94 : 66} height={large ? 64 : 45} aria-hidden className="shrink-0 overflow-visible" data-critter={critter}>
      {critter === "turtle" && <Turtle />}
      {(critter === "rabbit" || critter === "fast") && <Rabbit fast={critter === "fast"} />}
      {critter === "unplugged" && <Unplugged />}
      {critter === "flag" && <Flag />}
    </svg>
  );
}
