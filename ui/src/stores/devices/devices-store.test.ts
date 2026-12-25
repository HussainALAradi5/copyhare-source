import { describe, expect, it } from "vitest";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { describeChanges } from "./devices-store";

const device = (id: string, state: DeviceDto["state"], kind: DeviceDto["kind"] = "androidDevice"): DeviceDto => ({
  id,
  serial: id,
  kind,
  state,
  model: id,
  brand: "",
  displayName: `Device ${id}`,
  linkSpeed: "unknown",
  storageRoots: [],
});

describe("describeChanges", () => {
  it("announces devices that become ready and devices that leave, not drives", () => {
    const before = [device("a", "unauthorized"), device("b", "connected"), device("c", "connected", "localDrive")];
    const after = [device("a", "connected"), device("d", "connected", "removableDrive")];
    expect(describeChanges(before, after)).toEqual(["Device connected: Device a", "Device b disconnected"]);
    expect(describeChanges(after, after)).toEqual([]);
  });
});
