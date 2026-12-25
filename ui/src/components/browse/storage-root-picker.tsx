import clsx from "clsx";
import type { BrowseRootDto } from "../../interfaces/dtos/browse/browse-dtos";
import { sameLocation } from "../../interfaces/dtos/browse/location-dto";
import { formatBytes } from "../../utilities/common/format-bytes";
import { AppIcon } from "../common/icon/app-icon";

export interface StorageRootPickerProps {
  roots: BrowseRootDto[];
  selected?: BrowseRootDto;
  onSelect: (root: BrowseRootDto) => void;
}

/** Internal storage and SD cards, or PC folders and drives; drives show free space in text and a bar. */
export function StorageRootPicker({ roots, selected, onSelect }: StorageRootPickerProps) {
  return (
    <div role="toolbar" aria-label="Storage" className="flex flex-wrap gap-1.5">
      {roots.map((root) => {
        const active = selected !== undefined && sameLocation(selected.location, root.location);
        const used = root.totalBytes > 0 ? (root.totalBytes - root.freeBytes) / root.totalBytes : 0;
        const icon = root.location.kind === "pc" ? "folder" : root.isRemovable ? "sdCard" : root.location.kind === "drive" ? "drive" : "phone";
        return (
          <button
            key={`${root.location.deviceId ?? "pc"}:${root.location.path}`}
            type="button"
            aria-pressed={active}
            title={root.totalBytes > 0 ? `${formatBytes(root.freeBytes)} free of ${formatBytes(root.totalBytes)}` : root.location.path}
            onClick={() => onSelect(root)}
            className={clsx(
              "flex items-center gap-2 rounded-full border px-2.5 py-1 text-left text-[12px]",
              active ? "border-[var(--hd-copy-tint,var(--hd-brand-fill))] bg-surface text-text" : "border-line text-muted hover:text-text",
            )}
          >
            <span className="flex items-center gap-1.5 font-medium">
              <AppIcon name={icon} size={14} />
              {root.label}
              {root.location.kind === "drive" && <span className="text-muted">{root.location.path.replace(/\\$/, "")}</span>}
            </span>
            {root.totalBytes > 0 && (
              <span className="flex items-center gap-1.5 text-[11px] text-muted">
                <span className="h-1 w-12 overflow-hidden rounded-full bg-line" aria-hidden>
                  <span className="block h-full rounded-full bg-[var(--hd-copy-tint,var(--hd-brand-fill))]" style={{ width: `${used * 100}%` }} />
                </span>
                {formatBytes(root.freeBytes)} free
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
