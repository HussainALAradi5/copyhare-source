import { useCallback, useEffect, useState } from "react";
import type { BookmarkDto, FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import { toAppError } from "../../services/common/app-error";
import { bookmarkService, browseService } from "../../services/browse/browse-service";
import { deleteEntries } from "../../services/browse/delete-entries";
import { messageFor, notify } from "../../services/feedback";
import { shellService } from "../../services/shell/shell-service";
import { announce } from "../../stores/common/announcer-store";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { sameLocation } from "../../interfaces/dtos/browse/location-dto";
import { rootOf } from "../../utilities/browse/pane-logic";
import type { FilePaneState } from "./use-file-pane";

/** Bookmarks and the file actions both panes share. */
export function useBrowser() {
  const [bookmarks, setBookmarks] = useState<BookmarkDto[]>([]);
  const [naming, setNaming] = useState<{ pane: FilePaneState } | null>(null);

  const loadBookmarks = useCallback(async () => {
    try {
      setBookmarks(await bookmarkService.list());
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  }, []);
  useEffect(() => {
    let live = true;
    bookmarkService
      .list()
      .then((found) => live && setBookmarks(found))
      .catch((reason: unknown) => notify("error", messageFor(toAppError(reason))));
    // A device leaving or coming back changes which bookmarks can open.
    const unsubscribe = useDevicesStore.subscribe((state, before) => {
      if (state.devices === before.devices) return;
      bookmarkService
        .list()
        .then((found) => live && setBookmarks(found))
        .catch(() => undefined);
    });
    return () => {
      live = false;
      unsubscribe();
    };
  }, []);

  const createFolder = async (pane: FilePaneState, name: string): Promise<string | null> => {
    if (!pane.location) return null;
    try {
      const made = await browseService.createFolder(pane.location, name);
      await pane.refresh();
      pane.setSelection({ paths: [made.path], anchor: -1 });
      announce(`Folder created: ${made.name}`);
      return null;
    } catch (reason) {
      return messageFor(toAppError(reason));
    }
  };

  const rename = async (pane: FilePaneState, entry: FileEntryDto, name: string): Promise<string | null> => {
    if (!pane.location) return null;
    try {
      const renamed = await browseService.rename({ ...pane.location, path: entry.path }, name);
      await pane.refresh();
      pane.setSelection({ paths: [renamed.path], anchor: -1 });
      announce(`Renamed to ${renamed.name}`);
      return null;
    } catch (reason) {
      return messageFor(toAppError(reason));
    }
  };

  const remove = async (pane: FilePaneState, entries: FileEntryDto[]) => {
    if (!pane.location || entries.length === 0) return;
    const locations = entries.map((e) => ({ ...pane.location!, path: e.path }));
    const what = entries.length === 1 ? `"${entries[0]!.name}"` : `${entries.length} items`;
    await deleteEntries(locations, what, { deviceName: pane.deviceName, onDeleted: pane.refresh });
  };

  const copyToClipboard = async (pane: FilePaneState, entries: FileEntryDto[]) => {
    if (!pane.location) return;
    const { kind, deviceId } = pane.location;
    try {
      await shellService.copyToClipboard(entries.map((entry) => ({ kind, deviceId, path: entry.path })));
      notify("success", `${entries.length === 1 ? entries[0]!.name : `${entries.length} items`} copied. Paste into ${kind === "device" ? "a folder on this PC" : "any folder"}.`);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  /** Files copied or cut in Explorer go into this pane's folder; the copy window shows the rest. */
  const paste = async (pane: FilePaneState) => {
    if (!pane.location) return;
    try {
      await shellService.pasteFromClipboard(pane.location);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  const bookmark = async (pane: FilePaneState) => {
    if (!pane.location) return;
    try {
      // At a storage root the folder name says little ("sdcard"), so use the root's own name.
      const root = rootOf(pane.location, pane.roots);
      const atRoot = root && sameLocation(root.location, pane.location);
      const saved = await bookmarkService.add(pane.location, atRoot ? root.label : undefined);
      const existed = bookmarks.some((b) => b.id === saved.id);
      await loadBookmarks();
      notify("info", existed ? `Already saved as "${saved.label}".` : `Saved "${saved.label}" to bookmarks.`);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  const renameBookmark = async (item: BookmarkDto, label: string): Promise<string | null> => {
    try {
      await bookmarkService.rename(item.id, label);
      await loadBookmarks();
      return null;
    } catch (reason) {
      return messageFor(toAppError(reason));
    }
  };

  const removeBookmark = async (item: BookmarkDto) => {
    try {
      await bookmarkService.remove(item.id);
      await loadBookmarks();
      announce(`Bookmark removed: ${item.label}`);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  const moveBookmark = async (item: BookmarkDto, by: -1 | 1) => {
    const ids = bookmarks.map((b) => b.id);
    const from = ids.indexOf(item.id);
    const to = from + by;
    if (from < 0 || to < 0 || to >= ids.length) return;
    [ids[from], ids[to]] = [ids[to]!, ids[from]!];
    try {
      setBookmarks(await bookmarkService.reorder(ids));
      announce(`${item.label} moved to position ${to + 1}`);
    } catch (reason) {
      notify("error", messageFor(toAppError(reason)));
    }
  };

  return {
    bookmarks,
    naming,
    setNaming,
    createFolder,
    rename,
    remove,
    copyToClipboard,
    paste,
    bookmark,
    renameBookmark,
    removeBookmark,
    moveBookmark,
  };
}
