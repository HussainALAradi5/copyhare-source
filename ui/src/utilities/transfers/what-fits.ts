import type { FitItemDto, WhatFitsDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";

export interface FitChoice {
  /** What the ticked items and the small ones beyond the list need. */
  bytes: number;
  count: number;
  fits: boolean;
  leftOut: FitItemDto[];
}

/** The items the core proposes. */
export const proposal = (fit: WhatFitsDto): ReadonlySet<string> => new Set(fit.items.filter((item) => item.fits).map((item) => item.path));

export function sumUp(fit: WhatFitsDto, chosen: ReadonlySet<string>): FitChoice {
  let bytes = fit.otherBytes;
  let count = 0;
  const leftOut: FitItemDto[] = [];
  for (const item of fit.items) {
    if (chosen.has(item.path)) {
      bytes += item.bytes;
      count += 1;
    } else leftOut.push(item);
  }
  return { bytes, count, fits: bytes <= fit.roomBytes, leftOut };
}

/** The folder every item is in, with its slash; empty when they differ. */
export function sharedFolder(items: FitItemDto[]): string {
  const first = items[0]?.path ?? "";
  const folder = first.slice(0, first.lastIndexOf("/") + 1);
  return items.every((item) => item.path.startsWith(folder)) ? folder : "";
}

/** `a, b, c and 4 more`. */
export function nameList(names: string[], shown = 3): string {
  const rest = names.length - shown;
  return rest > 0 ? `${names.slice(0, shown).join(", ")} and ${rest.toLocaleString("en")} more` : names.join(", ");
}

/** The drive or storage a folder is on: where "What takes up space" starts. */
export function storageRootOf(location: LocationDto): LocationDto {
  const root = location.kind === "device" ? /^\/(storage\/emulated\/\d+|storage\/[^/]+|[^/]+)/.exec(location.path) : /^[a-z]:/i.exec(location.path);
  return { ...location, path: root ? (location.kind === "device" ? root[0] : `${root[0]}\\`) : location.path };
}
