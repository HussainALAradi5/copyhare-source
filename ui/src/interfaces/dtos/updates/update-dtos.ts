/** A newer version the user can install (copyhare-docs: core/services/common/updates.md). */
export interface UpdateDto {
  version: string;
  /** What is new, as plain text; may be empty. */
  notes: string;
}

export interface UpdateStateDto {
  lastLookAt?: string;
  ready?: UpdateDto;
  /** Installed by itself, until the user closes the line about it. */
  installed?: UpdateDto;
}

export interface UpdateProgressDto {
  receivedBytes: number;
  totalBytes?: number;
}

export type AppDocument = "terms" | "notices";
