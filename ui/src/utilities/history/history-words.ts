import type { TransferJobDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { TransferStatus } from "../../interfaces/enums/transfers/transfer-enums";

type Ended = Pick<TransferJobDto, "status" | "skippedFiles" | "failedFiles" | "keptOriginals" | "mode">;

/** How an ended copy went, in a few words. */
export function resultWords(job: Ended): string {
  if (job.status === "cancelled") return "Cancelled";
  if (job.status === "failed") return "Stopped by an error";
  const missing = job.skippedFiles + job.failedFiles;
  if (missing > 0) return `${missing.toLocaleString("en")} ${missing === 1 ? "file" : "files"} skipped`;
  if (job.keptOriginals > 0) return `${job.keptOriginals.toLocaleString("en")} ${job.keptOriginals === 1 ? "original" : "originals"} kept`;
  return job.status === "completedWithIssues" ? "Finished, with notes" : "Finished";
}

export function resultTone(status: TransferStatus): "good" | "note" | "bad" | "off" {
  if (status === "completed") return "good";
  if (status === "completedWithIssues") return "note";
  return status === "failed" ? "bad" : "off";
}

const dayKey = (date: Date) => `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;

/** "Today", "Yesterday", "12 December", and with the year when it is another one. */
export function dayWords(at: string | undefined, now = new Date()): string {
  if (!at) return "Earlier";
  const date = new Date(at);
  if (dayKey(date) === dayKey(now)) return "Today";
  if (dayKey(date) === dayKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1))) return "Yesterday";
  return date.toLocaleDateString("en-GB", { day: "numeric", month: "long", ...(date.getFullYear() !== now.getFullYear() && { year: "numeric" }) });
}

/** Neighbours of the same day together; the list is already in order. */
export function byDay<T extends { finishedAt?: string }>(items: T[], now = new Date()): { day: string; items: T[] }[] {
  const groups: { day: string; items: T[] }[] = [];
  for (const item of items) {
    const day = dayWords(item.finishedAt, now);
    const last = groups.at(-1);
    if (last?.day === day) last.items.push(item);
    else groups.push({ day, items: [item] });
  }
  return groups;
}
