import { beforeEach, describe, expect, it } from "vitest";
import { BACKGROUND_STORAGE_KEY, getBackgroundMotion, setBackgroundMotion } from "./background-service";

describe("background service", () => {
  beforeEach(() => localStorage.clear());

  it("moves until the owner makes it still, and remembers", () => {
    expect(getBackgroundMotion()).toBe("moving");
    setBackgroundMotion("still");
    expect(localStorage.getItem(BACKGROUND_STORAGE_KEY)).toBe("still");
    expect(getBackgroundMotion()).toBe("still");
    setBackgroundMotion("moving");
    expect(getBackgroundMotion()).toBe("moving");
  });
});
