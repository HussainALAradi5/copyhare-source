import { COMMANDS } from "../../config/commands";
import type {
  BookmarkDto,
  BrowseRootDto,
  DeleteResultDto,
  FileEntryDto,
  FolderListingDto,
  FolderSizesDto,
  FreeSpaceDto,
} from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { call } from "../common/command-client";

const B = COMMANDS.browse;
const K = COMMANDS.bookmarks;

export const browseService = {
  listFolder: (location: LocationDto, showHidden: boolean) =>
    call<FolderListingDto>(B.listFolder, { location, showHidden }),
  storageRoots: (deviceId?: string) => call<BrowseRootDto[]>(B.storageRoots, { deviceId }),
  createFolder: (parent: LocationDto, name: string) => call<FileEntryDto>(B.createFolder, { parent, name }),
  rename: (location: LocationDto, newName: string) => call<FileEntryDto>(B.rename, { location, newName }),
  delete: (locations: LocationDto[], confirmed: boolean) =>
    call<DeleteResultDto>(B.delete, { locations, confirmed }),
  /** `id` is made by the caller; `stopMeasuring` ends it. */
  measure: (location: LocationDto, id: string) => call<FolderSizesDto>(B.measure, { location, id }),
  stopMeasuring: (id: string) => call<void>(B.stopMeasuring, { id }),
  freeSpace: (location: LocationDto) => call<FreeSpaceDto>(B.freeSpace, { location }),
};

export const bookmarkService = {
  list: () => call<BookmarkDto[]>(K.list),
  add: (location: LocationDto, label?: string) => call<BookmarkDto>(K.add, { location, label }),
  rename: (id: string, label: string) => call<BookmarkDto>(K.rename, { id, label }),
  reorder: (ids: string[]) => call<BookmarkDto[]>(K.reorder, { ids }),
  remove: (id: string) => call<void>(K.remove, { id }),
};
