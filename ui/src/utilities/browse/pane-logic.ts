import type { BrowseRootDto, FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";

/** Characters Windows forbids; device names holding them are renamed when copied to the PC. */
const WINDOWS_FORBIDDEN = /[\\:*?"<>|]/;

export function hasWindowsForbiddenName(entries: FileEntryDto[]): boolean {
  return entries.some((entry) => WINDOWS_FORBIDDEN.test(entry.name));
}

export interface Selection {
  /** Selected paths. */
  paths: string[];
  /** Where Shift ranges start. */
  anchor: number;
}

export const EMPTY_SELECTION: Selection = { paths: [], anchor: -1 };

/** A click or a key move: plain picks one, Ctrl toggles, Shift selects the range from the anchor. */
export function selectAt(
  entries: FileEntryDto[],
  selection: Selection,
  index: number,
  mode: { shift?: boolean; ctrl?: boolean } = {},
): Selection {
  const entry = entries[index];
  if (!entry) return selection;
  if (mode.shift && selection.anchor >= 0) {
    const [from, to] = [Math.min(selection.anchor, index), Math.max(selection.anchor, index)];
    return { paths: entries.slice(from, to + 1).map((e) => e.path), anchor: selection.anchor };
  }
  if (mode.ctrl) {
    const has = selection.paths.includes(entry.path);
    return {
      paths: has ? selection.paths.filter((p) => p !== entry.path) : [...selection.paths, entry.path],
      anchor: index,
    };
  }
  return { paths: [entry.path], anchor: index };
}

/** The next entry whose name starts with what the user typed, from just after `from`, wrapping. */
export function findByPrefix(entries: FileEntryDto[], prefix: string, from: number): number {
  const wanted = prefix.toLowerCase();
  for (let step = 1; step <= entries.length; step += 1) {
    const index = (from + step) % entries.length;
    if (entries[index]?.name.toLowerCase().startsWith(wanted)) return index;
  }
  return -1;
}

export interface PathPart {
  label: string;
  location: LocationDto;
}

/** Breadcrumb parts from the storage root that holds `location` down to the folder itself. */
export function pathParts(location: LocationDto, root: BrowseRootDto | undefined): PathPart[] {
  const separator = location.kind === "device" ? "/" : "\\";
  const rootPath = root?.location.path ?? "";
  const inside =
    rootPath && location.path.toLowerCase().startsWith(rootPath.toLowerCase())
      ? location.path.slice(rootPath.length)
      : location.path;
  const parts: PathPart[] = [];
  let current = rootPath.replace(/[\\/]+$/, "");
  if (root) parts.push({ label: root.label, location: { ...location, path: root.location.path } });
  for (const name of inside.split(/[\\/]/).filter(Boolean)) {
    current = current ? `${current}${separator}${name}` : name;
    parts.push({ label: name, location: { ...location, path: current.includes(separator) ? current : `${current}${separator}` } });
  }
  return parts;
}

/** The storage root holding `location`, the longest match first. */
export function rootOf(location: LocationDto, roots: BrowseRootDto[]): BrowseRootDto | undefined {
  const path = location.path.toLowerCase().replace(/[\\/]+$/, "");
  return roots
    .filter((root) => root.location.kind === location.kind && root.location.deviceId === location.deviceId)
    .filter((root) => {
      const base = root.location.path.toLowerCase().replace(/[\\/]+$/, "");
      return path === base || path.startsWith(`${base}/`) || path.startsWith(`${base}\\`);
    })
    .sort((a, b) => b.location.path.length - a.location.path.length)[0];
}

/** Rows to draw for a scrolled list of fixed-height rows, with a few extra on each side. */
export function visibleRange(scrollTop: number, viewport: number, rowHeight: number, count: number, overscan = 8) {
  const first = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  const last = Math.min(count, Math.ceil((scrollTop + viewport) / rowHeight) + overscan);
  return { first, last };
}

/** A short date and time in the user's locale, such as `14/03/2026, 21:04`. */
export function formatModified(iso?: string): string {
  if (!iso) return "";
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? ""
    : date.toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });
}
