import { useState } from "react";
import type { LocationDto } from "../../interfaces/dtos/browse/location-dto";
import type { PathPart } from "../../utilities/browse/pane-logic";
import { AppIcon } from "../common/icon/app-icon";

/** Parts shown before the middle collapses to "…". */
const MAX_PARTS = 4;

export interface BreadcrumbProps {
  parts: PathPart[];
  onNavigate: (location: LocationDto) => void;
  /** Ctrl+L opens the path as text. */
  editing: boolean;
  onEditDone: (path: string | null) => void;
  currentPath: string;
  /** Which pane this path belongs to. */
  pane: string;
}

/** Clickable path parts, collapsed in the middle when long; the last one is the current folder. */
export function Breadcrumb({ parts, onNavigate, editing, onEditDone, currentPath, pane }: BreadcrumbProps) {
  const [text, setText] = useState(currentPath);
  if (editing) {
    return (
      <input
        autoFocus
        aria-label={`${pane}, folder path`}
        defaultValue={currentPath}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Enter") onEditDone(text.trim() || null);
          if (event.key === "Escape") onEditDone(null);
        }}
        onBlur={() => onEditDone(null)}
        className="w-full rounded-md border border-focus bg-surface px-2 py-1 text-[13px] text-text outline-none"
      />
    );
  }
  const shown: (PathPart | null)[] =
    parts.length > MAX_PARTS ? [parts[0] ?? null, null, ...parts.slice(-(MAX_PARTS - 2))] : parts;
  return (
    <nav aria-label={`${pane}, folder path`} className="min-w-0">
      <ol className="flex min-w-0 items-center gap-0.5 text-[13px]">
        {shown.map((part, index) => {
          const last = index === shown.length - 1;
          return (
            <li key={part ? part.location.path : "gap"} className="flex min-w-0 items-center gap-0.5">
              {index > 0 && <AppIcon name="next" size={13} className="shrink-0 text-muted" />}
              {part === null ? (
                <span className="px-1 text-muted">…</span>
              ) : last ? (
                <span aria-current="page" className="truncate px-1 font-semibold text-text">
                  {part.label}
                </span>
              ) : (
                <button
                  type="button"
                  onClick={() => onNavigate(part.location)}
                  className="truncate rounded px-1 text-muted hover:bg-line/60 hover:text-text"
                >
                  {part.label}
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
