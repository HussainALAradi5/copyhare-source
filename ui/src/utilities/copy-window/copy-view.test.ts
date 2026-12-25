import { describe, expect, it } from "vitest";
import type { PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import type { TransferJobDto, TransferPlanDto, TransferProgressDto, TransferReportDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";
import { artKind, copyView, deviceKind } from "./copy-view";

const paste = (over: Partial<PasteDto> = {}): PasteDto => ({
  id: "p",
  state: "started",
  mode: "copy",
  sources: [{ kind: "pc", path: "D:\\games\\Island" }],
  destination: { kind: "device", deviceId: "d", path: "/sdcard/Library" },
  deviceName: "AYN Thor",
  ...over,
});
const job = (status: TransferStatus) => ({ id: "j", status, sentBytes: 0, totalBytes: 100, sentFiles: 0, totalFiles: 4000 }) as TransferJobDto;
const progress = (over: Partial<TransferProgressDto>) =>
  ({ id: "j", status: "running", sentBytes: 45, totalBytes: 100, sentFiles: 1800, totalFiles: 4000, currentSpeed: 12_600_000, eta: 2040, removedOriginals: 0, ...over }) as TransferProgressDto;
const report = (over: Partial<TransferReportDto>) =>
  ({ sentFiles: 4000, sentBytes: 47_300_000_000, durationMs: 552_000, averageSpeed: 87_000_000, issues: [], moreIssues: 0, ...over }) as TransferReportDto;

describe("copyView", () => {
  it("says from and in when the files come from a device", () => {
    const from = { sources: [{ kind: "device" as const, deviceId: "d", path: "/sdcard/DCIM" }], destination: { kind: "pc" as const, path: "D:\\Photos" } };
    expect(copyView(paste(from), job("running"), progress({})).verb).toBe("Copying from");
    expect(copyView(paste({ ...from, mode: "move" }), job("waitingForDevice"), progress({ status: "waitingForDevice" })).detail).toBe("Originals not yet checked stay on AYN Thor");
    expect(copyView(paste({ ...from, state: "needsChoice", plan: { destinationExists: true } as TransferPlanDto })).headline).toBe("DCIM is already in Photos");
  });

  it("shows percent, speed, and time left, with the animal that fits the speed", () => {
    const slow = copyView(paste(), job("running"), progress({}));
    expect(slow).toMatchObject({ phase: "running", headline: "45% · 12.6 MB/s · 34 min left", detail: "1,800 of 4,000 files · lots of small files", critter: "turtle" });
    expect(copyView(paste(), job("running"), progress({ eta: undefined })).headline).toBe("45% · 12.6 MB/s · working out the time");
    expect(copyView(paste(), job("running"), progress({ currentSpeed: 35_000_000 })).critter).toBe("rabbit");
    expect(copyView(paste(), job("running"), progress({ currentSpeed: 95_000_000 })).critter).toBe("fast");
  });

  it("says why Explorer does not show the device", () => {
    expect(copyView(paste(), job("running"), progress({ photoMode: true })).detail).toBe("1,800 of 4,000 files · AYN Thor is back in Explorer when this ends");
  });

  it("keeps an unplugged copy going and says so", () => {
    expect(copyView(paste(), job("running"), progress({ status: "waitingForDevice" }))).toMatchObject({
      phase: "waiting",
      detail: "Not cancelled: plug it back in to go on",
      critter: "unplugged",
    });
    expect(copyView(paste({ mode: "move" }), job("running"), progress({ status: "waitingForDevice" })).detail).toContain("Originals");
  });

  it("says when a plugged in device does not answer", () => {
    expect(copyView(paste(), job("running"), progress({ status: "waitingForDevice", errorCode: "DEVICE_NOT_ANSWERING" }))).toMatchObject({
      phase: "waiting",
      headline: "45% · AYN Thor does not answer",
      critter: "unplugged",
    });
  });

  it("asks about a folder that is there, and explains missing space", () => {
    const plan = (over: Partial<TransferPlanDto>) => ({ destinationExists: false, shortfallBytes: 0, tooLargeFiles: [], ...over }) as unknown as TransferPlanDto;
    expect(copyView(paste({ state: "needsChoice", plan: plan({ destinationExists: true }) }))).toMatchObject({ phase: "conflict", headline: "Island is already on AYN Thor" });
    const two = [{ kind: "pc", path: "D:\\a.txt" }, { kind: "pc", path: "D:\\b.txt" }] as PasteDto["sources"];
    expect(copyView(paste({ state: "needsChoice", sources: two, plan: plan({ destinationExists: true }) })).headline).toBe("a.txt and 1 more are already on AYN Thor");
    expect(copyView(paste({ state: "needsChoice", plan: plan({ shortfallBytes: 3_200_000_000 }) })).detail).toContain("3.2 GB more is needed");
    expect(copyView(paste({ state: "needsChoice", plan: plan({ tooLargeFiles: ["a.iso"] }) })).phase).toBe("tooLarge");
  });

  it("ends with a summary and closes by itself, except with notes or a failure", () => {
    expect(copyView(paste(), job("completed"), undefined, report({}))).toMatchObject({
      headline: "Copied 47.3 GB · every file checked",
      detail: "4,000 files in 9 min · 87.0 MB/s",
      closesIn: 6,
      done: 1,
    });
    expect(copyView(paste(), job("completed"), undefined, report({ sentFiles: 0 }))).toMatchObject({ headline: "Nothing to copy", closesIn: 4 });
    expect(copyView(paste(), job("completedWithIssues"), undefined, report({ moreIssues: 2 })).closesIn).toBeUndefined();
    expect(copyView(paste({ state: "failed", errorCode: "DEVICE_DISCONNECTED" }))).toMatchObject({ phase: "failed", headline: "Could not start" });
  });

  it("draws a handheld for handhelds only", () => {
    expect(deviceKind("AYN Thor")).toBe("handheld");
    expect(artKind("AYN Thor")).toBe("handheld");
    expect(artKind("Thor (E:)", "usbStick")).toBe("usbStick");
    expect(artKind("Data (D:)", "unknown")).toBe("hdd");
    expect(deviceKind("Pixel 9")).toBe("phone");
    expect(deviceKind("Author's phone")).toBe("phone");
  });
});
