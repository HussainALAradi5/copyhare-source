import { HOUR, longCopyWords } from "../../utilities/copy-window/long-copy";

const STARS = [[16, 18], [70, 10], [82, 38], [24, 52], [60, 58]] as const;

/** A steaming coffee for more than ten minutes left, a moon with stars for more than an hour. Decorative. */
export function LongCopyDoodle({ secondsLeft }: { secondsLeft?: number }) {
  if (!longCopyWords(secondsLeft)) return <span aria-hidden className="w-24 shrink-0" />;
  return (
    <svg viewBox="0 0 96 72" width="96" height="72" aria-hidden className="shrink-0 overflow-visible">
      {(secondsLeft ?? 0) > HOUR ? (
        <>
          {STARS.map(([x, y], i) => (
            <g key={x} transform={`translate(${x} ${y})`}>
              <path className="cw-twinkle" style={{ animationDelay: `${i * -0.7}s` }} d="M0 -5 L1.3 -1.3 L5 0 L1.3 1.3 L0 5 L-1.3 1.3 L-5 0 L-1.3 -1.3 Z" fill="var(--hd-copy-yellow)" />
            </g>
          ))}
          <path d="M58 22 a20 20 0 1 0 8 30 a16 16 0 1 1 -8 -30 z" fill="var(--hd-copy-yellow)" />
        </>
      ) : (
        <>
          {[0, 1, 2].map((i) => (
            <path key={i} className="cw-steam" style={{ animationDelay: `${i * -0.8}s` }} d={`M${36 + i * 9} 24 q-4 -5 0 -10 q4 -5 0 -10`} stroke="var(--hd-text-muted)" strokeWidth="2" fill="none" strokeLinecap="round" />
          ))}
          <ellipse cx="45" cy="64" rx="30" ry="4" fill="var(--hd-line)" />
          <path d="M22 30 h46 l-5 30 a6 6 0 0 1 -6 4 h-24 a6 6 0 0 1 -6 -4 z" fill="var(--hd-copy-red)" />
          <path d="M68 36 a9 9 0 0 1 0 17 h-3" stroke="var(--hd-copy-red)" strokeWidth="4" fill="none" />
        </>
      )}
    </svg>
  );
}
