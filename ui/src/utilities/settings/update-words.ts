import type { TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";

const DAY = 24 * 60 * 60 * 1000;
const midnight = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** When CopyHare last looked for a new version, such as "checked today". */
export function lookedWords(lastLookAt: string | undefined, now = new Date()): string {
  if (!lastLookAt) return "Not checked for updates yet";
  const days = Math.round((midnight(now) - midnight(new Date(lastLookAt))) / DAY);
  return `Up to date, checked ${days <= 0 ? "today" : days === 1 ? "yesterday" : `${days} days ago`}`;
}

/** Copies an update would cut short; the core refuses them too. */
export const isInTheWay = (status: TransferStatus) => ["queued", "preparing", "running", "verifying", "waitingForDevice"].includes(status);
