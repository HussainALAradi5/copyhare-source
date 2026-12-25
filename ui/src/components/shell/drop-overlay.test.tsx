import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
const fire = vi.hoisted(() => ({ current: undefined as ((event: { payload: unknown }) => void) | undefined }));
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (handler: (event: { payload: unknown }) => void) => {
      fire.current = handler;
      return Promise.resolve(() => undefined);
    },
  }),
}));

import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { useShellStore } from "../../stores/shell/shell-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { rememberDestination, sendTargets } from "../../utilities/transfers/last-destination";
import { DropOverlay } from "./drop-overlay";

const device = (id: string, displayName: string, state = "connected") =>
  ({ id, serial: id, kind: "androidDevice", state, displayName, model: "", brand: "", linkSpeed: "unknown", storageRoots: [] }) as unknown as DeviceDto;
const at = { x: 0, y: 0 };
/** jsdom has no layout, so tests say what is under the pointer. */
const pointAt = (element: Element) => Object.assign(document, { elementFromPoint: () => element });
const send = (payload: unknown) => act(() => fire.current?.({ payload }));

describe("DropOverlay", () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset().mockResolvedValue({});
    act(() => {
      useDevicesStore.setState({ devices: [device("a", "Odin 2"), device("b", "AYN Thor"), device("c", "Away", "offline")] });
      useShellStore.setState({ openFolder: null });
      useTransfersStore.setState({ sheet: null });
    });
    rememberDestination({ kind: "device", deviceId: "b", path: "/sdcard/Library" });
  });

  it("offers ready devices, the last used first with its folder", () => {
    expect(sendTargets(useDevicesStore.getState().devices).map((t) => [t.device.id, t.location.path])).toEqual([
      ["b", "/sdcard/Library"],
      ["a", "/sdcard"],
    ]);
  });

  it("sends to the target under the pointer, and asks where anywhere else", () => {
    pointAt(document.body);
    render(<DropOverlay />);
    send({ type: "enter", paths: ["D:\\Games\\Island"], position: at });
    const thor = screen.getByText("AYN Thor").closest("li")!;
    expect(screen.queryByText("Away")).toBeNull();
    pointAt(thor);
    send({ type: "drop", paths: ["D:\\Games\\Island"], position: at });
    expect(invoke).toHaveBeenCalledWith("send_files", {
      sources: ["D:\\Games\\Island"],
      target: { kind: "device", deviceId: "b", path: "/sdcard/Library" },
    });
    expect(useTransfersStore.getState().sheet).toBeNull();

    pointAt(document.body);
    send({ type: "enter", paths: ["D:\\a"], position: at });
    send({ type: "drop", paths: ["D:\\a"], position: at });
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(useTransfersStore.getState().sheet?.sources).toEqual([{ kind: "pc", path: "D:\\a" }]);
  });

  it("refuses text and stays out of the way of a dialog", () => {
    render(<DropOverlay />);
    pointAt(document.body);
    send({ type: "enter", paths: [], position: at });
    expect(screen.getByText("Drop files or folders")).toBeInTheDocument();
    send({ type: "drop", paths: [], position: at });
    expect(useTransfersStore.getState().sheet).toBeNull();

    render(<div role="dialog" />);
    send({ type: "enter", paths: ["D:\\a"], position: at });
    send({ type: "drop", paths: ["D:\\a"], position: at });
    expect(useTransfersStore.getState().sheet).toBeNull();
  });
});
