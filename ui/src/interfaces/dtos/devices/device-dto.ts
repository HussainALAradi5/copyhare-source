import type { DeviceKind } from "../../enums/devices/device-kind";
import type { DeviceState } from "../../enums/devices/device-state";
import type { LinkSpeed } from "../../enums/devices/link-speed";

export interface StorageRootDto {
  path: string;
  label: string;
  totalBytes: number;
  freeBytes: number;
  isRemovable: boolean;
  isRestricted: boolean;
  fileSystem?: string;
}

export interface DeviceDto {
  id: string;
  serial: string;
  kind: DeviceKind;
  state: DeviceState;
  /** The error code that explains a state that is not ready. */
  problem?: string;
  model: string;
  brand: string;
  nickname?: string;
  displayName: string;
  linkSpeed: LinkSpeed;
  storageRoots: StorageRootDto[];
}

export interface DeviceDetailsDto extends DeviceDto {
  androidVersion?: string;
  linkSpeedNote?: string;
  lastDestinations: string[];
  lastSeenAt: string;
}
