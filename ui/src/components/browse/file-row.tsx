import clsx from "clsx";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import { formatBytes } from "../../utilities/common/format-bytes";
import { formatModified } from "../../utilities/browse/pane-logic";
import { AppIcon } from "../common/icon/app-icon";

export const ROW_HEIGHT = 36;

export interface FileRowProps {
  id: string;
  entry: FileEntryDto;
  isSelected: boolean;
  isFocused: boolean;
  isRenaming: boolean;
  style: CSSProperties;
  onPointer: (mode: { shift: boolean; ctrl: boolean }) => void;
  onOpen: () => void;
  /** Resolves to an error message to show under the field, or null when the rename worked. */
  onRename: (name: string) => Promise<string | null>;
  onCancelRename: () => void;
}

/** One entry: icon, name, size, date; an inline rename field; a lock with text for read-only items. */
export function FileRow({
  id,
  entry,
  isSelected,
  isFocused,
  isRenaming,
  style,
  onPointer,
  onOpen,
  onRename,
  onCancelRename,
}: FileRowProps) {
  return (
    <div
      id={id}
      role="row"
      aria-selected={isSelected}
      style={style}
      onMouseDown={(event) => onPointer({ shift: event.shiftKey, ctrl: event.ctrlKey || event.metaKey })}
      onDoubleClick={onOpen}
      className={clsx(
        "absolute inset-x-0 flex items-center gap-3 rounded-md px-3 text-[13px] select-none",
        isSelected ? "bg-[color-mix(in_srgb,var(--hd-copy-tint,var(--hd-brand-fill))_18%,transparent)]" : "hover:bg-line/50",
        isFocused && "outline outline-2 -outline-offset-2 outline-focus",
        entry.isHidden && "opacity-60",
      )}
    >
      <AppIcon
        name={entry.isFolder ? "folder" : "file"}
        size={17}
        className={entry.isFolder ? "shrink-0 text-[var(--hd-copy-tint,var(--hd-brand))]" : "shrink-0 text-muted"}
      />
      <div role="gridcell" className="min-w-0 flex-1">
        {isRenaming ? (
          <RenameField initial={entry.name} onSubmit={onRename} onCancel={onCancelRename} />
        ) : (
          <span className="block truncate" title={entry.name}>
            {entry.name}
          </span>
        )}
      </div>
      {entry.isReadOnly && (
        <span role="gridcell" className="flex shrink-0 items-center gap-1 text-[11px] text-muted">
          <AppIcon name="lock" size={13} />
          Read-only
        </span>
      )}
      <span role="gridcell" className="w-16 shrink-0 text-right tabular-nums text-muted">
        {entry.isFolder ? "" : formatBytes(entry.size)}
      </span>
      <span role="gridcell" className="hidden w-32 shrink-0 text-right tabular-nums text-[12px] text-muted lg:block">
        {formatModified(entry.modifiedAt)}
      </span>
    </div>
  );
}

function RenameField({
  initial,
  onSubmit,
  onCancel,
}: {
  initial: string;
  onSubmit: (name: string) => Promise<string | null>;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const field = input.current;
    if (!field) return;
    field.focus();
    const dot = initial.lastIndexOf(".");
    field.setSelectionRange(0, dot > 0 ? dot : initial.length);
  }, [initial]);

  const submit = async () => {
    if (busy) return;
    if (value === initial) return onCancel();
    setBusy(true);
    const message = await onSubmit(value);
    setBusy(false);
    setError(message);
  };

  return (
    <div className="relative" onMouseDown={(event) => event.stopPropagation()}>
      <input
        ref={input}
        value={value}
        aria-label="New name"
        aria-invalid={error !== null}
        aria-describedby={error ? "rename-error" : undefined}
        disabled={busy}
        onChange={(event) => setValue(event.target.value)}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === "Enter") void submit();
          if (event.key === "Escape") onCancel();
        }}
        onBlur={() => !error && onCancel()}
        className="w-full rounded border border-focus bg-surface px-1.5 py-0.5 text-[13px] text-text outline-none"
      />
      {error && (
        <p id="rename-error" role="alert" className="absolute left-0 top-full z-10 mt-1 rounded bg-error px-2 py-1 text-[12px] text-ground">
          {error}
        </p>
      )}
    </div>
  );
}
