/** Mirrors the core's `DeviceState`. */
export type DeviceState = "connected" | "needsSetup" | "unauthorized" | "offline" | "busy";

export const isReady = (state: DeviceState) => state === "connected" || state === "busy";
