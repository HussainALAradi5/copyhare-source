import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it } from "vitest";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { HomePage } from "./home-page";

const thor: DeviceDto = {
  id: "1",
  serial: "SERIAL01",
  kind: "androidDevice",
  state: "connected",
  model: "AYN Thor",
  brand: "AYN",
  displayName: "AYN Thor",
  linkSpeed: "usb2HighSpeed",
  storageRoots: [{ path: "/sdcard", label: "Internal storage", totalBytes: 1_000_000_000_000, freeBytes: 870_000_000_000, isRemovable: false, isRestricted: false }],
};

const page = () =>
  render(
    <MemoryRouter>
      <HomePage />
    </MemoryRouter>,
  );

describe("HomePage", () => {
  beforeEach(() => useDevicesStore.setState({ devices: [], adb: null, loaded: true }));

  it("greets and explains how to start when no device is connected", () => {
    page();
    expect(screen.getByRole("heading", { level: 1, name: "What shall we move today?" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Devices" })).toHaveTextContent("Plug in your Android device with a USB cable");
  });

  it("shows a ready device with its state, link speed warning, and free space in words", () => {
    useDevicesStore.setState({ devices: [thor] });
    page();
    const card = screen.getByRole("button", { name: /AYN Thor/ });
    expect(card).toHaveTextContent("Ready");
    expect(card).toHaveTextContent("USB 2.0: about 40 MB/s at most");
    expect(card).toHaveTextContent("870 GB free of 1.0 TB");
    expect(screen.queryByText("No devices yet")).not.toBeInTheDocument();
  });

  it("tells the next step for a device waiting for Allow", () => {
    useDevicesStore.setState({ devices: [{ ...thor, state: "unauthorized", problem: "DEVICE_UNAUTHORIZED" }] });
    page();
    expect(screen.getByRole("button", { name: /AYN Thor/ })).toHaveTextContent("Unlock the device and tap Allow");
  });

  it("explains an ADB that is not available, with Retry and Choose adb.exe", () => {
    useDevicesStore.setState({ adb: { ready: false, installing: false, source: "none", serverState: "stopped", errorCode: "ADB_NOT_AVAILABLE" } });
    page();
    expect(screen.getByRole("status")).toHaveTextContent("ADB could not be set up");
    expect(screen.getByRole("button", { name: "Choose adb.exe" })).toBeInTheDocument();
  });
});
