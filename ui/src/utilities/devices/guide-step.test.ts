import { describe, expect, it } from "vitest";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { stepFor } from "./guide-step";

const device = (state: DeviceDto["state"]): DeviceDto => ({
  id: "1", serial: "a", kind: "androidDevice", state, model: "", brand: "", displayName: "A", linkSpeed: "unknown", storageRoots: [],
});

describe("stepFor", () => {
  it("follows the device's state", () => {
    expect(stepFor(undefined)).toBe(0);
    expect(stepFor(device("needsSetup"))).toBe(1);
    expect(stepFor(device("unauthorized"))).toBe(5);
    expect(stepFor(device("connected"))).toBeNull();
  });
});
