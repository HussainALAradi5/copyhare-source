import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { TransferPlanDto, WhatFitsDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { visibleRange } from "../../utilities/browse/pane-logic";
import { formatBytes } from "../../utilities/common/format-bytes";
import { nameList, sharedFolder, sumUp } from "../../utilities/transfers/what-fits";
import { Button } from "../common/button/button";
import { AppIcon } from "../common/icon/app-icon";

export interface WhatFitsProps {
  plan: TransferPlanDto;
  fit: WhatFitsDto;
  /** Where the copies go: "on AYN Thor", "in Downloads". */
  place: string;
  chosen: ReadonlySet<string>;
  onChoose: (chosen: ReadonlySet<string>) => void;
  onShowTaken: () => void;
}

const ROW = 32;
const LIST_HEIGHT = 256;

/** What a copy that is too big consists of: tick what goes along, and the bar follows. */
export function WhatFits({ plan, fit, place, chosen, onChoose, onShowTaken }: WhatFitsProps) {
  const [scrollTop, setScrollTop] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const byKey = useRef(false);
  const choice = useMemo(() => sumUp(fit, chosen), [fit, chosen]);
  const folder = useMemo(() => sharedFolder(fit.items), [fit]);
  const free = plan.freeBytes ?? 0;
  const total = Math.max(plan.targetBytes ?? free, 1);
  const share = (bytes: number) => `${Math.min(100, (bytes / total) * 100)}%`;
  const over = choice.bytes - fit.roomBytes;
  const { first, last } = visibleRange(scrollTop, LIST_HEIGHT, ROW, fit.items.length);
  // The list is one stop for Tab; arrows move inside it, also to rows that are not drawn yet.
  useEffect(() => {
    if (!byKey.current) return;
    byKey.current = false;
    list.current?.querySelector<HTMLElement>(`[data-row="${active}"]`)?.focus({ preventScroll: true });
  }, [active, scrollTop]);
  const move = (event: KeyboardEvent) => {
    const page = Math.floor(LIST_HEIGHT / ROW) - 1;
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -Infinity, End: Infinity };
    const step = steps[event.key];
    if (step === undefined || !list.current) return;
    event.preventDefault();
    const next = Math.min(fit.items.length - 1, Math.max(0, active + step));
    const top = next * ROW;
    let scroll = list.current.scrollTop;
    if (top < scroll) scroll = top;
    else if (top + ROW > scroll + LIST_HEIGHT) scroll = top + ROW - LIST_HEIGHT;
    list.current.scrollTop = scroll;
    byKey.current = next !== active;
    setScrollTop(scroll);
    setActive(next);
  };
  const stop = active >= first && active < last ? active : first;
  const toggle = (path: string) => {
    const next = new Set(chosen);
    if (!next.delete(path)) next.add(path);
    onChoose(next);
  };

  return (
    <section aria-label="What fits" className="flex flex-col gap-3 rounded-md border border-error/40 p-3 text-[13px]">
      <div role="alert">
        <p className="flex items-center gap-2 font-medium text-error">
          <AppIcon name="warning" /> Not enough space {place}
        </p>
        <p className="mt-1 text-muted">
          {formatBytes(plan.totalBytes)} to copy, {formatBytes(free)} free: {formatBytes(plan.shortfallBytes)} more is needed. Nothing was copied yet.
        </p>
      </div>

      <div>
        <div role="img" aria-label={`${formatBytes(total - free)} used, ${formatBytes(choice.bytes)} for this copy, of ${formatBytes(total)}`} className="flex h-2.5 overflow-hidden rounded-full bg-line">
          <span className="h-full bg-muted/50" style={{ width: share(total - free) }} />
          <span className={`h-full transition-[width] duration-300 ${choice.fits ? "bg-accent" : "bg-error"}`} style={{ width: share(choice.bytes) }} />
        </div>
        <p aria-live="polite" className={`mt-1 tabular-nums ${choice.fits ? "text-muted" : "text-error"}`}>
          {choice.fits
            ? `${formatBytes(choice.bytes)} chosen · ${formatBytes(Math.max(0, free - choice.bytes))} stays free`
            : `${formatBytes(over)} too much. Untick something.`}
        </p>
      </div>

      <div
        role="group"
        aria-label="Choose what to copy"
        ref={list}
        onKeyDown={move}
        className="overflow-y-auto"
        style={{ maxHeight: LIST_HEIGHT }}
        onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
      >
        <ul className="relative" style={{ height: fit.items.length * ROW }}>
          {fit.items.slice(first, last).map((item, offset) => (
            <li key={item.path} className="absolute inset-x-0" style={{ top: (first + offset) * ROW, height: ROW }}>
              <label className={`flex h-full items-center gap-2 pr-2 ${item.canStore ? "cursor-pointer" : "opacity-60"}`} title={item.path}>
                <input
                  type="checkbox"
                  checked={chosen.has(item.path)}
                  aria-disabled={!item.canStore}
                  data-row={first + offset}
                  tabIndex={first + offset === stop ? 0 : -1}
                  onFocus={() => setActive(first + offset)}
                  onChange={() => item.canStore && toggle(item.path)}
                />
                <AppIcon name={item.isFolder ? "folder" : "file"} size={14} />
                <span className="min-w-0 flex-1 truncate">{item.path.slice(folder.length)}</span>
                <span className="tabular-nums text-muted">{item.canStore ? formatBytes(item.bytes) : "over 4 GB: cannot be stored there"}</span>
              </label>
            </li>
          ))}
        </ul>
      </div>
      {fit.otherItems > 0 && <p className="text-muted">{fit.otherItems.toLocaleString("en")} smaller items are copied too ({formatBytes(fit.otherBytes)}).</p>}

      {choice.leftOut.length > 0 && (
        <p>
          <span className="font-medium">Not copied:</span> {nameList(choice.leftOut.map((item) => item.path.slice(folder.length)))}
          {plan.policy === "replace" && <span className="block text-warning">Replace clears the old folder first, so old copies of these are gone there too.</span>}
        </p>
      )}
      <Button variant="ghost" className="self-start" onClick={onShowTaken}>
        What takes up space there?
      </Button>
    </section>
  );
}
