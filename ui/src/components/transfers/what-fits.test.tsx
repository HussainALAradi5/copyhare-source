import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";

type Args = { dto?: { exclude: string[]; skipTooLarge: boolean }; planId?: string; confirmed?: boolean };
const core = vi.hoisted(() => ({ calls: [] as [string, Args][], answer: (() => undefined) as (command: string, args: Args) => unknown }));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: (command: string, args: Args) => {
    core.calls.push([command, args]);
    return Promise.resolve(core.answer(command, args));
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { nameList, storageRootOf, sumUp } from "../../utilities/transfers/what-fits";
import { ConfirmDialog } from "../common/feedback/confirm-dialog";
import { NewTransferSheet } from "./new-transfer-sheet";

const GB = 1_000_000_000;
const item = (path: string, gb: number, fits: boolean, canStore = true) => ({ path, bytes: gb * GB, files: 1, isFolder: true, canStore, fits });
const fit = {
  roomBytes: 10 * GB,
  items: [item("Games/huge", 20, false), item("Games/big", 6, true), item("Games/small", 3, true), item("Games/film.iso", 0, false, false)],
  otherItems: 0,
  otherBytes: 0,
};
const base = {
  planId: "all", totalFiles: 4, totalBytes: 29 * GB, alreadyThereFiles: 0, freeBytes: 11 * GB, targetBytes: 64 * GB, shortfallBytes: 19 * GB,
  tooLargeFiles: ["Games/film.iso"], skipped: [], renamedCount: 0, lanes: 1, destinationExists: false, replaceRemoves: true, policy: "resume", whatFits: fit,
};
const fitting = { ...base, planId: "some", totalBytes: 9 * GB, shortfallBytes: 0, tooLargeFiles: [], whatFits: undefined };
const sizes = {
  entries: [
    { name: "Films", location: { kind: "pc", path: "E:\\Films" }, bytes: 40 * GB, isFolder: true, canDelete: true },
    { name: "Windows", location: { kind: "pc", path: "E:\\Windows" }, bytes: GB, isFolder: true, canDelete: false },
  ],
  otherBytes: 0,
  partial: false,
};

const open = async () => {
  const view = render(
    <MemoryRouter>
      <NewTransferSheet sources={[{ kind: "pc", path: "D:\\Games" }]} destination={{ kind: "pc", path: "E:\\Backup" }} />
      <ConfirmDialog />
    </MemoryRouter>,
  );
  await screen.findByText(/Not enough space/);
  return view;
};

describe("What fits", () => {
  beforeEach(() => {
    core.calls.length = 0;
    localStorage.clear();
    core.answer = (command, args) => {
      if (command === "plan_transfer") return args.dto?.exclude.length ? fitting : base;
      if (command === "start_transfer") return { id: "job" };
      if (command === "measure_folder") return sizes;
      if (command === "delete_entries") return { deleted: 1, failed: [], recycled: true };
      return [];
    };
  });

  it("ticks what fits, names the rest, and copies only that", async () => {
    const { container } = await open();
    expect(screen.getByRole("checkbox", { name: /huge/ })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: /small/ })).toBeChecked();
    const film = screen.getByRole("checkbox", { name: /film.iso/ });
    await userEvent.click(film);
    expect(film).not.toBeChecked();
    expect(screen.getByText(/huge, film.iso/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
    const found = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(found.violations.map((v) => v.id)).toEqual([]);

    await userEvent.click(screen.getByRole("button", { name: "Copy what fits" }));
    await waitFor(() => expect(core.calls.some(([c, a]) => c === "start_transfer" && a.planId === "some")).toBe(true));
    const planned = core.calls.filter(([c]) => c === "plan_transfer").at(-1)?.[1].dto;
    expect(planned).toMatchObject({ exclude: ["Games/huge", "Games/film.iso"], skipTooLarge: true });
  });

  it("turns the button off while the ticks do not fit, without planning again", async () => {
    await open();
    const planned = core.calls.filter(([c]) => c === "plan_transfer").length;
    await userEvent.click(screen.getByRole("checkbox", { name: /huge/ }));
    expect(screen.getByText(/19\.0 GB too much/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy what fits" })).toBeDisabled();
    await userEvent.click(screen.getByRole("checkbox", { name: /huge/ }));
    expect(screen.getByRole("button", { name: "Copy what fits" })).toBeEnabled();
    expect(core.calls.filter(([c]) => c === "plan_transfer")).toHaveLength(planned);
  });

  it("is one stop for Tab, with arrows inside", async () => {
    await open();
    const boxes = screen.getAllByRole("checkbox");
    expect(boxes.filter((box) => box.tabIndex === 0)).toHaveLength(1);
    boxes[0]!.focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(boxes[1]).toHaveFocus();
    await userEvent.keyboard("{End}");
    expect(boxes.at(-1)).toHaveFocus();
    await userEvent.keyboard("{Home} ");
    expect(boxes[0]).toHaveFocus();
    expect(boxes[0]).toBeChecked();
  });

  it("starts nothing when the space changed meanwhile", async () => {
    core.answer = (command) => (command === "plan_transfer" ? base : []);
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Copy what fits" }));
    await waitFor(() => expect(core.calls.filter(([c]) => c === "plan_transfer").length).toBeGreaterThan(2));
    expect(core.calls.some(([c]) => c === "start_transfer")).toBe(false);
  });

  it("shows what takes up space and deletes only after a yes", async () => {
    await open();
    await userEvent.click(screen.getByRole("button", { name: /What takes up space/ }));
    expect(await screen.findByRole("button", { name: "Films" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Delete Windows" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Delete Films" }));
    expect(core.calls.some(([c]) => c === "delete_entries")).toBe(false);
    await userEvent.click(await screen.findByRole("button", { name: "Delete" }));
    expect(await screen.findByText(/Empty the bin to get the space/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Films" }));
    await waitFor(() => expect(core.calls.at(-1)).toMatchObject(["measure_folder", { location: { path: "E:\\Films" } }]));
  });

  it("adds up, shortens lists, and finds the root", () => {
    expect(sumUp({ ...fit, otherBytes: GB }, new Set(["Games/small"]))).toMatchObject({ bytes: 4 * GB, count: 1, fits: true });
    expect(nameList(["a", "b", "c", "d", "e"])).toBe("a, b, c and 2 more");
    expect(storageRootOf({ kind: "device", deviceId: "d", path: "/storage/1234-5678/Library/x" }).path).toBe("/storage/1234-5678");
    expect(storageRootOf({ kind: "device", deviceId: "d", path: "/sdcard/Library" }).path).toBe("/sdcard");
    expect(storageRootOf({ kind: "pc", path: "E:\\Backup" }).path).toBe("E:\\");
  });
});
