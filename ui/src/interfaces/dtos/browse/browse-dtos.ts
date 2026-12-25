import type { LocationDto } from "./location-dto";

export interface FileEntryDto {
  name: string;
  path: string;
  isFolder: boolean;
  /** Bytes; 0 for folders. */
  size: number;
  /** ISO time, UTC. */
  modifiedAt?: string;
  isHidden: boolean;
  isReadOnly: boolean;
}

export interface FolderListingDto {
  location: LocationDto;
  /** Missing at a storage root. */
  parent?: LocationDto;
  entries: FileEntryDto[];
  isRestricted: boolean;
}

export interface BrowseRootDto {
  location: LocationDto;
  label: string;
  /** Zero for PC folders, which share their drive's space. */
  totalBytes: number;
  freeBytes: number;
  isRemovable: boolean;
  isRestricted: boolean;
  fileSystem?: string;
}

export interface DeleteResultDto {
  deleted: number;
  failed: { path: string; code: string }[];
  errorCode?: string;
  /** The items went to the recycle bin. */
  recycled: boolean;
}

export interface FreeSpaceDto {
  totalBytes: number;
  freeBytes: number;
  fileSystem?: string;
  blockBytes: number;
}

/** What takes up the space in a folder, biggest first. */
export interface FolderSizesDto {
  entries: SizedEntryDto[];
  /** Everything smaller, in one number. */
  otherBytes: number;
  /** Some folders could not be read. */
  partial: boolean;
}

export interface SizedEntryDto {
  name: string;
  location: LocationDto;
  bytes: number;
  isFolder: boolean;
  /** False for what Windows or Android itself needs. */
  canDelete: boolean;
}

export interface BookmarkDto {
  id: string;
  location: LocationDto;
  label: string;
  order: number;
  isAvailable: boolean;
  deviceName?: string;
}
