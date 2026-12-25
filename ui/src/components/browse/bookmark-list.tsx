import clsx from "clsx";
import type { BookmarkDto } from "../../interfaces/dtos/browse/browse-dtos";
import { AppIcon } from "../common/icon/app-icon";

export interface BookmarkListProps {
  bookmarks: BookmarkDto[];
  onOpen: (bookmark: BookmarkDto) => void;
  onRename: (bookmark: BookmarkDto) => void;
  onRemove: (bookmark: BookmarkDto) => void;
  /** Moves one bookmark up (-1) or down (+1). */
  onMove: (bookmark: BookmarkDto, by: -1 | 1) => void;
}

/** Saved folders; unavailable ones are dimmed with "Device not connected"; Alt+Up and Alt+Down reorder. */
export function BookmarkList({ bookmarks, onOpen, onRename, onRemove, onMove }: BookmarkListProps) {
  if (bookmarks.length === 0) {
    return <p className="px-2 text-[12px] text-muted">Press Ctrl+D in a folder to save it here.</p>;
  }
  return (
    <ul aria-label="Bookmarks" className="flex flex-col gap-0.5">
      {bookmarks.map((bookmark) => (
        <li key={bookmark.id} className="group flex items-center gap-1">
          <button
            type="button"
            disabled={!bookmark.isAvailable}
            onClick={() => onOpen(bookmark)}
            onKeyDown={(event) => {
              if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
                event.preventDefault();
                onMove(bookmark, event.key === "ArrowUp" ? -1 : 1);
              }
              if (event.key === "F2") onRename(bookmark);
              if (event.key === "Delete") onRemove(bookmark);
            }}
            title={bookmark.location.path}
            className={clsx(
              "flex min-w-0 flex-1 items-center gap-2 rounded-md px-2 py-1.5 text-left text-[13px]",
              bookmark.isAvailable ? "text-text hover:bg-line/50" : "cursor-not-allowed text-muted opacity-60",
            )}
          >
            <AppIcon name={bookmark.location.kind === "device" ? "phone" : "bookmark"} size={14} className="shrink-0 text-muted" />
            <span className="min-w-0 flex-1">
              <span className="block truncate">{bookmark.label}</span>
              {bookmark.isAvailable
                ? bookmark.deviceName && <span className="block truncate text-[11px] text-muted">{bookmark.deviceName}</span>
                : <span className="block text-[11px]">Device not connected</span>}
            </span>
          </button>
          <button
            type="button"
            aria-label={`Rename bookmark ${bookmark.label}`}
            onClick={() => onRename(bookmark)}
            className="rounded p-1 text-muted opacity-0 hover:text-text focus:opacity-100 group-hover:opacity-100"
          >
            <AppIcon name="rename" size={13} />
          </button>
          <button
            type="button"
            aria-label={`Remove bookmark ${bookmark.label}`}
            onClick={() => onRemove(bookmark)}
            className="rounded p-1 text-muted opacity-0 hover:text-error focus:opacity-100 group-hover:opacity-100"
          >
            <AppIcon name="close" size={13} />
          </button>
        </li>
      ))}
    </ul>
  );
}
