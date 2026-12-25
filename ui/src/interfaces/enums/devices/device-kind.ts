/** Mirrors the core's `DeviceKind`. */
export type DeviceKind = "androidDevice" | "emulator" | "mtpOnly" | "localDrive" | "removableDrive";

export const isAndroid = (kind: DeviceKind) => kind === "androidDevice" || kind === "emulator" || kind === "mtpOnly";
export const isDrive = (kind: DeviceKind) => kind === "localDrive" || kind === "removableDrive";
