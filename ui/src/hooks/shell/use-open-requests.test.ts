import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => false, invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));

import { useDevicesStore } from "../../stores/devices/devices-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { useOpenRequests } from "./use-open-requests";

beforeEach(() => {
  invoke.mockReset();
  act(() => {
    useDevicesStore.setState({ devices: [], loaded: true });
    useTransfersStore.setState({ sheet: { sources: [] } });
  });
});

it("waits for the open sheet to close, then opens with what Explorer sent", async () => {
  const sources = [{ kind: "pc", path: "D:\\Games" }];
  invoke.mockResolvedValue({ mode: "move", sources, missing: 0 });
  renderHook(() => useOpenRequests());
  expect(invoke).not.toHaveBeenCalled();
  act(() => useTransfersStore.getState().closeSheet());
  await waitFor(() => expect(useTransfersStore.getState().sheet).toEqual({ sources, mode: "move", destination: undefined }));
});

it("opens nothing when every selected item is gone", async () => {
  invoke.mockResolvedValue({ mode: "copy", sources: [], missing: 2 });
  act(() => useTransfersStore.getState().closeSheet());
  renderHook(() => useOpenRequests());
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("take_open_request", undefined));
  expect(useTransfersStore.getState().sheet).toBeNull();
});

it("keeps the target of a paste that did not fit", async () => {
  const destination = { kind: "pc" as const, path: "E:\\Backup" };
  invoke.mockResolvedValue({ mode: "move", sources: [{ kind: "pc", path: "D:\\Games" }], missing: 0, destination });
  act(() => useTransfersStore.getState().closeSheet());
  renderHook(() => useOpenRequests());
  await waitFor(() => expect(useTransfersStore.getState().sheet).toMatchObject({ mode: "move", destination }));
});
