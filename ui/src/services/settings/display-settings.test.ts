import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const zoom = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ setZoom: zoom }) }));

import { getTheme, setTheme } from "../theme/theme-service";
import { barStyleChoice, copyViewChoice, resetDisplay, startDisplay, textSizeChoice, useIsStandardDisplay } from "./display-settings";

/** What the other window's change looks like here. */
const elsewhere = (key: string, value: string) => {
  localStorage.setItem(key, value);
  window.dispatchEvent(new StorageEvent("storage", { key, newValue: value }));
};

describe("display settings", () => {
  beforeEach(() => {
    localStorage.clear();
    zoom.mockClear();
  });

  it("counts an unknown saved value as the default", () => {
    localStorage.setItem(textSizeChoice.key, "400");
    localStorage.setItem(barStyleChoice.key, "belt");
    expect(textSizeChoice.get()).toBe("100");
    expect(barStyleChoice.get()).toBe("plane");
  });

  it("zooms at the start and on a change in the other window, which changes the theme too", async () => {
    localStorage.setItem(textSizeChoice.key, "125");
    await startDisplay();
    expect(zoom).toHaveBeenLastCalledWith(1.25);
    elsewhere(textSizeChoice.key, "150");
    expect(zoom).toHaveBeenLastCalledWith(1.5);
    elsewhere("copyhare.theme", "dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
  });

  it("goes back to the standard look", () => {
    const { result } = renderHook(() => useIsStandardDisplay());
    expect(result.current).toBe(true);
    act(() => {
      setTheme("dark");
      copyViewChoice.set("large");
    });
    expect(result.current).toBe(false);
    act(() => resetDisplay());
    expect(result.current).toBe(true);
    expect(getTheme()).toBe("light");
    expect(document.documentElement.dataset.theme).toBe("light");
  });

  it("keeps a choice until the app closes when it cannot be saved", () => {
    const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    textSizeChoice.set("112");
    expect(textSizeChoice.get()).toBe("112");
    write.mockRestore();
    textSizeChoice.clear();
    expect(textSizeChoice.get()).toBe("100");
  });
});
