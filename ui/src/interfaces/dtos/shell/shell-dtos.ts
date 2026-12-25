import type { TransferMode } from "../../enums/transfers/transfer-enums";
import type { LocationDto } from "../browse/location-dto";
import type { TransferJobDto, TransferPlanDto } from "../transfers/transfer-dtos";

/** What shell commands take and return (copyhare-docs: core/services/shell/shell.md#dtos). */
export interface ExplorerPasteDto {
  state: "notAsked" | "on" | "off";
  /** Why it is off although the user turned it on. */
  errorCode?: string;
}

export type DriveMedia = "ssd" | "hdd" | "usbStick" | "sdCard" | "unknown";

export interface PasteDto {
  id: string;
  state: "planning" | "needsChoice" | "started" | "failed";
  mode: TransferMode;
  sources: LocationDto[];
  destination: LocationDto;
  deviceName: string;
  /** What the target drive is, when no Android device takes part. */
  driveMedia?: DriveMedia;
  plan?: TransferPlanDto;
  job?: TransferJobDto;
  errorCode?: string;
}

/** Files from Explorer's menu, waiting for a destination. */
export interface OpenRequestDto {
  mode: TransferMode;
  sources: LocationDto[];
  /** How many selected items are gone. */
  missing: number;
  /** Known when a paste did not fit. */
  destination?: LocationDto;
}
