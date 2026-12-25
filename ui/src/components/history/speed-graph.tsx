import clsx from "clsx";
import { useState, type KeyboardEvent, type PointerEvent } from "react";
import type { LimitTimesDto, SpeedSampleDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";
import {
  graphPoints,
  graphSentence,
  limitParts,
  limitShares,
  limitSide,
  sampleAt,
  SAMPLES_MIN,
  sideWords,
  type LimitSide,
} from "../../utilities/history/speed-graph";
import { formatDuration } from "../../utilities/transfers/transfer-words";

export interface SpeedGraphProps {
  samples: SpeedSampleDto[];
  average: number;
  device: string;
  limits?: LimitTimesDto;
  durationMs?: number;
  /** Still growing. */
  live?: boolean;
  /** For the copy window: the line only. */
  small?: boolean;
}

/** Each side has its own pattern too, so nothing depends on the colour. */
const SIDE_FILL: Record<LimitSide, string> = {
  cable: "bg-copy-blue",
  storage: "bg-copy-teal [background-image:repeating-linear-gradient(135deg,transparent_0_3px,var(--hd-surface)_3px_5px)]",
  pc: "bg-copy-purple [background-image:repeating-linear-gradient(90deg,transparent_0_2px,var(--hd-surface)_2px_4px)]",
};
const TABLE_ROWS = 60;

/** A copy's speed over the time it was sending, and what the limit was (copyhare-docs: ui/components/history/speed-graph.md). */
export function SpeedGraph({ samples, average, device, limits, durationMs, live = false, small = false }: SpeedGraphProps) {
  const [at, setAt] = useState<number | null>(null);
  if (samples.length < SAMPLES_MIN) {
    return small ? null : <p className="text-[13px] text-muted">{live ? "The speed graph starts in a moment." : "Too quick to draw a graph."}</p>;
  }
  const points = graphPoints(samples);
  const line = points.map((p) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(" ");
  const peak = Math.max(...samples.map((s) => s.bytesPerSecond));
  const shares = limitShares(samples, limits, durationMs);
  const summary = graphSentence(samples, average, device, shares);
  const svg = (
    <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="absolute inset-0 size-full overflow-visible" aria-hidden>
      <polygon points={`0,100 ${line} 100,100`} className="fill-copy-teal/20" />
      <polyline points={line} fill="none" className="stroke-copy-teal" strokeWidth={2} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      {!small && average > 0 && (
        <line x1="0" x2="100" y1={100 - (average / peak) * 100} y2={100 - (average / peak) * 100} className="stroke-muted" strokeDasharray="5 4" vectorEffect="non-scaling-stroke" />
      )}
    </svg>
  );
  if (small) {
    return (
      <div role="img" aria-label={summary} className="relative h-10 w-full">
        {svg}
      </div>
    );
  }

  const last = samples.length - 1;
  const index = at === null ? null : Math.min(at, last);
  const point = index === null ? undefined : samples[index];
  const time = (sample: SpeedSampleDto) => formatDuration(sample.second);
  const words = (sample: SpeedSampleDto) => {
    const side = limitSide(sample.bottleneck);
    return [
      time(sample),
      `${formatBytes(sample.bytesPerSecond)}/s`,
      (sample.filesPerSecond ?? 0) >= 1 && `${Math.round(sample.filesPerSecond!)} files a second`,
      side && `limit: ${sideWords(side, device).replace(/^The/, "the").replace(/^This/, "this")}`,
    ]
      .filter(Boolean)
      .join(" · ");
  };
  const onMove = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    if (box.width > 0) setAt(sampleAt(samples, (event.clientX - box.left) / box.width));
  };
  const onKey = (event: KeyboardEvent) => {
    const step = Math.max(1, Math.round(samples.length / 50));
    const next = { ArrowLeft: (index ?? last) - step, ArrowRight: (index ?? 0) + step, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    setAt(Math.min(last, Math.max(0, next)));
  };
  const parts = limitParts(samples);
  const every = Math.ceil(samples.length / TABLE_ROWS);
  return (
    <figure className="flex flex-col gap-2" aria-label="Speed graph">
      <div className="flex justify-between gap-3 text-[12px] tabular-nums text-muted">
        <span className="shrink-0">fastest {formatBytes(peak)}/s</span>
        <span className="truncate font-medium text-text">{point ? words(point) : ""}</span>
        <span className="shrink-0">average {formatBytes(average)}/s</span>
      </div>
      <div
        role="slider"
        tabIndex={0}
        aria-label={summary}
        aria-valuemin={0}
        aria-valuemax={last}
        aria-valuenow={index ?? last}
        aria-valuetext={words(samples[index ?? last]!)}
        onPointerMove={onMove}
        onPointerLeave={() => setAt(null)}
        onKeyDown={onKey}
        onBlur={() => setAt(null)}
        className="relative h-32 w-full rounded-sm border-b border-line"
      >
        {svg}
        {index !== null && (
          <span aria-hidden className="pointer-events-none absolute inset-y-0 w-px bg-text" style={{ left: `${points[index]!.x}%` }}>
            <span className="absolute -left-1 size-2.5 -translate-y-1/2 rounded-full border-2 border-text bg-surface" style={{ top: `${points[index]!.y}%` }} />
          </span>
        )}
      </div>
      {parts.length > 0 && (
        <div aria-hidden className="relative h-2 overflow-hidden rounded-full bg-line">
          {parts.map((part) => part.side && <span key={part.from} className={clsx("absolute inset-y-0", SIDE_FILL[part.side])} style={{ left: `${part.from}%`, width: `${part.to - part.from}%` }} />)}
        </div>
      )}
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[12px] text-muted">
        <ul className="flex flex-wrap gap-x-4 gap-y-1" aria-label="What the limit was">
          {parts.length > 0 &&
            shares.map(({ side, percent }) => (
              <li key={side} className="flex items-center gap-1.5">
                <span aria-hidden className={clsx("h-2 w-4 rounded-full", SIDE_FILL[side])} />
                {sideWords(side, device)} {percent}%
              </li>
            ))}
        </ul>
        <span className="tabular-nums">{time(samples[last]!)}</span>
      </div>
      {!live && (
        <details className="text-[12px]">
          <summary className="w-fit cursor-pointer text-muted hover:text-text">Show as table</summary>
          <div className="mt-2 max-h-56 overflow-auto">
            <table className="w-full text-left tabular-nums">
              <thead className="text-muted">
                <tr>
                  <th className="font-medium">Time</th>
                  <th className="font-medium">Speed</th>
                  <th className="font-medium">Files a second</th>
                  <th className="font-medium">Limit</th>
                </tr>
              </thead>
              <tbody>
                {samples
                  .filter((_, i) => i % every === 0 || i === last)
                  .map((sample) => {
                    const side = limitSide(sample.bottleneck);
                    return (
                      <tr key={sample.second} className="border-t border-line">
                        <td>{time(sample)}</td>
                        <td>{formatBytes(sample.bytesPerSecond)}/s</td>
                        <td>{sample.filesPerSecond ? sample.filesPerSecond.toFixed(1) : "—"}</td>
                        <td>{side ? sideWords(side, device) : "—"}</td>
                      </tr>
                    );
                  })}
              </tbody>
            </table>
          </div>
        </details>
      )}
    </figure>
  );
}
