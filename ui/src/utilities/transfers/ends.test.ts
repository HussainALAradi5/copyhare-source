import { describe, expect, it } from "vitest";
import { deviceIdOf, isBetweenDrives, isFromDevice, placeWords } from "./ends";
import { issueWords, statusWords } from "./transfer-words";

const phone = { kind: "device" as const, deviceId: "d", path: "/sdcard/DCIM" };
const pc = { kind: "pc" as const, path: "D:\\Photos" };

describe("the two ends of a transfer", () => {
  it("knows the device at either end", () => {
    expect(isFromDevice([phone])).toBe(true);
    expect(isFromDevice([])).toBe(false);
    expect(deviceIdOf({ sources: [phone], destination: pc })).toBe("d");
    expect(deviceIdOf({ sources: [pc], destination: phone })).toBe("d");
    // The core adds the drive to PC folders; the device still comes first.
    expect(deviceIdOf({ sources: [phone], destination: { ...pc, deviceId: "drive" } })).toBe("d");
    expect(deviceIdOf({ sources: [pc], destination: { ...pc, deviceId: "drive" } })).toBe("drive");
  });

  it("says where the copies are", () => {
    expect(placeWords({ sources: [phone], destination: pc }, "AYN Thor")).toBe("in Photos");
    expect(placeWords({ sources: [phone], destination: { kind: "pc", path: "D:\\" } }, "AYN Thor")).toBe("in D:");
    expect(placeWords({ sources: [pc], destination: phone }, "AYN Thor")).toBe("on AYN Thor");
    expect(placeWords({ sources: [pc], destination: pc }, "Data (D:)")).toBe("in Photos");
    expect(placeWords({ sources: [pc], destination: { kind: "drive", path: "E:\\" } }, "Stick (E:)")).toBe("on Stick (E:)");
    expect(isBetweenDrives({ sources: [pc], destination: pc })).toBe(true);
    expect(isBetweenDrives({ sources: [phone], destination: pc })).toBe(false);
  });

  it("names statuses and renamed files", () => {
    expect(statusWords("running", "move", "AYN Thor", true)).toBe("Moving from AYN Thor");
    expect(issueWords({ path: "G/CON", kind: "renamed", newName: "CON_" })).toContain("CON_");
    expect(issueWords({ path: "a", kind: "originalNotRemoved", code: "NAME_TAKEN" })).toContain("same as another");
  });
});
