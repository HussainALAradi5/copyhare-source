import { create } from "zustand";
import type { HistoryItemDto, HistoryResult } from "../../interfaces/dtos/history/history-dtos";
import { toAppError, type AppError } from "../../services/common/app-error";
import { historyService } from "../../services/history/history-service";
import { sourcesName } from "../../utilities/transfers/transfer-words";

export const HISTORY_PAGE_SIZE = 50;

interface HistoryState {
  search: string;
  result: HistoryResult;
  items: HistoryItemDto[];
  total: number;
  loaded: boolean;
  error: AppError | null;
  /** Where the list was, for coming back from a copy's page. */
  scrollTop: number;
  setSearch: (search: string) => void;
  setResult: (result: HistoryResult) => void;
  reload: () => Promise<void>;
  more: () => Promise<void>;
  remove: (item: HistoryItemDto) => Promise<boolean>;
  clear: () => Promise<void>;
  setScrollTop: (scrollTop: number) => void;
}

/** The history list with its search and filter, kept while the user looks at one copy. */
export const useHistoryStore = create<HistoryState>((set, get) => {
  let asked = 0;
  /** Only the answer to the newest question counts. */
  const load = async (page: number) => {
    const mine = ++asked;
    const { search, result } = get();
    try {
      const found = await historyService.list({ page, pageSize: HISTORY_PAGE_SIZE, search: search.trim(), result });
      if (mine !== asked) return;
      const kept = page === 1 ? [] : get().items;
      const known = new Set(kept.map((item) => item.id));
      set({ items: [...kept, ...found.items.filter((item) => !known.has(item.id))], total: found.totalItems, loaded: true, error: null });
    } catch (reason) {
      if (mine === asked) set({ error: toAppError(reason), loaded: true });
    }
  };
  return {
    search: "",
    result: "all",
    items: [],
    total: 0,
    loaded: false,
    error: null,
    scrollTop: 0,
    setSearch: (search) => set({ search, scrollTop: 0 }),
    setResult: (result) => set({ result, scrollTop: 0 }),
    reload: () => load(1),
    // After a removal the pages have moved up by one: ask again for the page that is not full.
    more: () => load(Math.floor(get().items.length / HISTORY_PAGE_SIZE) + 1),
    remove: async (item) => {
      const gone = await historyService.remove(item, sourcesName(item.sources));
      if (gone) set({ items: get().items.filter((other) => other.id !== item.id), total: Math.max(0, get().total - 1) });
      return gone;
    },
    clear: async () => {
      if (await historyService.clear()) await load(1);
    },
    setScrollTop: (scrollTop) => set({ scrollTop }),
  };
});
