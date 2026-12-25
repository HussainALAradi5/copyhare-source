import { COMMANDS } from "../../config/commands";
import type { AdbStatusDto } from "../../interfaces/dtos/devices/adb-status-dto";
import type { DeviceDetailsDto, DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { call } from "../common/command-client";

const C = COMMANDS.devices;

export const deviceService = {
  list: () => call<DeviceDto[]>(C.list),
  details: (deviceId: string) => call<DeviceDetailsDto>(C.details, { deviceId }),
  rename: (deviceId: string, nickname?: string) => call<DeviceDto>(C.rename, { deviceId, nickname }),
  installAdb: () => call<AdbStatusDto>(C.installAdb),
  adbStatus: () => call<AdbStatusDto>(C.adbStatus),
  setAdbPath: (path: string) => call<AdbStatusDto>(C.setAdbPath, { path }),
  restartAdb: () => call<AdbStatusDto>(C.restartAdb),
};
