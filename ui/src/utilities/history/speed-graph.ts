import type { LimitTimesDto, SpeedSampleDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { Bottleneck } from "../../interfaces/enums/transfers/transfer-enums";
import { formatBytes } from "../common/format-bytes";

/** Fewer say nothing about a copy. */
export const SAMPLES_MIN = 3;

/** The list with a newer sample at its end; the same list when there is none. */
export function withSample(samples: SpeedSampleDto[], sample?: SpeedSampleDto): SpeedSampleDto[] {
  if (!sample || sample.second <= (samples.at(-1)?.second ?? 0)) return samples;
  return [...samples, sample];
}

export interface GraphPoint {
  /** 0 to 100 from the left and from the top. */
  x: number;
  y: number;
}

/** Where every sample is; the highest one touches the top. */
export function graphPoints(samples: SpeedSampleDto[]): GraphPoint[] {
  const first = samples[0]?.second ?? 0;
  const span = Math.max(1, (samples.at(-1)?.second ?? 0) - first);
  const top = Math.max(1, ...samples.map((s) => s.bytesPerSecond));
  return samples.map((s) => ({ x: ((s.second - first) / span) * 100, y: 100 - (s.bytesPerSecond / top) * 100 }));
}

/** The sample next to a place on the graph, 0 to 1 from the left. */
export function sampleAt(samples: SpeedSampleDto[], share: number): number {
  const points = graphPoints(samples);
  let best = 0;
  points.forEach((point, index) => {
    if (Math.abs(point.x - share * 100) < Math.abs(points[best]!.x - share * 100)) best = index;
  });
  return best;
}

export type LimitSide = "cable" | "storage" | "pc";

export function limitSide(bottleneck?: Bottleneck): LimitSide | null {
  if (bottleneck === "link") return "cable";
  if (bottleneck === "deviceStorage") return "storage";
  return bottleneck === "pcReads" || bottleneck === "pcWrites" ? "pc" : null;
}

export interface LimitPart {
  side: LimitSide | null;
  /** Percent of the width. */
  from: number;
  to: number;
}

/** The strip under the graph: neighbours with the same limit as one part. */
export function limitParts(samples: SpeedSampleDto[]): LimitPart[] {
  const points = graphPoints(samples);
  const parts: LimitPart[] = [];
  samples.slice(1).forEach((sample, index) => {
    const side = limitSide(sample.bottleneck);
    const [from, to] = [points[index]!.x, points[index + 1]!.x];
    const last = parts.at(-1);
    if (last?.side === side) last.to = to;
    else parts.push({ side, from, to });
  });
  return parts.some((part) => part.side) ? parts : [];
}

/** How long each side was the limit, in percent of the time, the longest first. */
export function limitShares(samples: SpeedSampleDto[], limits?: LimitTimesDto, durationMs = 0): { side: LimitSide; percent: number }[] {
  const time: Record<LimitSide, number> = { cable: 0, storage: 0, pc: 0 };
  let all = durationMs;
  if (limits && durationMs > 0) {
    time.cable = limits.link;
    time.storage = limits.deviceStorage;
    time.pc = limits.pcReads + limits.pcWrites;
  } else {
    all = samples.length;
    for (const sample of samples) {
      const side = limitSide(sample.bottleneck);
      if (side) time[side] += 1;
    }
  }
  if (all === 0) return [];
  return (Object.keys(time) as LimitSide[])
    .map((side) => ({ side, percent: Math.min(100, Math.round((time[side] / all) * 100)) }))
    .filter((share) => share.percent >= 1)
    .sort((a, b) => b.percent - a.percent);
}

/** "The cable", "The AYN Thor's storage", "This PC's disk". */
export function sideWords(side: LimitSide, device: string): string {
  if (side === "cable") return "The cable";
  return side === "pc" ? "This PC's disk" : `The storage of ${device}`;
}

/** The graph in one sentence, for screen readers. */
export function graphSentence(samples: SpeedSampleDto[], average: number, device: string, shares: { side: LimitSide; percent: number }[]): string {
  const peak = Math.max(0, ...samples.map((s) => s.bytesPerSecond));
  const limit = shares[0] ? `. ${sideWords(shares[0].side, device)} was the limit for ${shares[0].percent}% of the time` : "";
  return `Average ${formatBytes(average)}/s, fastest ${formatBytes(peak)}/s${limit}`;
}
