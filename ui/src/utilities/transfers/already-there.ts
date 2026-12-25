import type { TransferPlanDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { TransferMode } from "../../interfaces/enums/transfers/transfer-enums";

/** A copy with nothing to send: the same files are all there. A move still has originals to remove. */
export function nothingToCopy(plan: TransferPlanDto | undefined, mode: TransferMode): boolean {
  return mode === "copy" && plan?.totalFiles === 0 && plan.alreadyThereFiles > 0 && plan.tooLargeFiles.length === 0 && plan.skipped.length === 0;
}

/** The button that keeps what is there; one answer counts for every file. In a move the originals go, so it must not sound as if they stay. */
export function keepWord(plan: TransferPlanDto | undefined, mode: TransferMode): string {
  if (mode === "move") return "Finish move";
  return plan && plan.alreadyThereFiles > 1 ? "Skip all" : "Skip";
}

/** What that button does, for the question about a folder that is already there. */
export function keepWords(plan: TransferPlanDto | undefined, mode: TransferMode): string {
  if (nothingToCopy(plan, mode)) return "Nothing is missing: every file is there and the same.";
  if (mode === "move") return "Copies what is missing, then removes the checked originals.";
  const left = plan?.totalFiles;
  if (!left) return `${keepWord(plan, mode)} copies only what is missing or different.`;
  return `${left.toLocaleString("en")} ${left === 1 ? "file is" : "files are"} missing or different. ${keepWord(plan, mode)} copies only ${left === 1 ? "that" : "those"}.`;
}
