import { describe, expect, it } from "vitest";
import { isInTheWay, lookedWords } from "./update-words";

describe("update words", () => {
  it("says when CopyHare last looked, by calendar day", () => {
    const now = new Date(2026, 11, 24, 0, 30);
    const looked = (...date: [number, number, number, number]) => lookedWords(new Date(...date).toISOString(), now);
    expect(lookedWords(undefined, now)).toBe("Not checked for updates yet");
    expect(looked(2026, 11, 24, 0)).toBe("Up to date, checked today");
    expect(looked(2026, 11, 23, 23)).toBe("Up to date, checked yesterday");
    expect(looked(2026, 11, 20, 12)).toBe("Up to date, checked 4 days ago");
    // The clock was set back.
    expect(looked(2026, 11, 26, 12)).toBe("Up to date, checked today");
  });

  it("lets paused and ended copies be", () => {
    expect(["running", "queued", "waitingForDevice"].every((s) => isInTheWay(s as never))).toBe(true);
    expect(["paused", "completed", "failed", "cancelled"].some((s) => isInTheWay(s as never))).toBe(false);
  });
});
