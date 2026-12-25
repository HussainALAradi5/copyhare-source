import { beforeEach, describe, expect, it, vi } from "vitest";
import { applyTheme, getTheme, setTheme, THEME_STORAGE_KEY } from "./theme-service";

describe("theme service", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.mocked(window.matchMedia).mockImplementation(
      (query: string) => ({ matches: false, media: query, addEventListener: vi.fn(), removeEventListener: vi.fn() }) as unknown as MediaQueryList,
    );
  });

  it("starts light", () => {
    expect(getTheme()).toBe("light");
  });

  it("saves the theme and sets data-theme", () => {
    setTheme("dark");
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(getTheme()).toBe("dark");
  });

  it("cross-fades colors unless motion is reduced", () => {
    applyTheme("dark");
    expect(document.documentElement.classList.contains("theme-transition")).toBe(true);
    document.documentElement.classList.remove("theme-transition");
    vi.mocked(window.matchMedia).mockImplementation(
      (query: string) => ({ matches: query.includes("reduce"), media: query, addEventListener: vi.fn(), removeEventListener: vi.fn() }) as unknown as MediaQueryList,
    );
    applyTheme("dark");
    expect(document.documentElement.classList.contains("theme-transition")).toBe(false);
  });

  it("treats a broken or old saved value, such as system, as light", () => {
    localStorage.setItem(THEME_STORAGE_KEY, "system");
    expect(getTheme()).toBe("light");
  });
});
