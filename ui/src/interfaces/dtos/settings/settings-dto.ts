import type { VerifyMode } from "../../enums/transfers/transfer-enums";

/** What the core keeps (copyhare-docs: core/services/settings/settings.md). */
export interface Settings {
  /** Where a copy started in the main window shows. */
  showCopiesIn: "smallWindow" | "both" | "mainWindow";
  whenDeviceReturns: "resume" | "ask";
  keepAwake: boolean;
  photoMode: boolean;
  /** Bytes per second; 0 for no limit. */
  speedLimit: number;
  /** 0 for always. */
  historyDays: number;
  showEmulators: boolean;
  verifyMode: VerifyMode;
  copiesAtOnce: number;
  lanes: number;
  lookForUpdates: boolean;
  installUpdates: boolean;
}

export interface SettingsDto extends Settings {
  defaults: Settings;
}

export type AppFolder = "data" | "logs";
