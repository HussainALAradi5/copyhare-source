import { GUIDE_STEPS } from "../../constants/devices/guide-steps";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isReady } from "../../interfaces/enums/devices/device-state";

const LAST = GUIDE_STEPS.length - 1;

/** The step the device's state asks for; `null` once it is ready. */
export function stepFor(device: DeviceDto | undefined): number | null {
  if (!device) return 0;
  if (isReady(device.state)) return null;
  if (device.state === "unauthorized") return LAST;
  return 1;
}
