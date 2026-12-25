import clsx from "clsx";
import { useEffect, useRef, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import { Button } from "../../components/common/button/button";
import { EmptyState } from "../../components/common/feedback/empty-state";
import { ErrorState } from "../../components/common/feedback/error-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { AppIcon } from "../../components/common/icon/app-icon";
import { Slide } from "../../components/common/motion/slide";
import { HistoryRow } from "../../components/history/history-row";
import { useHistory } from "../../hooks/history/use-history";
import type { HistoryResult } from "../../interfaces/dtos/history/history-dtos";
import { messageFor } from "../../services/feedback";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { byDay } from "../../utilities/history/history-words";

const FILTERS: { value: HistoryResult; label: string }[] = [
  { value: "all", label: "All" },
  { value: "finished", label: "Finished" },
  { value: "problems", label: "With problems" },
  { value: "cancelled", label: "Cancelled" },
];

/** Arrows go from row to row. */
function moveFocus(event: KeyboardEvent<HTMLElement>) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step) return;
  const rows = [...event.currentTarget.querySelectorAll<HTMLElement>("[data-history-row]")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  event.preventDefault();
  rows[at + step]?.focus();
}

/** Every ended copy, by day, with search (copyhare-docs: ui/pages/history/history.md). */
export function HistoryPage() {
  const navigate = useNavigate();
  const { search, result, items, total, loaded, error, setSearch, setResult, reload, more, remove, clear } = useHistory();
  const openSheet = useTransfersStore((s) => s.openSheet);
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (!event.ctrlKey || event.key.toLowerCase() !== "f") return;
      event.preventDefault();
      box.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const filtered = search.trim() !== "" || result !== "all";
  const empty = loaded && !error && items.length === 0;
  const clearSearch = () => (setSearch(""), setResult("all"));
  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-5">
      <Slide className="flex flex-wrap items-end justify-between gap-4">
        <h1 className="font-display text-[34px] font-bold leading-tight">History</h1>
        {(items.length > 0 || filtered) && <Button onClick={() => void clear()}>Clear history</Button>}
      </Slide>

      <div className="flex flex-wrap items-center gap-3">
        <input
          ref={box}
          type="search"
          value={search}
          maxLength={200}
          placeholder="Search names, folders, devices"
          aria-label="Search history"
          onChange={(event) => setSearch(event.target.value)}
          onKeyDown={(event) => event.key === "Escape" && setSearch("")}
          className="sheet h-10 min-w-56 flex-1 rounded-full px-4 text-[14px]"
        />
        <div role="group" aria-label="Show" className="flex flex-wrap gap-1.5">
          {FILTERS.map(({ value, label }) => (
            <button
              key={value}
              type="button"
              aria-pressed={result === value}
              onClick={() => setResult(value)}
              className={clsx("h-10 cursor-pointer rounded-full border px-4 text-[13px] font-semibold", result === value ? "border-accent bg-accent/10 text-accent" : "border-line text-muted hover:text-text")}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {error && <ErrorState message={messageFor(error)} onRetry={() => void reload()} />}
      {!loaded && <Skeleton className="h-48 w-full rounded-lg" />}
      {empty && filtered && <EmptyState title="No copies match" text="Try another word, or show all copies." action={<Button onClick={clearSearch}>Clear search</Button>} />}
      {empty && !filtered && (
        <EmptyState
          title="Your finished copies will appear here"
          text="Each one keeps its speed graph and a report."
          action={
            <Button variant="solid" onClick={() => openSheet({ sources: [] })}>
              <AppIcon name="plus" size={16} /> New transfer
            </Button>
          }
        />
      )}

      <div className="flex flex-col gap-5" onKeyDown={moveFocus}>
        {byDay(items).map((group) => (
          <section key={group.day} aria-label={group.day} className="flex flex-col gap-2">
            <h2 className="eyebrow">{group.day}</h2>
            <ul className="sheet rounded-lg">
              {group.items.map((item) => (
                <HistoryRow key={item.id} item={item} onOpen={(it) => void navigate(`/history/${it.id}`)} onRemove={(it) => void remove(it)} />
              ))}
            </ul>
          </section>
        ))}
      </div>
      {items.length > 0 && (
        <div className="flex items-center justify-center gap-4 text-[13px] text-muted">
          <span className="tabular-nums">
            {items.length < total ? `${items.length} of ${total}` : total} {total === 1 ? "copy" : "copies"}
          </span>
          {items.length < total && <Button onClick={() => void more()}>Show more</Button>}
        </div>
      )}
    </div>
  );
}
