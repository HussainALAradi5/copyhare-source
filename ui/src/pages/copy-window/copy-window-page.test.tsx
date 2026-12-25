import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PasteDto } from "../../interfaces/dtos/shell/shell-dtos";

const core = vi.hoisted(() => ({
  replies: {} as Record<string, unknown>,
  calls: [] as [string, unknown][],
  handlers: {} as Record<string, Set<(message: { payload: unknown }) => void>>,
}));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: (command: string, args: unknown) => {
    core.calls.push([command, args]);
    const reply = core.replies[command];
    return Promise.resolve(typeof reply === "function" ? (reply as (args: unknown) => unknown)(args) : reply);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: (message: { payload: unknown }) => void) => {
    (core.handlers[event] ??= new Set()).add(handler);
    return Promise.resolve(() => core.handlers[event]!.delete(handler));
  },
}));

import { barStyleChoice, copyViewChoice } from "../../services/settings/display-settings";
import { CopyWindowPage } from "./copy-window-page";

const send = (event: string, data: unknown) => act(() => core.handlers[event]!.forEach((handler) => handler({ payload: { type: "changed", at: "", data } })));
const job = { goesFirst: false, speedLimit: 0, id: "j", status: "running", sentBytes: 0, totalBytes: 100, sentFiles: 0, totalFiles: 10 };
const paste = {
  id: "p",
  state: "planning",
  mode: "copy",
  sources: [{ kind: "pc", path: "D:\\games\\Island" }],
  destination: { kind: "device", deviceId: "d", path: "/sdcard/Library" },
  deviceName: "AYN Thor",
} as PasteDto;

describe("CopyWindowPage", () => {
  beforeEach(() => {
    core.calls.length = 0;
    localStorage.clear();
    core.replies = { list_pastes: [paste], get_paste: paste, get_transfer: { job }, answer_paste: paste };
  });

  it("goes from getting ready to live numbers", async () => {
    render(<CopyWindowPage />);
    expect(await screen.findByRole("heading", { name: "Copying to AYN Thor" })).toBeInTheDocument();
    await send("shell://paste", { ...paste, state: "started", job });
    await send("transfers://progress", { ...job, sentBytes: 40, sentFiles: 4, currentSpeed: 30_000_000, eta: 30 });
    expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "40");
    expect(screen.getByText("40% · 30.0 MB/s · 30 s left")).toBeInTheDocument();
  });

  it("shows a copy from a device the other way round, with its folder at the end", async () => {
    core.replies.get_paste = {
      ...paste,
      state: "started",
      job: { ...job, status: "completed" },
      sources: [{ kind: "device", deviceId: "d", path: "/sdcard/DCIM" }],
      destination: { kind: "pc", path: "D:\\Photos" },
    };
    core.replies.get_transfer = { job: { ...job, status: "completed" } };
    render(<CopyWindowPage />);
    expect(await screen.findByRole("heading", { name: "Copied from AYN Thor" })).toBeInTheDocument();
    expect(screen.getByText("D:\\Photos")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Open folder" }));
    expect(core.calls).toContainEqual(["open_paste_folder", { id: "p" }]);
  });

  it("replaces through the Recycle Bin between drives, and says so", async () => {
    core.replies.get_paste = {
      ...paste,
      state: "needsChoice",
      plan: { destinationExists: true, replaceRemoves: true, shortfallBytes: 0 },
      destination: { kind: "pc", path: "E:\\Backup" },
      deviceName: "Data (E:)",
      driveMedia: "hdd",
    };
    render(<CopyWindowPage />);
    expect(await screen.findByRole("heading", { name: "Copying to Data (E:)" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Replace" }));
    expect(screen.getByText("What is there now goes to the Recycle Bin first")).toBeInTheDocument();
  });

  it("replaces file by file on a USB stick, which has no Recycle Bin", async () => {
    core.replies.get_paste = {
      ...paste,
      state: "needsChoice",
      plan: { destinationExists: true, replaceRemoves: false, shortfallBytes: 0 },
      destination: { kind: "pc", path: "E:\\" },
      deviceName: "Stick (E:)",
      driveMedia: "usbStick",
    };
    render(<CopyWindowPage />);
    await userEvent.click(await screen.findByRole("button", { name: "Replace" }));
    expect(screen.getByText("The old ones are gone for good. Files with other names stay.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Replace" }));
    expect(core.calls).toContainEqual(["answer_paste", { id: "p", policy: "replace" }]);
  });

  it("asks before replacing a folder on the device", async () => {
    core.replies.get_paste = { ...paste, state: "needsChoice", plan: { destinationExists: true, replaceRemoves: true, shortfallBytes: 0 } };
    render(<CopyWindowPage />);
    expect(await screen.findByRole("button", { name: "Skip" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "Replace" }));
    expect(core.calls.some(([c]) => c === "answer_paste")).toBe(false);
    expect(screen.getByRole("button", { name: "Go back" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "Delete and replace" }));
    expect(core.calls).toContainEqual(["answer_paste", { id: "p", policy: "replace" }]);
  });

  it("skips every file that is there, and copies only the rest", async () => {
    const plan = { destinationExists: true, shortfallBytes: 0, totalFiles: 12, alreadyThereFiles: 424, tooLargeFiles: [], skipped: [] };
    core.replies.get_paste = { ...paste, state: "needsChoice", plan };
    render(<CopyWindowPage />);
    expect(await screen.findByText("12 files are missing or different. Skip all copies only those.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Skip all" }));
    expect(core.calls).toContainEqual(["answer_paste", { id: "p", policy: "resume" }]);
  });

  it("hands a copy that does not fit to the main window", async () => {
    core.replies.get_paste = { ...paste, state: "needsChoice", plan: { destinationExists: false, shortfallBytes: 3_200_000_000, tooLargeFiles: [], skipped: [] } };
    render(<CopyWindowPage />);
    expect(await screen.findByText("3.2 GB more is needed. Nothing was copied yet.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Choose what fits" }));
    expect(core.calls).toContainEqual(["choose_for_paste", { id: "p" }]);
    expect(core.calls.some(([c]) => c === "answer_paste")).toBe(false);
  });

  it("starts nothing when every file is there already", async () => {
    const plan = { destinationExists: true, shortfallBytes: 0, totalFiles: 0, alreadyThereFiles: 436, tooLargeFiles: [], skipped: [] };
    core.replies.get_paste = { ...paste, state: "needsChoice", plan };
    render(<CopyWindowPage />);
    expect(await screen.findByText(/^Nothing is missing/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Skip all" }));
    expect(core.calls).toContainEqual(["close_paste", { id: "p" }]);
    expect(core.calls.some(([c]) => c === "answer_paste")).toBe(false);
  });

  it("switches to the detailed view for this window only; the next opens as chosen in Settings", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    const { unmount } = render(<CopyWindowPage />);
    await userEvent.click(await screen.findByRole("button", { name: "Show more" }));
    expect(core.calls).toContainEqual(["resize_copy_window", { detailed: true, pixelRatio: 1 }]);
    await send("transfers://progress", { ...job, sentBytes: 40, currentSpeed: 30_000_000, averageSpeed: 25_000_000, filesPerSecond: 0, eta: 700, currentItem: "dlc/a.pack" });
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "40");
    expect(screen.getByText("30.0 MB/s")).toBeInTheDocument();
    expect(screen.getByText("Quick · time for a coffee")).toBeInTheDocument();
    expect(screen.getByText(/average 25.0 MB\/s/)).toBeInTheDocument();
    expect(screen.getByText("dlc/a.pack")).toBeInTheDocument();
    unmount();
    const next = render(<CopyWindowPage />);
    expect(await screen.findByRole("button", { name: "Show more" })).toBeInTheDocument();
    next.unmount();
    copyViewChoice.set("large");
    render(<CopyWindowPage />);
    await userEvent.click(await screen.findByRole("button", { name: "Show less" }));
    expect(core.calls.at(-1)).toEqual(["resize_copy_window", { detailed: false, pixelRatio: 1 }]);
  });

  it("asks when the device is back, and goes on only after a yes", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    core.replies.get_transfer = { job: { ...job, status: "paused", errorCode: "DEVICE_RETURNED", sentBytes: 40 } };
    render(<CopyWindowPage />);
    expect(await screen.findByText("AYN Thor is back")).toBeInTheDocument();
    expect(screen.getByText("Resume from where it stopped? 40% is done")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(core.calls.some(([command]) => command === "resume_transfer")).toBe(false);
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(core.calls).toContainEqual(["resume_transfer", { id: "j" }]);
  });

  it("shows the classic bar as soon as it is chosen", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    const { container } = render(<CopyWindowPage />);
    await screen.findByRole("button", { name: "Pause" });
    expect(container.querySelector(".cw-stripes")).toBeNull();
    act(() => barStyleChoice.set("classic"));
    await waitFor(() => expect(container.querySelector(".cw-stripes")).not.toBeNull());
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "0");
  });

  it("cancels only after a second click, and Esc goes back", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    render(<CopyWindowPage />);
    await userEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Cancel this copy?")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(core.calls.some(([c]) => c === "cancel_transfer")).toBe(false);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await userEvent.click(screen.getByRole("button", { name: "Cancel it" }));
    expect(core.calls).toContainEqual(["cancel_transfer", { id: "j" }]);
  });

  it("pauses, offers Pause now for a long file, and resumes", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    render(<CopyWindowPage />);
    await screen.findByRole("button", { name: "Pause" });
    await userEvent.keyboard(" ");
    expect(core.calls).toContainEqual(["pause_transfer", { id: "j", now: false }]);
    await send("transfers://progress", { ...job, sentBytes: 40, currentSpeed: 30_000_000, pausing: true, pauseSeconds: 2 });
    expect(screen.getByText("40% · pausing")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Pause/ })).not.toBeInTheDocument();
    await send("transfers://progress", { ...job, sentBytes: 40, currentSpeed: 30_000_000, pausing: true, pauseSeconds: 125 });
    await userEvent.click(screen.getByRole("button", { name: "Pause now" }));
    expect(core.calls).toContainEqual(["pause_transfer", { id: "j", now: true }]);
    core.replies.get_transfer = { job: { ...job, status: "paused" } };
    await send("transfers://status", { id: "j", status: "paused", mode: "copy" });
    expect(screen.getByText("40% · paused")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(core.calls).toContainEqual(["resume_transfer", { id: "j" }]);
  });

  it("offers a copy alone only the limit", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    render(<CopyWindowPage />);
    await userEvent.selectOptions(await screen.findByRole("combobox", { name: "Speed limit of Island" }), "1 MB/s");
    expect(core.calls).toContainEqual(["set_transfer_speed_limit", { id: "j", limit: 1_000_000 }]);
    expect(screen.queryByRole("button", { name: /goes first/ })).not.toBeInTheDocument();
  });

  it("leaves Space to a focused button, and offers no pause while checking", async () => {
    core.replies.get_paste = { ...paste, state: "started", job };
    render(<CopyWindowPage />);
    (await screen.findByRole("button", { name: "Cancel" })).focus();
    await userEvent.keyboard(" ");
    expect(screen.getByText("Cancel this copy?")).toBeInTheDocument();
    expect(core.calls.some(([c]) => c === "pause_transfer")).toBe(false);
    await userEvent.keyboard("{Escape}");
    await send("transfers://progress", { ...job, status: "verifying" });
    expect(screen.queryByRole("button", { name: "Pause" })).not.toBeInTheDocument();
  });

  describe("with several copies", () => {
    const two = (state: string, more = {}) =>
      ["p", "q"].map((id, i) => ({
        ...paste,
        id,
        state,
        sources: [{ kind: "pc", path: i ? "D:\\Photos" : "D:\\Island" }],
        job: { ...job, id: `job-${id}`, totalBytes: 100 },
        ...more,
      }));
    const show = async (pastes: object[]) => {
      core.replies.list_pastes = pastes;
      core.replies.get_paste = ({ id }: { id: string }) => pastes.find((p) => (p as PasteDto).id === id);
      core.replies.get_transfer = ({ id }: { id: string }) => ({ job: { ...job, id } });
      const shown = render(<CopyWindowPage />);
      await screen.findByRole("heading", { name: "2 copies to AYN Thor" });
      return shown;
    };
    const progress = (id: string, more = {}) => send("transfers://progress", { ...job, id: `job-${id}`, sentBytes: 40, currentSpeed: 30_000_000, eta: 30, ...more });

    it("gives each its own lane, buttons, and progress", async () => {
      await show(two("started"));
      expect(core.calls).toContainEqual(["resize_copy_window", { detailed: false, pixelRatio: 1, lanes: { count: 2, asking: 0 } }]);
      await progress("p");
      await progress("q", { sentBytes: 10, currentSpeed: 5_000_000, eta: 60 });
      expect(screen.getAllByRole("progressbar").map((bar) => bar.getAttribute("aria-valuenow"))).toEqual(["40", "10"]);
      expect(screen.getByText("35.0 MB/s together · all done in 1 min")).toBeInTheDocument();
      await userEvent.click(screen.getByRole("button", { name: "Pause Photos" }));
      expect(core.calls.filter(([c]) => c === "pause_transfer")).toEqual([["pause_transfer", { id: "job-q", now: false }]]);
      await userEvent.click(screen.getByRole("button", { name: "Pause all" }));
      expect(core.calls.filter(([c]) => c === "pause_transfer")).toHaveLength(3);
    });

    it("lets one go first, limits one, and makes all equal again", async () => {
      await show(two("started"));
      await progress("p");
      await progress("q", { currentSpeed: 10_000_000 });
      expect(screen.getByRole("img", { name: "Speed: Island 75%, Photos 25%" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Equal speed" })).not.toBeInTheDocument();
      await userEvent.click(screen.getByRole("button", { name: "Photos goes first" }));
      expect(core.calls).toContainEqual(["set_transfer_first", { id: "job-q", first: true }]);
      await userEvent.selectOptions(screen.getByRole("combobox", { name: "Speed limit of Island" }), "10 MB/s");
      expect(core.calls).toContainEqual(["set_transfer_speed_limit", { id: "job-p", limit: 10_000_000 }]);
      await send("transfers://queue", [{ ...job, id: "job-p", speedLimit: 10_000_000 }, { ...job, id: "job-q", goesFirst: true }]);
      expect(screen.getByText("max 10 MB/s")).toBeInTheDocument();
      expect(screen.getByText("First")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Photos goes first" })).toHaveAttribute("aria-pressed", "true");
      await userEvent.click(screen.getByRole("button", { name: "Equal speed" }));
      expect(core.calls.some(([c]) => c === "set_equal_speed")).toBe(true);
    });

    it("grows when a paste comes, and shrinks to one when a copy is closed", async () => {
      core.replies.get_paste = { ...paste, state: "started", job };
      render(<CopyWindowPage />);
      await screen.findByRole("heading", { name: "Copying to AYN Thor" });
      await send("shell://paste", { ...paste, id: "q" });
      expect(await screen.findByRole("heading", { name: "2 copies to AYN Thor" })).toBeInTheDocument();
      core.replies.get_transfer = { job: { ...job, status: "cancelled" } };
      await send("transfers://status", { id: "j", status: "cancelled", mode: "copy" });
      await userEvent.click((await screen.findAllByRole("button", { name: "Close Island" }))[0]!);
      expect(await screen.findByRole("heading", { name: "Copying to AYN Thor" })).toBeInTheDocument();
      expect(core.calls).toContainEqual(["close_paste", { id: "p" }]);
      expect(core.calls.at(-1)).not.toEqual(["resize_copy_window", { detailed: true, pixelRatio: 1 }]);
    });

    it("asks inside the lane, and opens the details of one", async () => {
      const [first, second] = two("started");
      await show([first!, { ...second, state: "needsChoice", job: undefined, plan: { destinationExists: true, replaceRemoves: true, shortfallBytes: 0 } }]);
      expect(core.calls).toContainEqual(["resize_copy_window", { detailed: false, pixelRatio: 1, lanes: { count: 2, asking: 1 } }]);
      await userEvent.click(screen.getByRole("button", { name: "Keep both" }));
      expect(core.calls).toContainEqual(["answer_paste", { id: "q", policy: "keepBoth" }]);
      await userEvent.click(screen.getByRole("button", { name: "Details of Island" }));
      expect(await screen.findByRole("heading", { name: "Copying to AYN Thor" })).toBeInTheDocument();
      expect(core.calls).toContainEqual(["resize_copy_window", { detailed: true, pixelRatio: 1 }]);
      await userEvent.click(screen.getByRole("button", { name: "All copies" }));
      expect(await screen.findByRole("heading", { name: "2 copies to AYN Thor" })).toBeInTheDocument();
    });
  });
});
