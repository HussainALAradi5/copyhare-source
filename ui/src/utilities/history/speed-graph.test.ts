import { describe, expect, it } from "vitest";
import type { SpeedSampleDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { graphPoints, graphSentence, limitParts, limitShares, sampleAt, withSample } from "./speed-graph";

const sample = (second: number, bytesPerSecond: number, bottleneck?: SpeedSampleDto["bottleneck"]): SpeedSampleDto => ({ second, bytesPerSecond, bottleneck });

describe("speed graph", () => {
  it("adds only newer samples", () => {
    const samples = [sample(1, 5)];
    expect(withSample(samples, sample(1, 9))).toBe(samples);
    expect(withSample(samples)).toBe(samples);
    expect(withSample(samples, sample(2, 9))).toHaveLength(2);
  });

  it("fills the width, with the peak at the top", () => {
    expect(graphPoints([sample(10, 0), sample(15, 50), sample(20, 25)])).toEqual([
      { x: 0, y: 100 },
      { x: 50, y: 0 },
      { x: 100, y: 50 },
    ]);
  });

  it("finds the sample under the pointer", () => {
    const samples = [sample(0, 1), sample(5, 1), sample(10, 1)];
    expect([0, 0.3, 0.9, 1].map((share) => sampleAt(samples, share))).toEqual([0, 1, 2, 2]);
  });

  it("joins neighbours with the same limit, reading and writing on the PC too", () => {
    const parts = limitParts([sample(0, 1, "link"), sample(5, 1, "link"), sample(8, 1, "pcReads"), sample(10, 1, "pcWrites")]);
    expect(parts).toEqual([
      { side: "cable", from: 0, to: 50 },
      { side: "pc", from: 50, to: 100 },
    ]);
  });

  it("shows no strip for a report from before history", () => {
    expect(limitParts([sample(1, 1), sample(2, 1), sample(3, 1)])).toEqual([]);
  });

  it("takes the shares from the report, else from the samples", () => {
    const limits = { link: 1_800, deviceStorage: 8_200, pcReads: 0, pcWrites: 0 };
    expect(limitShares([], limits, 10_000)).toEqual([
      { side: "storage", percent: 82 },
      { side: "cable", percent: 18 },
    ]);
    expect(limitShares([sample(1, 1, "link"), sample(2, 1, "none")])).toEqual([{ side: "cable", percent: 50 }]);
    expect(limitShares([])).toEqual([]);
  });

  it("says it in one sentence", () => {
    expect(graphSentence([sample(1, 52_000_000)], 22_000_000, "AYN Thor", [{ side: "storage", percent: 82 }])).toBe(
      "Average 22.0 MB/s, fastest 52.0 MB/s. The storage of AYN Thor was the limit for 82% of the time",
    );
  });
});
