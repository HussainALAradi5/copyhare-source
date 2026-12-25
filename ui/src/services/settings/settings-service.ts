import { COMMANDS } from "../../config/commands";
import type { AppFolder, Settings, SettingsDto } from "../../interfaces/dtos/settings/settings-dto";
import { call } from "../common/command-client";

const S = COMMANDS.settings;

export const settingsService = {
  load: () => call<SettingsDto>(S.get),
  update: <K extends keyof Settings>(key: K, value: Settings[K]) => call<SettingsDto>(S.update, { key, value: String(value) }),
  reset: () => call<SettingsDto>(S.reset),
  openFolder: (folder: AppFolder) => call<void>(S.openFolder, { folder }),
};
