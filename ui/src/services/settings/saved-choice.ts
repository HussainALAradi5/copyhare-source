import { useSyncExternalStore } from "react";

/** One choice about how CopyHare looks, kept in local storage, which both windows share. */
export interface SavedChoice<T extends string> {
  readonly key: string;
  readonly standard: T;
  get: () => T;
  set: (value: T) => void;
  /** Back to the standard value. */
  clear: () => void;
  /** Called on every change, also one made in the other window; returns the way to stop. */
  subscribe: (listener: () => void) => () => void;
  use: () => T;
}

/** Anything saved that is not in `allowed` counts as `standard`. */
export function savedChoice<T extends string>(key: string, allowed: readonly T[], standard: T): SavedChoice<T> {
  const listeners = new Set<() => void>();
  // Only when storage cannot be used: the change lasts until CopyHare is closed.
  let unsaved: T | null = null;

  const get = (): T => {
    if (unsaved !== null) return unsaved;
    try {
      const saved = window.localStorage.getItem(key);
      return allowed.find((value) => value === saved) ?? standard;
    } catch {
      return standard;
    }
  };
  const save = (write: () => void, value: T) => {
    try {
      write();
      unsaved = null;
    } catch {
      unsaved = value;
    }
    listeners.forEach((listener) => listener());
  };
  const subscribe = (listener: () => void) => {
    const elsewhere = (event: StorageEvent) => (event.key === key || event.key === null) && listener();
    listeners.add(listener);
    window.addEventListener("storage", elsewhere);
    return () => {
      listeners.delete(listener);
      window.removeEventListener("storage", elsewhere);
    };
  };
  return {
    key,
    standard,
    get,
    set: (value) => save(() => window.localStorage.setItem(key, value), value),
    clear: () => save(() => window.localStorage.removeItem(key), standard),
    subscribe,
    // A stable hook: the functions it uses never change.
    use: () => useSyncExternalStore(subscribe, get, () => standard),
  };
}
