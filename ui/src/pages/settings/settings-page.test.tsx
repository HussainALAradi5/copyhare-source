import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../../interfaces/dtos/settings/settings-dto";

const core = vi.hoisted(() => ({ replies: {} as Record<string, unknown>, calls: [] as [string, unknown][] }));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: async (command: string, args: unknown) => {
    core.calls.push([command, args]);
    const reply = core.replies[command];
    return typeof reply === "function" ? (reply as (args: unknown) => unknown)(args) : reply;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));

import { ConfirmDialog } from "../../components/common/feedback/confirm-dialog";
import { ShortcutsDialog } from "../../components/common/help/shortcuts-dialog";
import { useAppShortcuts } from "../../hooks/common/use-app-shortcuts";
import { resetDisplay } from "../../services/settings/display-settings";
import { useHelpStore } from "../../stores/common/help-store";
import { useSettingsStore } from "../../stores/settings/settings-store";
import { SettingsPage } from "./settings-page";

const defaults: Settings = { showCopiesIn: "smallWindow", whenDeviceReturns: "resume", keepAwake: true, photoMode: true, speedLimit: 0, historyDays: 0, showEmulators: false, verifyMode: "size", copiesAtOnce: 3, lanes: 3, lookForUpdates: true, installUpdates: false };

function Page() {
  useAppShortcuts();
  return (
    <>
      <SettingsPage />
      <ShortcutsDialog />
      <ConfirmDialog />
    </>
  );
}
const open = () => render(<MemoryRouter><Page /></MemoryRouter>);
const sent = (command: string) => core.calls.filter(([name]) => name === command).map(([, args]) => args);
const choice = (group: string, name: string) => within(screen.getByRole("radiogroup", { name: group })).getByRole("radio", { name });

describe("SettingsPage", () => {
  beforeEach(() => {
    core.calls.length = 0;
    localStorage.clear();
    resetDisplay();
    useSettingsStore.setState({ settings: null, error: null });
    useHelpStore.setState({ open: false });
    const saved: Settings = { ...defaults };
    core.replies = {
      get_settings: () => ({ ...saved, defaults }),
      update_setting: ({ key, value }: { key: keyof Settings; value: string }) => {
        Object.assign(saved, { [key]: typeof defaults[key] === "number" ? Number(value) : typeof defaults[key] === "boolean" ? value === "true" : value });
        return { ...saved, defaults };
      },
      reset_settings: () => ({ ...Object.assign(saved, defaults), defaults }),
      count_old_history: 0,
    };
  });

  it("saves each change at once, as text", async () => {
    open();
    await userEvent.click(await screen.findByRole("switch", { name: "Keep the PC awake while copying" }));
    await userEvent.click(screen.getByRole("switch", { name: "Photo mode for big copies" }));
    await userEvent.click(choice("When a device comes back", "Ask me"));
    await userEvent.click(choice("Speed limit for new copies", "20 MB/s"));
    expect(choice("Copies you start here show in", "Small window")).toBeChecked();
    await userEvent.click(choice("Copies you start here show in", "Both"));
    await userEvent.click(choice("Colours", "Dark"));
    expect(sent("update_setting")).toEqual([
      { key: "keepAwake", value: "false" },
      { key: "photoMode", value: "false" },
      { key: "whenDeviceReturns", value: "ask" },
      { key: "speedLimit", value: "20000000" },
      { key: "showCopiesIn", value: "both" },
    ]);
    expect(document.documentElement.dataset.theme).toBe("dark");
    await waitFor(() => expect(choice("When a device comes back", "Ask me")).toBeChecked());
  });

  it("brings the old value back when it cannot be saved", async () => {
    core.replies.update_setting = () => Promise.reject({ code: "DATABASE_ERROR", message: "locked" });
    open();
    const awake = await screen.findByRole("switch", { name: "Keep the PC awake while copying" });
    await userEvent.click(awake);
    await waitFor(() => expect(awake).toBeChecked());
  });

  it("asks before a shorter history removes copies, and only then", async () => {
    open();
    await screen.findByRole("radiogroup", { name: "Keep copies" });
    await userEvent.click(choice("Keep copies", "1 year"));
    expect(sent("update_setting")).toEqual([{ key: "historyDays", value: "365" }]);
    core.replies.count_old_history = 12;
    await userEvent.click(choice("Keep copies", "3 months"));
    expect(await screen.findByText("12 copies are older than 3 months. The copied files stay where they are.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(sent("update_setting")).toHaveLength(1);
    expect(choice("Keep copies", "1 year")).toBeChecked();
    await userEvent.click(choice("Keep copies", "3 months"));
    await userEvent.click(await screen.findByRole("button", { name: "Remove" }));
    expect(sent("update_setting").at(-1)).toEqual({ key: "historyDays", value: "90" });
  });

  it("returns everything to default after asking", async () => {
    open();
    const back = screen.getByRole("button", { name: "Return everything to default" });
    expect(await screen.findByText("Everything is at its default.")).toBeInTheDocument();
    expect(back).toBeDisabled();
    await userEvent.click(choice("Text size", "125%"));
    expect(back).toBeEnabled();
    await userEvent.click(back);
    await userEvent.click(await screen.findByRole("button", { name: "Return to default" }));
    await waitFor(() => expect(choice("Text size", "100%")).toBeChecked());
    expect(sent("reset_settings")).toHaveLength(1);
  });

  it("keeps the look usable when the settings cannot be read", async () => {
    core.replies.get_settings = () => Promise.reject({ code: "DATABASE_ERROR", message: "broken" });
    open();
    expect(await screen.findByRole("alert")).toHaveTextContent("could not read or save its data");
    expect(screen.queryByRole("region", { name: "Copying" })).toBeNull();
    await userEvent.click(choice("Background", "Still"));
    expect(choice("Background", "Still")).toBeChecked();
    core.replies.get_settings = { ...defaults, defaults };
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("region", { name: "Copying" })).toBeInTheDocument();
  });

  it("says when Windows decides about colours and animations", async () => {
    const real = window.matchMedia;
    window.matchMedia = ((query: string) => ({ ...real(query), matches: true, addEventListener: () => undefined, removeEventListener: () => undefined })) as typeof window.matchMedia;
    open();
    expect(await screen.findByText(/Windows' colours are used/)).toBeInTheDocument();
    expect(screen.getByText(/Windows has animations switched off/)).toBeInTheDocument();
    window.matchMedia = real;
  });

  it("opens the shortcuts with F1, and the folders", async () => {
    open();
    await act(() => userEvent.keyboard("{F1}"));
    expect(await screen.findByRole("dialog", { name: "Keyboard shortcuts" })).toHaveTextContent("New transfer");
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    await userEvent.click(screen.getByRole("button", { name: "Open log folder" }));
    expect(sent("open_app_folder")).toEqual([{ folder: "logs" }]);
  });

  it("looks for updates when asked, and opens the terms and every license", async () => {
    core.replies.check_for_update = { lastLookAt: new Date().toISOString() };
    open();
    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("Up to date, checked today")).toBeInTheDocument();
    const install = await screen.findByRole("switch", { name: "Install updates by itself" });
    expect(install).not.toBeChecked();
    await userEvent.click(install);
    await userEvent.click(screen.getByRole("switch", { name: "Look for updates by itself" }));
    expect(sent("update_setting")).toEqual([{ key: "installUpdates", value: "true" }, { key: "lookForUpdates", value: "false" }]);
    expect(install).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Terms" }));
    await userEvent.click(screen.getByRole("button", { name: "Licenses" }));
    await userEvent.click(await screen.findByRole("button", { name: "Read every license" }));
    expect(sent("open_document")).toEqual([{ document: "terms" }, { document: "notices" }]);
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    core.replies.check_for_update = { ready: { version: "1.0.1", notes: "" } };
    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("CopyHare 1.0.1 is ready")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Update now" })).toBeEnabled();
  });
});
