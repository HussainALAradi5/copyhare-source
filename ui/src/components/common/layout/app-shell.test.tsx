import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { NAV_ITEMS } from "../../../app/navigation";
import { AppShell } from "./app-shell";

vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => false, invoke: vi.fn() }));

function renderShell(path = "/") {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <AppShell nav={NAV_ITEMS} status={{ health: { database: { ok: true }, adb: { ok: false, code: "ADB_NOT_AVAILABLE" }, dataDir: { ok: true } }, version: "0.1.0" }}>
        <h1>Page</h1>
      </AppShell>
    </MemoryRouter>,
  );
}

describe("AppShell", () => {
  it("starts with a skip link to the page", async () => {
    renderShell();
    await userEvent.tab();
    expect(screen.getByRole("link", { name: "Skip to content" })).toHaveFocus();
    expect(screen.getByRole("main")).toHaveAttribute("id", "main");
  });

  it("marks the current page in the navigation", () => {
    renderShell("/history");
    const nav = screen.getByRole("navigation");
    expect(screen.getAllByRole("link").filter((l) => nav.contains(l))).toHaveLength(6);
    expect(screen.getByRole("link", { name: "History" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Desk" })).not.toHaveAttribute("aria-current");
  });

  it("shows health and version in the status bar, explaining problems", () => {
    renderShell();
    const status = screen.getByRole("contentinfo", { name: "Status" });
    expect(status).toHaveTextContent("Data: ready");
    expect(status).toHaveTextContent("Android connection: needs attention");
    expect(status).toHaveTextContent("CopyHare 0.1.0");
    expect(screen.getByText("Android connection: needs attention").parentElement).toHaveAttribute("title", expect.stringContaining("could not be set up"));
  });

  it("names the theme switch with the other theme, light or dark only", () => {
    renderShell();
    expect(screen.getByRole("button", { name: "Theme: light. Switch to dark" })).toBeInTheDocument();
  });

  it("switches the background between moving and still", async () => {
    renderShell();
    await userEvent.click(screen.getByRole("button", { name: "Background: moving. Make it still" }));
    expect(screen.getByRole("button", { name: "Background: still. Make it move" })).toHaveAttribute("aria-pressed", "true");
  });
});
