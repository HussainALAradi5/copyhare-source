import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { ERROR_MESSAGES, messageFor, UNKNOWN_ERROR_MESSAGE } from "./messages";

/** The core's codes, read from its source so a new code without words fails here. */
function coreCodes(): string[] {
  const source = readFileSync(resolve(process.cwd(), "../core/src/errors/codes.rs"), "utf8");
  return [...source.matchAll(/pub const [A-Z_]+: &str = "([A-Z_]+)";/g)].map((match) => match[1] ?? "");
}

describe("messageFor", () => {
  it("has words for every core error code", () => {
    const codes = coreCodes();
    expect(codes.length).toBeGreaterThan(5);
    expect(codes.filter((code) => !(code in ERROR_MESSAGES))).toEqual([]);
  });

  it("says what happened and never shows the raw code", () => {
    for (const message of Object.values(ERROR_MESSAGES)) {
      expect(message).not.toMatch(/[A-Z]{3,}_[A-Z]/);
      expect(message.endsWith(".")).toBe(true);
    }
  });

  it("falls back for unknown codes", () => {
    expect(messageFor({ code: "SOMETHING_NEW" })).toBe(UNKNOWN_ERROR_MESSAGE);
  });
});
