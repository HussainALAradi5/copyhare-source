import { open } from "@tauri-apps/plugin-dialog";
import { create } from "zustand";
import { EVENTS } from "../../config/events";
import type { AdbStatusDto } from "../../interfaces/dtos/devices/adb-status-dto";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { isAndroid } from "../../interfaces/enums/devices/device-kind";
import { isReady } from "../../interfaces/enums/devices/device-state";
import { toAppError, type AppError } from "../../services/common/app-error";
import { subscribe } from "../../services/common/event-subscriber";
import { deviceService } from "../../services/devices/device-service";
import { confirm, messageFor, notify } from "../../services/feedback";
import { announce } from "../common/announcer-store";

interface DevicesState {
  devices: DeviceDto[];
  adb: AdbStatusDto | null;
  loaded: boolean;
  error: AppError | null;
  /** Loads the list and ADB status once and keeps them live from core events; returns the cleanup. */
  start: () => () => void;
  reload: () => Promise<void>;
  installAdb: () => Promise<void>;
  chooseAdb: () => Promise<void>;
  restartAdb: () => Promise<void>;
  rename: (deviceId: string, nickname: string) => Promise<boolean>;
}

/** Says which Android devices connected, became ready, or left (polite live region). */
export function describeChanges(before: DeviceDto[], after: DeviceDto[]): string[] {
  const said: string[] = [];
  for (const device of after.filter((d) => isAndroid(d.kind))) {
    const old = before.find((d) => d.id === device.id);
    if (isReady(device.state) && (!old || !isReady(old.state))) said.push(`Device connected: ${device.displayName}`);
  }
  for (const device of before.filter((d) => isAndroid(d.kind))) {
    if (!after.some((d) => d.id === device.id)) said.push(`${device.displayName} disconnected`);
  }
  return said;
}

function failed(reason: unknown) {
  const error = toAppError(reason);
  notify("error", messageFor(error));
  return error;
}

export const useDevicesStore = create<DevicesState>((set, get) => {
  const applyList = (devices: DeviceDto[]) => {
    if (get().loaded) describeChanges(get().devices, devices).forEach((text) => announce(text));
    set({ devices, loaded: true, error: null });
  };

  return {
    devices: [],
    adb: null,
    loaded: false,
    error: null,

    start: () => {
      let active = true;
      const stops: Array<Promise<() => void>> = [
        subscribe<DeviceDto[]>(EVENTS.devices.changed, (devices) => active && applyList(devices)),
        subscribe<AdbStatusDto>(EVENTS.devices.adbStatus, (adb) => active && set({ adb })),
      ];
      void get().reload();
      return () => {
        active = false;
        stops.forEach((stop) => void stop.then((fn) => fn()));
      };
    },

    reload: async () => {
      try {
        const [devices, adb] = await Promise.all([deviceService.list(), deviceService.adbStatus()]);
        set({ adb });
        applyList(devices);
      } catch (reason) {
        set({ error: toAppError(reason), loaded: true });
      }
    },

    installAdb: async () => {
      try {
        set({ adb: await deviceService.installAdb() });
        notify("success", "The Android connection is ready.");
      } catch (reason) {
        failed(reason);
        set({ adb: await deviceService.adbStatus().catch(() => get().adb) });
      }
    },

    chooseAdb: async () => {
      const picked = await open({ title: "Choose adb.exe", multiple: false, filters: [{ name: "adb", extensions: ["exe"] }] });
      if (typeof picked !== "string") return;
      try {
        set({ adb: await deviceService.setAdbPath(picked) });
        notify("success", "CopyHare now uses the adb.exe you chose.");
      } catch (reason) {
        failed(reason);
      }
    },

    restartAdb: async () => {
      const ok = await confirm({
        title: "Restart ADB?",
        message: "Programs such as Android Studio lose their device connection for a moment and reconnect by themselves.",
        confirmLabel: "Restart ADB",
      });
      if (!ok) return;
      try {
        set({ adb: await deviceService.restartAdb() });
        notify("success", "ADB restarted.");
      } catch (reason) {
        failed(reason);
      }
    },

    rename: async (deviceId, nickname) => {
      try {
        const renamed = await deviceService.rename(deviceId, nickname);
        set({ devices: get().devices.map((d) => (d.id === renamed.id ? renamed : d)) });
        notify("success", nickname.trim() ? `Renamed to ${renamed.displayName}.` : "Nickname cleared.");
        return true;
      } catch (reason) {
        failed(reason);
        return false;
      }
    },
  };
});
