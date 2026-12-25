import clsx from "clsx";
import { motion, useReducedMotion } from "motion/react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Link } from "react-router";
import { MOTION } from "../../constants/ui/motion";
import type { FilePaneState, PaneSource } from "../../hooks/browse/use-file-pane";
import type { FileEntryDto } from "../../interfaces/dtos/browse/browse-dtos";
import type { DeviceDto } from "../../interfaces/dtos/devices/device-dto";
import { messageFor } from "../../services/feedback";
import { deviceColor, tintStyle } from "../../utilities/devices/device-color";
import { formatBytes } from "../../utilities/common/format-bytes";
import {
  findByPrefix,
  hasWindowsForbiddenName,
  pathParts,
  rootOf,
  selectAt,
  visibleRange,
} from "../../utilities/browse/pane-logic";
import { Button } from "../common/button/button";
import { ErrorState } from "../common/feedback/error-state";
import { Skeleton } from "../common/feedback/skeleton";
import { AppIcon } from "../common/icon/app-icon";
import { Breadcrumb } from "./breadcrumb";
import { FileRow, ROW_HEIGHT } from "./file-row";
import { StorageRootPicker } from "./storage-root-picker";

/** Typed letters jump to a name; the buffer clears after this pause. */
const TYPE_AHEAD_MS = 700;

export interface FilePaneActions {
  onNewFolder: () => void;
  onRename: (entry: FileEntryDto, name: string) => Promise<string | null>;
  onDelete: (entries: FileEntryDto[]) => void;
  onBookmark: () => void;
  onCopy: (entries: FileEntryDto[]) => void;
  /** Ctrl+C: Explorer or another folder can paste them. */
  onCopyToClipboard: (entries: FileEntryDto[]) => void;
  /** Ctrl+V: files copied in Explorer go into this folder. */
  onPaste: () => void;
}

export interface FilePaneProps extends FilePaneActions {
  /** "Left pane" or "Right pane". */
  name: string;
  pane: FilePaneState;
  devices: DeviceDto[];
  isActive: boolean;
  onActivate: () => void;
  showHidden: boolean;
  onToggleHidden: () => void;
}

/** One side of the browser: source and storage, path, toolbar, and a virtualized grid of rows. */
export function FilePane({ name, pane, devices, isActive, onActivate, showHidden, onToggleHidden, ...actions }: FilePaneProps) {
  const reduce = useReducedMotion();
  const grid = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewport, setViewport] = useState(480);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editingPath, setEditingPath] = useState(false);
  const typed = useRef({ text: "", at: 0 });

  const entries = useMemo(() => pane.listing?.entries ?? [], [pane.listing]);
  const restricted = pane.listing?.isRestricted ?? false;
  const root = pane.location ? rootOf(pane.location, pane.roots) : undefined;
  const parts = pane.location ? pathParts(pane.location, root) : [];
  const selected = entries.filter((e) => pane.selection.paths.includes(e.path));
  const deviceId = pane.source.kind === "device" ? pane.source.deviceId : undefined;
  const device = deviceId ? devices.find((d) => d.id === deviceId) : undefined;
  const tint = device ? tintStyle(deviceColor(device.serial)) : undefined;
  const label = `${name}: ${[root?.label, ...parts.slice(1).map((p) => p.label)].filter(Boolean).join(", ")}`;

  useEffect(() => {
    const element = grid.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setViewport(element.clientHeight));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // A new folder starts at the top.
  const path = pane.location?.path;
  const [seenPath, setSeenPath] = useState(path);
  if (path !== seenPath) {
    setSeenPath(path);
    setScrollTop(0);
    setRenaming(null);
  }
  useEffect(() => {
    grid.current?.scrollTo({ top: 0 });
  }, [path]);

  const scrollIntoView = (index: number) => {
    const element = grid.current;
    if (!element) return;
    const top = index * ROW_HEIGHT;
    if (top < element.scrollTop) element.scrollTop = top;
    else if (top + ROW_HEIGHT > element.scrollTop + element.clientHeight) element.scrollTop = top + ROW_HEIGHT - element.clientHeight;
  };

  const moveTo = (index: number, shift: boolean) => {
    const clamped = Math.max(0, Math.min(entries.length - 1, index));
    pane.setFocus(clamped);
    pane.setSelection(selectAt(entries, pane.selection, clamped, { shift }));
    scrollIntoView(clamped);
  };

  const openEntry = (entry: FileEntryDto | undefined) => {
    if (entry?.isFolder && pane.location) pane.open({ ...pane.location, path: entry.path });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const ctrl = event.ctrlKey || event.metaKey;
    const page = Math.max(1, Math.floor(viewport / ROW_HEIGHT) - 1);
    const focused = entries[pane.focus];
    const handled = (() => {
      if (event.key === "ArrowDown") return moveTo(pane.focus + 1, event.shiftKey), true;
      if (event.key === "ArrowUp" && event.altKey) return pane.up(), true;
      if (event.key === "ArrowUp") return moveTo(pane.focus - 1, event.shiftKey), true;
      if (event.key === "Home") return moveTo(0, event.shiftKey), true;
      if (event.key === "End") return moveTo(entries.length - 1, event.shiftKey), true;
      if (event.key === "PageDown") return moveTo(pane.focus + page, event.shiftKey), true;
      if (event.key === "PageUp") return moveTo(pane.focus - page, event.shiftKey), true;
      if (event.key === "Enter") return openEntry(focused), true;
      if (event.key === "Backspace") return pane.up(), true;
      if (event.key === "F2" && focused && !restricted) return setRenaming(focused.path), true;
      if (event.key === "Delete" && selected.length > 0) return actions.onDelete(selected), true;
      if (event.key === "F5" && selected.length > 0) return actions.onCopy(selected), true;
      if (ctrl && !event.shiftKey && event.key.toLowerCase() === "c" && selected.length > 0) return actions.onCopyToClipboard(selected), true;
      if (ctrl && !event.shiftKey && event.key.toLowerCase() === "v") return actions.onPaste(), true;
      if (ctrl && event.key.toLowerCase() === "a") {
        pane.setSelection({ paths: entries.map((e) => e.path), anchor: 0 });
        return true;
      }
      if (ctrl && event.shiftKey && event.key.toLowerCase() === "n") return actions.onNewFolder(), true;
      if (ctrl && event.key.toLowerCase() === "d") return actions.onBookmark(), true;
      if (ctrl && event.key.toLowerCase() === "h") return onToggleHidden(), true;
      if (ctrl && event.key.toLowerCase() === "r") return void pane.refresh(), true;
      if (ctrl && event.key.toLowerCase() === "l") return setEditingPath(true), true;
      if (!ctrl && !event.altKey && event.key.length === 1 && event.key !== " ") {
        const now = Date.now();
        typed.current = {
          text: now - typed.current.at > TYPE_AHEAD_MS ? event.key : typed.current.text + event.key,
          at: now,
        };
        const found = findByPrefix(entries, typed.current.text, typed.current.text.length > 1 ? pane.focus - 1 : pane.focus);
        if (found >= 0) moveTo(found, false);
        return true;
      }
      return false;
    })();
    if (handled) event.preventDefault();
  };

  const { first, last } = visibleRange(scrollTop, viewport, ROW_HEIGHT, entries.length);
  const sourceValue = pane.source.kind === "pc" ? "pc" : pane.source.deviceId;
  const androids = devices.filter((d) => d.kind === "androidDevice" || d.kind === "emulator");

  return (
    <section
      aria-label={name}
      onMouseDown={onActivate}
      onFocus={onActivate}
      style={tint}
      className={clsx(
        "sheet relative flex min-h-0 min-w-0 flex-1 flex-col gap-3 rounded-lg p-4 transition-shadow max-[700px]:h-[460px] max-[700px]:flex-none",
        isActive ? "carbon" : "opacity-95",
      )}
    >
      <header className="flex flex-col gap-2.5">
        <div className="flex items-center gap-2">
          <label className="sr-only" htmlFor={`${name}-source`}>
            Show in {name.toLowerCase()}
          </label>
          <select
            id={`${name}-source`}
            value={sourceValue}
            onChange={(event) => {
              const value = event.target.value;
              const next: PaneSource = value === "pc" ? { kind: "pc" } : { kind: "device", deviceId: value };
              pane.setSource(next);
            }}
            className="rounded-md border border-line bg-surface px-2 py-1.5 text-[13px] font-semibold text-text"
          >
            <option value="pc">This PC</option>
            {androids.map((d) => (
              <option key={d.id} value={d.id}>
                {d.displayName}
              </option>
            ))}
            {device === undefined && pane.source.kind === "device" && <option value={pane.source.deviceId}>Disconnected device</option>}
          </select>
          <div className="min-w-0 flex-1">
            {pane.location && (
              <Breadcrumb
                pane={name}
                parts={parts}
                currentPath={pane.location.path}
                onNavigate={pane.open}
                editing={editingPath}
                onEditDone={(path) => {
                  setEditingPath(false);
                  if (path && pane.location) pane.open({ ...pane.location, path });
                  grid.current?.focus();
                }}
              />
            )}
          </div>
          {root && root.totalBytes > 0 && (
            <span className="shrink-0 text-[12px] text-muted">{formatBytes(root.freeBytes)} free</span>
          )}
        </div>
        <StorageRootPicker roots={pane.roots} selected={root} onSelect={(r) => pane.open(r.location)} />
        <div role="toolbar" aria-label={`${name} actions`} className="flex flex-wrap items-center gap-1">
          <ToolButton icon="up" label="Up one folder (Backspace)" disabled={!pane.listing?.parent} onClick={pane.up} />
          <ToolButton
            icon="paste"
            label="Copy to the other pane (F5)"
            disabled={selected.length === 0}
            onClick={() => actions.onCopy(selected)}
          />
          <ToolButton
            icon="newFolder"
            label="New folder (Ctrl+Shift+N)"
            disabled={!pane.location || restricted}
            reason={restricted ? "Android does not allow changes in this folder" : undefined}
            onClick={actions.onNewFolder}
          />
          <ToolButton
            icon="rename"
            label="Rename (F2)"
            disabled={selected.length !== 1 || restricted}
            reason={restricted ? "Android does not allow changes in this folder" : undefined}
            onClick={() => selected[0] && setRenaming(selected[0].path)}
          />
          <ToolButton
            icon="delete"
            label="Delete (Delete)"
            disabled={selected.length === 0 || restricted}
            reason={restricted ? "Android does not allow changes in this folder" : undefined}
            onClick={() => actions.onDelete(selected)}
          />
          <ToolButton icon="bookmark" label="Bookmark this folder (Ctrl+D)" disabled={!pane.location} onClick={actions.onBookmark} />
          <ToolButton
            icon={showHidden ? "hideHidden" : "showHidden"}
            label={showHidden ? "Hide hidden files (Ctrl+H)" : "Show hidden files (Ctrl+H)"}
            pressed={showHidden}
            onClick={onToggleHidden}
          />
          <ToolButton icon="retry" label="Refresh (Ctrl+R)" disabled={!pane.location} onClick={() => void pane.refresh()} />
          <span className="ml-auto text-[12px] text-muted" aria-hidden>
            {selected.length > 0 ? `${selected.length} of ${entries.length} selected` : `${entries.length} items`}
          </span>
        </div>
      </header>

      {restricted && (
        <p role="note" className="flex items-center gap-2 rounded-md bg-[color-mix(in_srgb,var(--hd-copy-yellow)_20%,transparent)] px-3 py-2 text-[13px]">
          <AppIcon name="lock" size={15} />
          Android does not allow changes in this folder.
        </p>
      )}
      {hasWindowsForbiddenName(entries) && (
        <p className="text-[12px] text-muted">Some names hold characters Windows does not allow; they are renamed when copied to the PC.</p>
      )}
      {pane.error && !pane.disconnected && (
        <ErrorState message={messageFor(pane.error)} onRetry={() => void pane.refresh()} retrying={pane.loading} />
      )}

      <div className="relative min-h-0 flex-1">
        <div
          ref={grid}
          role="grid"
          aria-label={label}
          aria-rowcount={entries.length}
          aria-multiselectable
          aria-activedescendant={entries[pane.focus] ? `${name}-row-${pane.focus}` : undefined}
          tabIndex={0}
          onKeyDown={onKeyDown}
          onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
          className="absolute inset-0 overflow-y-auto rounded-md focus-visible:-outline-offset-2"
        >
          <motion.div
            key={pane.location?.path ?? "none"}
            style={{ height: entries.length * ROW_HEIGHT }}
            className="relative"
            initial={reduce ? { opacity: 0 } : { opacity: 0, x: 12 }}
            animate={{ opacity: 1, x: 0 }}
            transition={{ duration: MOTION.duration.fast, ease: MOTION.ease.enter }}
          >
            {entries.slice(first, last).map((entry, offset) => {
              const index = first + offset;
              return (
                <FileRow
                  key={entry.path}
                  id={`${name}-row-${index}`}
                  entry={entry}
                  style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}
                  isSelected={pane.selection.paths.includes(entry.path)}
                  isFocused={isActive && pane.focus === index}
                  isRenaming={renaming === entry.path}
                  onPointer={(mode) => {
                    pane.setFocus(index);
                    pane.setSelection(selectAt(entries, pane.selection, index, mode));
                  }}
                  onOpen={() => openEntry(entry)}
                  onRename={async (newName) => {
                    const message = await actions.onRename(entry, newName);
                    if (message === null) {
                      setRenaming(null);
                      grid.current?.focus();
                    }
                    return message;
                  }}
                  onCancelRename={() => {
                    setRenaming(null);
                    grid.current?.focus();
                  }}
                />
              );
            })}
          </motion.div>
        </div>

        {pane.showSkeleton && entries.length === 0 && (
          <div className="absolute inset-0 flex flex-col gap-2 p-1" aria-hidden>
            {Array.from({ length: 8 }, (_, i) => (
              <Skeleton key={i} className="h-7" />
            ))}
          </div>
        )}
        {!pane.loading && !pane.error && pane.listing && entries.length === 0 && (
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-3 text-center">
            <AppIcon name="folderOpen" size={30} className="text-muted" />
            <p className="text-muted">This folder is empty</p>
            {!restricted && (
              <div className="pointer-events-auto">
                <Button onClick={actions.onNewFolder}>
                  <AppIcon name="newFolder" size={16} />
                  New folder
                </Button>
              </div>
            )}
          </div>
        )}
        {pane.disconnected && <Disconnected device={device} />}
      </div>
    </section>
  );
}

function Disconnected({ device }: { device: DeviceDto | undefined }) {
  const needsSetup = device && (device.state === "needsSetup" || device.state === "unauthorized");
  return (
    <div role="status" className="absolute inset-0 flex flex-col items-center justify-center gap-3 rounded-md bg-ground/85 p-6 text-center backdrop-blur-sm">
      <AppIcon name="plug" size={28} className="text-muted" />
      {needsSetup ? (
        <>
          <p>{device.displayName} is not ready yet.</p>
          <Link to={`/devices/${device.id}/setup`} className="font-semibold text-brand underline">
            Open the USB debugging guide
          </Link>
        </>
      ) : (
        <p>{device ? device.displayName : "The device"} was disconnected. Plug it back in.</p>
      )}
    </div>
  );
}

function ToolButton({
  icon,
  label,
  onClick,
  disabled = false,
  reason,
  pressed,
}: {
  icon: Parameters<typeof AppIcon>[0]["name"];
  label: string;
  onClick: () => void;
  disabled?: boolean;
  reason?: string;
  pressed?: boolean;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={pressed}
      title={disabled && reason ? `${label}: ${reason}` : label}
      disabled={disabled}
      onClick={onClick}
      className="rounded-md p-1.5 text-muted hover:bg-line/60 hover:text-text disabled:cursor-not-allowed disabled:opacity-40 aria-pressed:text-text"
    >
      <AppIcon name={icon} size={17} />
    </button>
  );
}
