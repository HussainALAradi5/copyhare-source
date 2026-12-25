import { describe, expect, it } from "vitest";
import type { BrowseRootDto, FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import {
  EMPTY_SELECTION,
  findByPrefix,
  hasWindowsForbiddenName,
  pathParts,
  rootOf,
  selectAt,
  visibleRange,
} from "./pane-logic";

const entry = (name: string): FileEntryDto => ({
  name,
  path: `/sdcard/${name}`,
  isFolder: false,
  size: 1,
  isHidden: false,
  isReadOnly: false,
});
const entries = ["alpha", "beta", "gamma", "delta"].map(entry);

const root = (path: string, label: string, kind: "pc" | "device" = "device"): BrowseRootDto => ({
  location: { kind, deviceId: kind === "device" ? "d1" : undefined, path },
  label,
  totalBytes: 0,
  freeBytes: 0,
  isRemovable: false,
  isRestricted: false,
});

describe("selection", () => {
  it("picks, toggles, and extends ranges", () => {
    let s = selectAt(entries, EMPTY_SELECTION, 1);
    expect(s.paths).toEqual(["/sdcard/beta"]);
    s = selectAt(entries, s, 3, { shift: true });
    expect(s.paths).toEqual(["/sdcard/beta", "/sdcard/gamma", "/sdcard/delta"]);
    s = selectAt(entries, s, 2, { ctrl: true });
    expect(s.paths).toEqual(["/sdcard/beta", "/sdcard/delta"]);
    expect(selectAt(entries, s, 9)).toBe(s);
  });

  it("jumps to typed names and wraps", () => {
    expect(findByPrefix(entries, "g", 0)).toBe(2);
    expect(findByPrefix(entries, "AL", 2)).toBe(0);
    expect(findByPrefix(entries, "z", 0)).toBe(-1);
  });
});

describe("paths", () => {
  it("builds breadcrumb parts from the storage root", () => {
    const sd = root("/sdcard", "Internal storage");
    const parts = pathParts({ kind: "device", deviceId: "d1", path: "/sdcard/Library/games" }, sd);
    expect(parts.map((p) => p.label)).toEqual(["Internal storage", "Library", "games"]);
    expect(parts[2]?.location.path).toBe("/sdcard/Library/games");
    const pc = pathParts({ kind: "pc", path: "D:\\Games\\Island" }, undefined);
    expect(pc.map((p) => p.location.path)).toEqual(["D:\\", "D:\\Games", "D:\\Games\\Island"]);
  });

  it("finds the longest matching root", () => {
    const roots = [root("/sdcard", "Internal"), root("/storage/AB12-CD34", "SD card")];
    expect(rootOf({ kind: "device", deviceId: "d1", path: "/storage/AB12-CD34/x" }, roots)?.label).toBe("SD card");
    expect(rootOf({ kind: "device", deviceId: "d2", path: "/sdcard" }, roots)).toBeUndefined();
  });

  it("notices names Windows forbids", () => {
    expect(hasWindowsForbiddenName([entry("a:b")])).toBe(true);
    expect(hasWindowsForbiddenName(entries)).toBe(false);
  });
});

describe("visibleRange", () => {
  it("draws only the rows in view plus overscan", () => {
    expect(visibleRange(0, 360, 36, 10000)).toEqual({ first: 0, last: 18 });
    expect(visibleRange(36000, 360, 36, 10000)).toEqual({ first: 992, last: 1018 });
    expect(visibleRange(0, 360, 36, 3)).toEqual({ first: 0, last: 3 });
  });
});
