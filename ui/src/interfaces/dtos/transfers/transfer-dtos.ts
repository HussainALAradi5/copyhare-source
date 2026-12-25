import type { LocationDto } from "../browse/location-dto";
import type {
  Bottleneck,
  ConflictPolicy,
  ContentHint,
  FileIssueKind,
  TransferDirection,
  TransferMode,
  TransferStatus,
  VerifyMode,
} from "../../enums/transfers/transfer-enums";

/** What transfer commands take and return (copyhare-docs: core/services/transfers/transfers.md#dtos). */
export interface NewTransferDto {
  sources: LocationDto[];
  destination: LocationDto;
  mode?: TransferMode;
  policy?: ConflictPolicy;
  verifyMode?: VerifyMode;
  lanes?: number;
  exclude?: string[];
  skipTooLarge?: boolean;
  presetId?: string;
}

export interface FileIssueDto {
  path: string;
  kind: FileIssueKind;
  code?: string;
  newName?: string;
}

/** A folder or file the user can leave out when space is short. */
export interface FitItemDto {
  path: string;
  /** What it needs on the target. */
  bytes: number;
  files: number;
  isFolder: boolean;
  /** False when the target's format takes none of its files. */
  canStore: boolean;
  /** Part of the proposal. */
  fits: boolean;
}

export interface WhatFitsDto {
  roomBytes: number;
  /** Biggest first. */
  items: FitItemDto[];
  /** Smaller items that are always copied. */
  otherItems: number;
  otherBytes: number;
}

export interface TransferPlanDto {
  planId: string;
  direction: TransferDirection;
  mode: TransferMode;
  policy: ConflictPolicy;
  targetRoot: string;
  scannedFiles: number;
  scannedBytes: number;
  alreadyThereFiles: number;
  alreadyThereBytes: number;
  totalFiles: number;
  totalBytes: number;
  folders: number;
  destinationExists: boolean;
  /** Replace removes the old folder first. False on a USB stick, which has no Recycle Bin: there it replaces file by file. */
  replaceRemoves: boolean;
  freeBytes?: number;
  shortfallBytes: number;
  tooLargeFiles: string[];
  skipped: FileIssueDto[];
  /** How many names change because Windows does not allow them. */
  renamedCount: number;
  targetBytes?: number;
  /** Only when space is short. */
  whatFits?: WhatFitsDto;
  lanes: number;
  /** Expected time, from earlier copies to or from the same device or drive. */
  estimatedSeconds?: number;
}

export interface TransferJobDto {
  id: string;
  code: string;
  direction: TransferDirection;
  mode: TransferMode;
  sources: LocationDto[];
  destination: LocationDto;
  policy: ConflictPolicy;
  verifyMode: VerifyMode;
  status: TransferStatus;
  /** Pause was pressed and the current files are ending. */
  pausing?: boolean;
  /** Gets most of the speed of its device. */
  goesFirst: boolean;
  /** Bytes per second; 0 for no limit. */
  speedLimit: number;
  errorCode?: string;
  totalBytes: number;
  totalFiles: number;
  sentBytes: number;
  sentFiles: number;
  alreadyThereFiles: number;
  skippedFiles: number;
  failedFiles: number;
  removedOriginals: number;
  keptOriginals: number;
  createdAt: string;
  startedAt?: string;
  finishedAt?: string;
  presetId?: string;
  deviceName?: string;
  /** What the user chose not to copy. */
  leftOut: string[];
}

export interface LaneProgressDto {
  index: number;
  sentBytes: number;
  bytes: number;
  sentFiles: number;
  files: number;
  state: "waiting" | "sending" | "checking" | "done" | "stopped";
}

export interface TransferProgressDto {
  id: string;
  status: TransferStatus;
  mode: TransferMode;
  scannedFiles: number;
  /** Already there plus sent. */
  sentBytes: number;
  totalBytes: number;
  sentFiles: number;
  totalFiles: number;
  alreadyThereFiles: number;
  alreadyThereBytes: number;
  currentSpeed: number;
  averageSpeed: number;
  filesPerSecond: number;
  /** Seconds left. */
  eta?: number;
  currentItem?: string;
  removedOriginals: number;
  keptOriginals: number;
  pausing?: boolean;
  /** The device is in photo mode, so Explorer does not show it. */
  photoMode?: boolean;
  /** While pausing, the seconds the big files on their way still need. */
  pauseSeconds?: number;
  /** The newest point of the speed graph. */
  sample?: SpeedSampleDto;
  errorCode?: string;
  bottleneck: Bottleneck;
  lanes: LaneProgressDto[];
}

/** One point of the speed graph. */
export interface SpeedSampleDto {
  /** Seconds of the time spent sending. */
  second: number;
  bytesPerSecond: number;
  /** 0 and "none" in reports from before history. */
  filesPerSecond?: number;
  bottleneck?: Bottleneck;
}

/** Milliseconds each side was the limit. */
export interface LimitTimesDto {
  link: number;
  deviceStorage: number;
  pcReads: number;
  pcWrites: number;
}

export interface TransferStatusEventDto {
  id: string;
  status: TransferStatus;
  mode: TransferMode;
  errorCode?: string;
}

export interface TransferReportDto {
  jobId: string;
  status: TransferStatus;
  errorCode?: string;
  mode: TransferMode;
  sentFiles: number;
  sentBytes: number;
  alreadyThereFiles: number;
  alreadyThereBytes: number;
  skippedFiles: number;
  failedFiles: number;
  removedOriginals: number;
  keptOriginals: number;
  removedFolders: number;
  durationMs: number;
  averageSpeed: number;
  peakSpeed: number;
  filesPerSecond: number;
  bottleneck: Bottleneck;
  limits?: LimitTimesDto;
  linkSpeed?: string;
  lanes: number;
  resumes: number;
  verifyMode: VerifyMode;
  issues: FileIssueDto[];
  moreIssues: number;
  speedSamples: SpeedSampleDto[];
}

export interface TransferDetailDto {
  job: TransferJobDto;
  progress?: TransferProgressDto;
  /** The speed graph so far, while it has not ended. */
  samples?: SpeedSampleDto[];
  report?: TransferReportDto;
}

export interface PlanAndStartDto {
  started: boolean;
  plan: TransferPlanDto;
  job?: TransferJobDto;
}

export interface LibraryPresetDto {
  id: string;
  deviceId: string;
  label: string;
  destinationPath: string;
  contentHint: ContentHint;
  policy?: ConflictPolicy;
  lastUsedAt?: string;
  useCount: number;
}

export interface SavePresetDto {
  id?: string;
  deviceId: string;
  label: string;
  destinationPath: string;
  contentHint: ContentHint;
  policy?: ConflictPolicy;
}
