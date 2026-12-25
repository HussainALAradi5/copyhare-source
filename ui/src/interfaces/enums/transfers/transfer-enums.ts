/** Transfer enums, the same words the core sends (copyhare-docs: core/enums/transfers/). */
export type TransferDirection = "pcToDevice" | "deviceToPc" | "driveToDrive";
export type TransferMode = "copy" | "move";
export type TransferStatus =
  | "queued"
  | "preparing"
  | "running"
  | "paused"
  | "waitingForDevice"
  | "verifying"
  | "completed"
  | "completedWithIssues"
  | "failed"
  | "cancelled";
export type ConflictPolicy = "resume" | "replace" | "keepBoth" | "overwrite" | "skip";
export type VerifyMode = "size" | "hash";
export type Bottleneck = "none" | "pcReads" | "link" | "deviceStorage" | "pcWrites";
export type FileIssueKind =
  | "locked"
  | "changed"
  | "accessDenied"
  | "tooLarge"
  | "skippedLink"
  | "skippedHidden"
  | "renamed"
  | "mismatch"
  | "originalChanged"
  | "originalNotRemoved";
export type ContentHint = "games" | "roms" | "mods" | "photos" | "videos" | "music" | "documents" | "other";

const FINAL: readonly TransferStatus[] = ["completed", "completedWithIssues", "failed", "cancelled"];

/** Not finished yet. */
export const isActive = (status: TransferStatus) => !FINAL.includes(status);
/** Sending, preparing, or checking right now. */
export const isWorking = (status: TransferStatus) => status === "preparing" || status === "running" || status === "verifying";
/** Can be paused by the user. */
export const canPause = (status: TransferStatus) => status === "queued" || status === "preparing" || status === "running" || status === "waitingForDevice";
/** Can be resumed by the user. */
export const canResume = (status: TransferStatus) => status === "paused" || status === "failed";
