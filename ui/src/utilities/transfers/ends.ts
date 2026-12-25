import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { TransferJobDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { baseName } from "./transfer-words";

type Ends = Pick<TransferJobDto, "sources" | "destination">;

/** Whether the files come from a device to this PC. */
export function isFromDevice(sources: LocationDto[]): boolean {
  return sources[0]?.kind === "device";
}

/** Whether the copies end up on this PC: from a device, or between its drives. */
export function isToPc(destination?: LocationDto): boolean {
  return !!destination && destination.kind !== "device";
}

/** Whether no Android device takes part. */
export function isBetweenDrives({ sources, destination }: Ends): boolean {
  return !isFromDevice(sources) && isToPc(destination);
}

/** The device at one end of the transfer; between drives, the target drive. */
export function deviceIdOf({ sources, destination }: Ends): string | undefined {
  const device = [destination, ...sources].find((end) => end.kind === "device");
  return (device ?? destination).deviceId;
}

/** "on AYN Thor", or "in Downloads" for a PC folder: where the copies are. */
export function placeWords({ sources, destination }: Ends, device: string): string {
  const driveItself = !isFromDevice(sources) && /^[a-z]:[\\/]?$/i.test(destination.path);
  return isToPc(destination) && !driveItself ? `in ${baseName(destination.path)}` : `on ${device}`;
}
