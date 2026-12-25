import { useEffect, useLayoutEffect, useRef } from "react";
import { isActive } from "../../interfaces/enums/transfers/transfer-enums";
import { announce } from "../../stores/common/announcer-store";
import { useHistoryStore } from "../../stores/history/history-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";

const TYPING_MS = 250;
const scroller = () => document.getElementById("main");

/** The history list: loaded on open, after typing, on a filter, and when a copy ends; keeps its place. */
export function useHistory() {
  const history = useHistoryStore();
  const { search, result, reload, loaded, total } = history;
  const ended = useTransfersStore((s) => Object.values(s.lastStatus).filter((event) => !isActive(event.status)).length);

  const first = useRef(true);
  useEffect(() => {
    const wait = first.current ? 0 : TYPING_MS;
    first.current = false;
    const timer = window.setTimeout(() => void reload(), wait);
    return () => window.clearTimeout(timer);
  }, [search, result, ended, reload]);

  const searched = search.trim();
  useEffect(() => {
    if (loaded && searched) announce(total === 1 ? "1 copy found" : `${total} copies found`);
  }, [loaded, searched, total]);

  useLayoutEffect(() => {
    const main = scroller();
    if (!main) return;
    main.scrollTop = useHistoryStore.getState().scrollTop;
    const keep = () => useHistoryStore.getState().setScrollTop(main.scrollTop);
    main.addEventListener("scroll", keep, { passive: true });
    return () => main.removeEventListener("scroll", keep);
  }, []);

  return history;
}
