import { describe, expect, it } from "vitest";
import type { TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";
import { byDay, dayWords, resultWords } from "./history-words";

const job = (status: TransferStatus, more = {}) => ({ status, mode: "copy" as const, skippedFiles: 0, failedFiles: 0, keptOriginals: 0, ...more });

describe("history words", () => {
  it("says how a copy went", () => {
    expect(resultWords(job("completed"))).toBe("Finished");
    expect(resultWords(job("completedWithIssues", { skippedFiles: 2 }))).toBe("2 files skipped");
    expect(resultWords(job("completedWithIssues", { keptOriginals: 1 }))).toBe("1 original kept");
    expect(resultWords(job("completedWithIssues"))).toBe("Finished, with notes");
    expect(resultWords(job("cancelled", { skippedFiles: 2 }))).toBe("Cancelled");
    expect(resultWords(job("failed"))).toBe("Stopped by an error");
  });

  it("names the days, also over a new year", () => {
    const now = new Date(2027, 0, 1, 9);
    expect(dayWords(new Date(2027, 0, 1, 0, 5).toISOString(), now)).toBe("Today");
    expect(dayWords(new Date(2026, 11, 31, 23, 55).toISOString(), now)).toBe("Yesterday");
    expect(dayWords(new Date(2026, 11, 12).toISOString(), now)).toBe("12 December 2026");
    expect(dayWords(undefined, now)).toBe("Earlier");
  });

  it("puts one day together", () => {
    const now = new Date(2026, 11, 23, 12);
    const at = (day: number) => ({ finishedAt: new Date(2026, 11, day, 10).toISOString() });
    expect(byDay([at(23), at(23), at(20)], now).map((g) => [g.day, g.items.length])).toEqual([
      ["Today", 2],
      ["20 December", 1],
    ]);
  });
});
