/** A place on the PC, a device, or a drive. Shared by browse and transfers. */
export type LocationKind = "pc" | "device" | "drive";

export interface LocationDto {
  kind: LocationKind;
  /** For device and drive locations. */
  deviceId?: string;
  path: string;
}

/** True when both point at the same place (PC and drive paths ignore case). */
export function sameLocation(a: LocationDto, b: LocationDto): boolean {
  if (a.kind !== b.kind || a.deviceId !== b.deviceId) return false;
  return a.kind === "device" ? a.path === b.path : a.path.toLowerCase() === b.path.toLowerCase();
}
