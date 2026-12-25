import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const core = vi.hoisted(() => ({
  replies: {} as Record<string, () => unknown>,
  calls: [] as string[],
  listeners: {} as Record<string, (message: { payload: { data: unknown } }) => void>,
}));
vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => false,
  invoke: async (command: string) => {
    core.calls.push(command);
    return core.replies[command]?.();
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: (typeof core.listeners)[string]) => {
    core.listeners[event] = handler;
    return Promise.resolve(() => undefined);
  },
}));

import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { useUpdatesStore } from "../../stores/updates/updates-store";
import { UpdateLine } from "./update-line";

const ready = { version: "1.0.1", notes: "Two things are better." };
const tell = (event: string, data: unknown) => act(() => core.listeners[event]!({ payload: { data } }));
const copies = (status: string) => act(() => useTransfersStore.setState({ queue: [{ id: "1", status }] as never }));

describe("UpdateLine", () => {
  beforeEach(() => {
    core.calls.length = 0;
    core.replies = { get_update_state: () => ({}) };
    useTransfersStore.setState({ queue: [] });
    useUpdatesStore.setState({ ready: undefined, installed: undefined, lastLookAt: undefined, later: null, installing: false, looking: false, share: null });
    useUpdatesStore.getState().start();
    render(<UpdateLine />);
  });

  it("appears when a version is found, and goes away with Later until another one comes", async () => {
    expect(screen.queryByRole("complementary")).toBeNull();
    tell("updates://state", { ready });
    expect(screen.getByRole("status")).toHaveTextContent("CopyHare 1.0.1 is ready");
    await userEvent.click(screen.getByRole("button", { name: "Later" }));
    expect(screen.queryByRole("complementary")).toBeNull();
    tell("updates://state", { ready });
    expect(screen.queryByRole("complementary")).toBeNull();
    tell("updates://state", { ready: { version: "1.0.2", notes: "" } });
    expect(screen.getByRole("status")).toHaveTextContent("1.0.2");
    expect(screen.queryByRole("button", { name: "What's new" })).toBeNull();
    tell("updates://state", {});
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("shows what is new", async () => {
    tell("updates://state", { ready });
    await userEvent.click(screen.getByRole("button", { name: "What's new" }));
    expect(await screen.findByRole("dialog", { name: "CopyHare 1.0.1" })).toHaveTextContent("Two things are better.");
  });

  it("tells about a version that came by itself until it is closed, after a newer one", async () => {
    core.replies.close_installed_update = () => ({});
    tell("updates://state", { ready, installed: { version: "1.0.0", notes: "First." } });
    expect(screen.getByRole("status")).toHaveTextContent("CopyHare 1.0.1 is ready");
    await userEvent.click(screen.getByRole("button", { name: "Later" }));
    expect(screen.getByRole("status")).toHaveTextContent("CopyHare was updated to 1.0.0");
    await userEvent.click(screen.getByRole("button", { name: "What's new" }));
    expect(await screen.findByRole("dialog", { name: "CopyHare 1.0.0" })).toHaveTextContent("First.");
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }));
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(core.calls).toContain("close_installed_update");
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("waits for copies, but not for paused ones", async () => {
    tell("updates://state", { ready });
    copies("running");
    expect(screen.getByRole("button", { name: "Update now" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Update now" })).toHaveAccessibleDescription("After the copies are done");
    copies("paused");
    expect(screen.getByRole("button", { name: "Update now" })).toBeEnabled();
  });

  it("counts the download, and offers it again when it fails", async () => {
    let fail: (reason: unknown) => void = () => undefined;
    core.replies.install_update = () => new Promise((_, reject) => (fail = reject));
    tell("updates://state", { ready });
    await userEvent.click(screen.getByRole("button", { name: "Update now" }));
    expect(screen.getByRole("button", { name: "Downloading…" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Later" })).toBeNull();
    tell("updates://progress", { receivedBytes: 1_290_000, totalBytes: 4_300_000 });
    expect(screen.getByRole("button", { name: "Downloading 30%" })).toBeDisabled();
    act(() => fail({ code: "UPDATE_NOT_TRUSTED", message: "signature" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Update now" })).toBeEnabled());
    expect(core.calls.filter((name) => name === "install_update")).toHaveLength(1);
  });
});
