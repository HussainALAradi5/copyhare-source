import { useState } from "react";
import type { SpeedSampleDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { withSample } from "../../utilities/history/speed-graph";

const NONE: SpeedSampleDto[] = [];

/** The speed graph of a running copy: what was loaded, and every newer sample its progress brings. */
export function useSpeedSamples(loaded: SpeedSampleDto[] = NONE, newest?: SpeedSampleDto): SpeedSampleDto[] {
  const [kept, setKept] = useState({ loaded, samples: loaded });
  // A later load has everything up to its moment; samples heard since then are newer.
  const base = kept.loaded === loaded ? kept.samples : loaded;
  const samples = withSample(base, newest);
  // State updated during render: the React pattern for values derived from a change.
  if (kept.loaded !== loaded || samples !== kept.samples) setKept({ loaded, samples });
  return samples;
}
