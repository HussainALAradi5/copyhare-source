import { describe, expect, it } from "vitest";
import type { TransferProgressDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { baseName, formatDuration, fraction, pausingOf, sourcesName, statusWords, withStatus } from "./transfer-words";

describe("transfer words", () => {
  it("names statuses with the device and the mode", () => {
    expect(statusWords("running", "move", "AYN Thor")).toBe("Moving to AYN Thor");
    expect(statusWords("waitingForDevice", "copy", "AYN Thor")).toBe("Waiting for AYN Thor");
    expect(statusWords("completed", "move")).toBe("Moved");
  });

  it("formats durations", () => {
    expect(formatDuration(40)).toBe("40 s");
    expect(formatDuration(540)).toBe("9 min");
    expect(formatDuration(7500)).toBe("2 h 5 min");
    expect(formatDuration(undefined)).toBe("");
  });

  it("works out progress and names", () => {
    expect(fraction({ sentBytes: 25, totalBytes: 100 })).toBe(0.25);
    expect(fraction({ sentBytes: 0, totalBytes: 0 })).toBe(0);
    expect(baseName("D:\\games\\Island\\")).toBe("Island");
    expect(baseName("/sdcard/Library/games")).toBe("games");
    expect(sourcesName([{ kind: "pc", path: "D:\\a" }, { kind: "pc", path: "D:\\b" }])).toBe("a and 1 more");
  });

  it("offers to cut off only a long file, and forgets the pause with the next status", () => {
    const progress = { status: "running", pausing: true, pauseSeconds: 125 } as TransferProgressDto;
    expect(pausingOf("running", undefined, progress)?.long).toBe(true);
    expect(pausingOf("running", undefined, { ...progress, pauseSeconds: 3 })?.long).toBe(false);
    expect(pausingOf("preparing", { pausing: true })?.long).toBe(false);
    expect(pausingOf("verifying", { pausing: true }, progress)).toBeNull();
    const paused = withStatus(progress, { id: "j", status: "paused", mode: "copy" });
    expect(paused).toMatchObject({ status: "paused", pausing: false });
  });
});
