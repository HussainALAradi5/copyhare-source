import { describe, expect, it, vi } from "vitest";

// A plain function, not vi.fn: Vitest tracks the promises a vi.fn returns and would report a handled
// rejection as unhandled.
const tauri = vi.hoisted(() => ({
  calls: [] as unknown[][],
  result: (): Promise<unknown> => Promise.resolve(undefined),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => {
    tauri.calls.push(args);
    return tauri.result();
  },
}));

import { AppError } from "./app-error";
import { call } from "./command-client";

describe("call", () => {
  it("returns the command's result", async () => {
    tauri.result = () => Promise.resolve({ name: "CopyHare" });
    await expect(call("get_app_info")).resolves.toEqual({ name: "CopyHare" });
    expect(tauri.calls.at(-1)).toEqual(["get_app_info", undefined]);
  });

  it("turns a core failure into an AppError with its code and details", async () => {
    tauri.result = () => Promise.reject({ code: "PATH_UNSAFE", message: "leaves its folder", details: { path: "../x" } });
    const error = (await call("x").catch((e: unknown) => e)) as AppError;
    expect(error).toBeInstanceOf(AppError);
    expect([error.code, error.message, error.details]).toEqual(["PATH_UNSAFE", "leaves its folder", { path: "../x" }]);
  });

  it("treats unknown failures as INTERNAL_ERROR", async () => {
    tauri.result = () => Promise.reject("window closed");
    const error = (await call("x").catch((e: unknown) => e)) as AppError;
    expect([error.code, error.message]).toEqual(["INTERNAL_ERROR", "window closed"]);
  });
});
