import { describe, expect, it } from "vitest";
import type { TransferPlanDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { keepWord, keepWords, nothingToCopy } from "./already-there";

const plan = (over: Partial<TransferPlanDto> = {}) => ({ totalFiles: 0, alreadyThereFiles: 436, tooLargeFiles: [], skipped: [], ...over }) as unknown as TransferPlanDto;

describe("what is already there", () => {
  it("has nothing to copy only when every file is there and the same", () => {
    expect(nothingToCopy(plan(), "copy")).toBe(true);
    expect(nothingToCopy(plan({ totalFiles: 1 }), "copy")).toBe(false);
    expect(nothingToCopy(plan({ alreadyThereFiles: 0 }), "copy")).toBe(false);
    expect(nothingToCopy(plan({ tooLargeFiles: ["a.iso"] }), "copy")).toBe(false);
    expect(nothingToCopy(plan({ skipped: [{ path: "a", kind: "unreadable" as never }] }), "copy")).toBe(false);
    expect(nothingToCopy(undefined, "copy")).toBe(false);
  });

  it("never calls it Skip when originals are removed", () => {
    expect(nothingToCopy(plan(), "move")).toBe(false);
    expect(keepWord(plan(), "move")).toBe("Finish move");
    expect(keepWords(plan(), "move")).toContain("removes the checked originals");
  });

  it("says Skip all when more than one file is there", () => {
    expect(keepWord(plan(), "copy")).toBe("Skip all");
    expect(keepWord(plan({ alreadyThereFiles: 1 }), "copy")).toBe("Skip");
    expect(keepWord(undefined, "copy")).toBe("Skip");
  });

  it("says how many files are left", () => {
    expect(keepWords(plan(), "copy")).toContain("Nothing is missing");
    expect(keepWords(plan({ totalFiles: 1 }), "copy")).toBe("1 file is missing or different. Skip all copies only that.");
    expect(keepWords(plan({ totalFiles: 1200 }), "copy")).toBe("1,200 files are missing or different. Skip all copies only those.");
  });
});
