import { describe, expect, it } from "vitest";
import { formatBytes } from "./format-bytes";

describe("formatBytes", () => {
  it("uses one decimal below 100 and whole numbers above", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(999)).toBe("999 B");
    expect(formatBytes(47_300_000_000)).toBe("47.3 GB");
    expect(formatBytes(870_984_265_728)).toBe("871 GB");
    expect(formatBytes(1_002_629_873_664)).toBe("1.0 TB");
  });
});
