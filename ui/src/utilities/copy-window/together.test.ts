import { describe, expect, it } from "vitest";
import { laneColor, together, type LaneState } from "./together";

const lane = (more: Partial<LaneState>): LaneState => ({ name: "Island", color: "red", goesFirst: false, speedLimit: 0, phase: "running", done: 0.5, totalBytes: 100, speed: 10_000_000, eta: 30, jobId: "a", canPause: true, pausing: false, asking: false, target: "to AYN Thor", ...more });

describe("copies together", () => {
  it("adds speeds, weighs progress by size, and ends with the slowest", () => {
    const all = together([lane({}), lane({ jobId: "b", done: 0, totalBytes: 300, speed: 5_000_000, eta: 540 })]);
    expect(all.words).toBe("15.0 MB/s together · all done in 9 min");
    expect(all.done).toBe(0.125);
    expect(all.target).toBe("to AYN Thor");
  });

  it("does not promise an end while one still waits its turn", () => {
    expect(together([lane({}), lane({ phase: "queued", speed: 0, eta: undefined, canPause: false })]).words).toBe("10.0 MB/s together");
  });

  it("pauses what runs before it resumes what is paused", () => {
    const paused = lane({ phase: "paused", jobId: "b", canPause: false, speed: 0 });
    expect(together([lane({}), paused])).toMatchObject({ all: "pause", jobIds: ["a"] });
    expect(together([paused])).toMatchObject({ all: "resume", jobIds: ["b"], words: "Paused" });
    expect(together([lane({ canPause: false, pausing: true }), paused]).all).toBeNull();
    expect(together([lane({ phase: "done", canPause: false })]).all).toBeNull();
  });

  it("pauses the waiting ones first, so none takes a free place", () => {
    expect(together([lane({}), lane({ phase: "queued", jobId: "q", speed: 0 })]).jobIds).toEqual(["q", "a"]);
  });

  it("does not count one that is only checking", () => {
    expect(together([lane({}), lane({ done: 1, speed: 90_000_000, eta: 0 })]).words).toBe("10.0 MB/s together · all done in 30 s");
  });

  it("shows who gets how much, and what was chosen for copies that still go", () => {
    const all = together([lane({ speed: 30_000_000 }), lane({ jobId: "b", name: "Photos", color: "blue" }), lane({ phase: "paused", speed: 0 })]);
    expect(all.shares).toEqual([
      { jobId: "a", name: "Island", color: "red", part: 0.75 },
      { jobId: "b", name: "Photos", color: "blue", part: 0.25 },
    ]);
    expect(all).toMatchObject({ several: true, changed: false });
    expect(together([lane({ goesFirst: true })])).toMatchObject({ several: false, changed: true });
    expect(together([lane({ speedLimit: 5_000_000, phase: "done" })]).changed).toBe(false);
  });

  it("gives neighbouring lanes different colours, and leaves teal to the device", () => {
    const colors = [0, 1, 2, 3, 4].map(laneColor);
    expect(new Set(colors).size).toBe(5);
    expect(colors).not.toContain("teal");
  });
});
