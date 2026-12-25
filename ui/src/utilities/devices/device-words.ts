import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import type { DeviceState } from "../../interfaces/enums/devices/device-state";

/** The state in words, so it is never told by color alone. */
export function stateWords(state: DeviceState, problem?: string): string {
  switch (state) {
    case "connected":
      return "Ready";
    case "busy":
      return "Busy";
    case "unauthorized":
      return "Waiting for Allow";
    case "offline":
      return "Offline";
    case "needsSetup":
      if (problem === "DEVICE_DRIVER_MISSING") return "Driver missing";
      if (problem?.startsWith("ADB_")) return "Waiting for ADB";
      return "Needs setup";
  }
}

/** The next step for a device that is not ready, in plain words. */
export function nextStep(device: DeviceDto): string | null {
  if (device.state === "unauthorized") return "Unlock the device and tap Allow";
  if (device.state !== "needsSetup") return null;
  if (device.problem === "DEVICE_DRIVER_MISSING") return "Install the USB driver";
  if (device.problem?.startsWith("ADB_")) return "Setting up the Android connection";
  return "Turn on USB debugging";
}
