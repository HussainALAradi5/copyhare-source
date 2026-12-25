import type { SettingsDto } from "../../interfaces/dtos/settings/settings-dto";

const HISTORY: Record<number, string> = { 0: "Always", 365: "1 year", 90: "3 months", 30: "1 month" };

/** How long history is kept, in words. */
export const historyWords = (days: number) => HISTORY[days] ?? `${days} days`;

/** Whether every setting has its default value. */
export function isStandard({ defaults, ...settings }: SettingsDto): boolean {
  return Object.entries(defaults).every(([key, value]) => settings[key as keyof typeof settings] === value);
}
