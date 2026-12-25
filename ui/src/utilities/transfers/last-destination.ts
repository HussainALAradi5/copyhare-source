import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { isReady } from "../../interfaces/enums/devices/device-state";

const KEY = "copyhare.lastDestinations";
const INTERNAL_STORAGE = "/sdcard";
/** Stands in the list where a device id would, for the folder on this PC. */
const PC = "pc";

/** Device id (or `pc`) to folder, the newest last. */
function read(): [string, string][] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(saved) ? saved.filter((e): e is [string, string] => Array.isArray(e) && e.length === 2 && e.every((v) => typeof v === "string")) : [];
  } catch {
    return [];
  }
}

export function rememberDestination({ kind, deviceId, path }: LocationDto) {
  const key = kind === "device" ? deviceId : PC;
  if (!key) return;
  try {
    localStorage.setItem(KEY, JSON.stringify([...read().filter(([id]) => id !== key), [key, path]]));
  } catch {
    // Without storage the next sheet starts at the internal storage.
  }
}

/** The PC folder files from a device last went to. */
export function lastPcFolder(): string | undefined {
  return read().find(([id]) => id === PC)?.[1];
}

/** The ready Android devices, the last used first, each with the folder last sent to. */
export function sendTargets(devices: DeviceDto[]): { device: DeviceDto; location: LocationDto }[] {
  const saved = read();
  const age = (id: string) => saved.findIndex(([device]) => device === id);
  return devices
    .filter((d) => isAndroid(d.kind) && isReady(d.state))
    .sort((a, b) => age(b.id) - age(a.id))
    .map((device) => ({
      device,
      location: { kind: "device", deviceId: device.id, path: saved.find(([id]) => id === device.id)?.[1] ?? INTERNAL_STORAGE },
    }));
}
