import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({ calls: [] as [string, { request?: unknown }][], replies: {} as Record<string, unknown> }));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: (command: string, args: { request?: unknown }) => {
    core.calls.push([command, args]);
    return Promise.resolve(core.replies[command]);
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import type { SettingsDto } from "../../interfaces/dtos/settings/settings-dto";
import { useSettingsStore } from "../../stores/settings/settings-store";
import { ConfirmDialog } from "../common/feedback/confirm-dialog";
import { NewTransferSheet } from "./new-transfer-sheet";

const plan = {
  planId: "p",
  totalFiles: 3,
  totalBytes: 30,
  alreadyThereFiles: 0,
  freeBytes: 1000,
  shortfallBytes: 0,
  tooLargeFiles: [],
  skipped: [],
  renamedCount: 2,
  lanes: 3,
  estimatedSeconds: 720,
  destinationExists: false,
  replaceRemoves: true,
};

describe("NewTransferSheet from a device", () => {
  beforeEach(() => {
    core.calls.length = 0;
    localStorage.clear();
    core.replies = {
      plan_transfer: plan,
      list_storage_roots: [{ location: { kind: "pc", path: "D:\\Users\\me\\Downloads" }, label: "Downloads" }],
    };
  });

  it("offers PC folders and says which names change", async () => {
    render(
      <MemoryRouter>
        <NewTransferSheet sources={[{ kind: "device", deviceId: "d", path: "/sdcard/DCIM" }]} mode="move" />
      </MemoryRouter>,
    );
    expect(screen.queryByRole("combobox", { name: "Device" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add folders" })).toBeNull();
    await userEvent.click(await screen.findByRole("button", { name: "Downloads" }));
    expect(await screen.findByText(/2 names change on this PC/)).toBeInTheDocument();
    expect(screen.getByText("About 12 min")).toBeInTheDocument();
    expect(screen.getByText(/free on D:/)).toBeInTheDocument();
    expect(screen.getByText(/The originals on the device are removed/)).toBeInTheDocument();
    expect(core.calls.some(([c]) => c === "list_presets")).toBe(false);
  });
});

describe("NewTransferSheet between drives", () => {
  it("offers the PC's drives for files of this PC and plans without lanes", async () => {
    core.calls.length = 0;
    localStorage.clear();
    core.replies = {
      plan_transfer: { ...plan, renamedCount: 0 },
      list_storage_roots: [{ location: { kind: "drive", deviceId: "stick", path: "E:\\" }, label: "Stick (E:)", isRestricted: false }],
    };
    render(
      <MemoryRouter>
        <NewTransferSheet sources={[{ kind: "pc", path: "C:\\Games" }]} />
      </MemoryRouter>,
    );
    expect(screen.getByRole("combobox", { name: "Device" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: "This PC and its drives" }));
    await userEvent.click(await screen.findByRole("button", { name: "Stick (E:)" }));
    expect(await screen.findByText(/free on E:/)).toBeInTheDocument();
    expect(screen.queryByText("Lanes")).toBeNull();
    const planned = core.calls.filter(([c]) => c === "plan_transfer").at(-1)?.[1];
    expect(JSON.stringify(planned)).toContain(JSON.stringify({ kind: "drive", deviceId: "stick", path: "E:\\" }));
  });
});

describe("NewTransferSheet presets and settings", () => {
  const preset = { id: "s", deviceId: "thor", label: "My games", destinationPath: "/sdcard/Library/games", contentHint: "switch", useCount: 2 };

  beforeEach(() => {
    core.calls.length = 0;
    localStorage.clear();
    core.replies = { plan_transfer: plan, list_presets: [preset], save_preset: preset, list_storage_roots: [] };
  });

  const show = () =>
    render(
      <MemoryRouter>
        <NewTransferSheet sources={[{ kind: "pc", path: "D:\\Island" }]} destination={{ kind: "device", deviceId: "thor", path: "/sdcard" }} />
        <ConfirmDialog />
      </MemoryRouter>,
    );

  it("renames and deletes the chosen preset, after asking", async () => {
    show();
    await userEvent.click(await screen.findByRole("button", { name: "My games" }));
    await userEvent.click(screen.getByRole("button", { name: "Rename My games" }));
    await userEvent.clear(screen.getByRole("textbox", { name: "Preset name" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Preset name" }), "Island{Enter}");
    const saved = core.calls.find(([c]) => c === "save_preset")?.[1];
    expect(saved).toEqual({ dto: { id: "s", deviceId: "thor", label: "Island", destinationPath: "/sdcard/Library/games", contentHint: "switch", policy: undefined } });

    await userEvent.click(await screen.findByRole("button", { name: "Delete My games" }));
    expect(core.calls.some(([c]) => c === "delete_preset")).toBe(false);
    await userEvent.click(await screen.findByRole("button", { name: "Delete" }));
    expect(core.calls.find(([c]) => c === "delete_preset")?.[1]).toEqual({ id: "s" });
  });

  it("shows the lanes and the check from Settings, and leaves them to the core", async () => {
    useSettingsStore.setState({ settings: { lanes: 5, verifyMode: "hash" } as SettingsDto });
    show();
    expect(screen.getByRole("combobox", { name: "Lanes", hidden: true })).toHaveValue("5");
    expect(screen.getByRole("combobox", { name: "Check copies by", hidden: true })).toHaveValue("hash");
    await vi.waitFor(() => expect(core.calls.some(([c]) => c === "plan_transfer")).toBe(true));
    expect(JSON.stringify(core.calls.find(([c]) => c === "plan_transfer")?.[1])).not.toContain("lanes");
    useSettingsStore.setState({ settings: null });
  });
});
