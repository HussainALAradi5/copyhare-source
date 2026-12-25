import { describe, expect, it } from "vitest";
import { COPY_COLORS, deviceColor, tintStyle } from "./device-color";

describe("deviceColor", () => {
  it("gives a device the same colour every time", () => {
    expect(deviceColor("SERIAL01")).toBe(deviceColor("SERIAL01"));
    expect(COPY_COLORS).toContain(deviceColor("volume:1A2B3C4D"));
  });

  it("spreads devices over the colours", () => {
    const colors = new Set(["SERIAL01", "emulator-5554", "volume:1A2B3C4D", "volume:0000ABCD", "R58M123", "ZY22"].map(deviceColor));
    expect(colors.size).toBeGreaterThan(2);
  });

  it("pairs light fills with ink and deep fills with white", () => {
    expect(tintStyle("yellow")).toEqual({ "--hd-copy-tint": "var(--hd-copy-yellow)", "--hd-on-tint": "#1D1B2E" });
    expect(tintStyle("blue")["--hd-on-tint"]).toBe("#FFFFFF");
  });
});
