import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { BrowseRootDto, FolderListingDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import { isReady } from "../../interfaces/enums/devices/device-state";
import { toAppError, type AppError } from "../../services/common/app-error";
import { browseService } from "../../services/browse/browse-service";
import { announce } from "../../stores/common/announcer-store";
import { useDevicesStore } from "../../stores/devices/devices-store";
import { EMPTY_SELECTION, rootOf, type Selection } from "../../utilities/browse/pane-logic";

/** Skeleton rows wait this long, so quick listings never flash. */
const SKELETON_DELAY_MS = 150;

/** What a pane shows: the PC, or one device or drive by id. */
export type PaneSource = { kind: "pc" } | { kind: "device"; deviceId: string };

export interface FilePaneState {
  source: PaneSource;
  roots: BrowseRootDto[];
  location: LocationDto | null;
  listing: FolderListingDto | null;
  selection: Selection;
  focus: number;
  loading: boolean;
  showSkeleton: boolean;
  error: AppError | null;
  /** The pane's device is gone or not ready; it reloads by itself when it is back. */
  disconnected: boolean;
  deviceName?: string;
  /** Switches what the pane shows; `at` opens that folder instead of the first root. */
  setSource: (source: PaneSource, at?: LocationDto) => void;
  open: (location: LocationDto) => void;
  up: () => void;
  refresh: () => Promise<void>;
  /** Lists the same folder again with or without hidden items. */
  setShowHidden: (show: boolean) => void;
  setSelection: (selection: Selection) => void;
  setFocus: (index: number) => void;
}

function parentPath(location: LocationDto): string | null {
  const separator = location.kind === "device" ? "/" : "\\";
  const trimmed = location.path.replace(/[\\/]+$/, "");
  const at = trimmed.lastIndexOf(separator);
  if (at <= 0) return null;
  const parent = trimmed.slice(0, at);
  return parent.endsWith(":") ? `${parent}\\` : parent;
}

export function useFilePane(initial: PaneSource, initialShowHidden: boolean, label: string): FilePaneState {
  const hidden = useRef(initialShowHidden);
  const [source, setSourceState] = useState<PaneSource>(initial);
  const [roots, setRoots] = useState<BrowseRootDto[]>([]);
  const [location, setLocation] = useState<LocationDto | null>(null);
  const [listing, setListing] = useState<FolderListingDto | null>(null);
  const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION);
  const [focus, setFocus] = useState(0);
  const [loading, setLoading] = useState(false);
  const [showSkeleton, setShowSkeleton] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const request = useRef(0);

  const device = useDevicesStore((s) =>
    source.kind === "device" ? s.devices.find((d) => d.id === source.deviceId) : undefined,
  );
  const deviceReady = source.kind === "pc" || (device !== undefined && isReady(device.state));
  const disconnected = source.kind === "device" && !deviceReady;

  const load = useCallback(
    async (target: LocationDto): Promise<void> => {
      const id = ++request.current;
      setLoading(true);
      setError(null);
      const timer = window.setTimeout(() => {
        if (request.current === id) setShowSkeleton(true);
      }, SKELETON_DELAY_MS);
      let next: LocationDto | null = target;
      let gone: AppError | null = null;
      try {
        // A folder that went away: go up to the nearest one that still exists.
        while (next) {
          try {
            const result = await browseService.listFolder(next, hidden.current);
            if (request.current !== id) return;
            setListing(result);
            setLocation(result.location);
            setError(gone);
            announce(`${label}: ${result.location.path}, ${result.entries.length} items`);
            return;
          } catch (reason) {
            if (request.current !== id) return;
            const failure = toAppError(reason);
            const parent: string | null = failure.code === "FOLDER_NOT_FOUND" ? parentPath(next) : null;
            if (!parent) {
              setError(failure);
              return;
            }
            gone = failure;
            next = { ...next, path: parent };
          }
        }
      } finally {
        window.clearTimeout(timer);
        if (request.current === id) {
          setLoading(false);
          setShowSkeleton(false);
        }
      }
    },
    [label],
  );

  const open = useCallback(
    (target: LocationDto) => {
      setSelection(EMPTY_SELECTION);
      setFocus(0);
      void load(target);
    },
    [load],
  );

  // Roots, and the first folder, whenever the source changes or its device comes back.
  useEffect(() => {
    if (!deviceReady) return;
    let live = true;
    void browseService
      .storageRoots(source.kind === "device" ? source.deviceId : undefined)
      .then((found) => {
        if (!live) return;
        setRoots(found);
        const keep = location && rootOf(location, found);
        const first = keep ? location : found[0]?.location;
        if (first) open(first);
      })
      .catch((reason: unknown) => live && setError(toAppError(reason)));
    return () => {
      live = false;
    };
    // `location` is read only to keep the same folder after a reconnect.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, deviceReady, open]);

  const setSource = useCallback((next: PaneSource, at?: LocationDto) => {
    setSourceState(next);
    setLocation(at ?? null);
    setListing(null);
    setRoots([]);
    setSelection(EMPTY_SELECTION);
  }, []);

  const up = useCallback(() => {
    if (listing?.parent) open(listing.parent);
  }, [listing, open]);

  // Refresh lists the folder again and reads free space again (after a delete or a new folder).
  const refresh = useCallback(async () => {
    if (!location) return;
    const deviceId = source.kind === "device" ? source.deviceId : undefined;
    await Promise.all([
      load(location),
      browseService
        .storageRoots(deviceId)
        .then(setRoots)
        .catch(() => undefined),
    ]);
  }, [location, load, source]);

  const setShowHidden = useCallback(
    (show: boolean) => {
      hidden.current = show;
      if (location) void load(location);
    },
    [location, load],
  );

  return useMemo(
    () => ({
      source,
      roots,
      location,
      listing,
      selection,
      focus,
      loading,
      showSkeleton,
      error,
      disconnected,
      deviceName: device?.displayName,
      setSource,
      open,
      up,
      refresh,
      setShowHidden,
      setSelection,
      setFocus,
    }),
    [source, roots, location, listing, selection, focus, loading, showSkeleton, error, disconnected, device, setSource, open, up, refresh, setShowHidden],
  );
}
