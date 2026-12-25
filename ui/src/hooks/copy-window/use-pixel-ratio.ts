import { useSyncExternalStore } from "react";

function subscribe(listener: () => void) {
  // A query holds for one ratio only, so each change needs the next query.
  let media: MediaQueryList;
  const watch = () => {
    media = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    media.addEventListener("change", changed, { once: true });
  };
  const changed = () => {
    listener();
    watch();
  };
  watch();
  return () => media.removeEventListener("change", changed);
}

/** Screen pixels for one pixel of the page: the screen's scale, Windows' text size, and the text size chosen here. */
export const usePixelRatio = () => useSyncExternalStore(subscribe, () => window.devicePixelRatio);
