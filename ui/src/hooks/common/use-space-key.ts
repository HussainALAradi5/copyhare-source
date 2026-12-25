import { useEffect, useRef } from "react";

/** Runs `action` on Space, unless something has the focus that uses Space itself, such as a button. */
export function useSpaceKey(action: (() => void) | undefined) {
  const latest = useRef(action);
  useEffect(() => {
    latest.current = action;
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== " " || event.repeat || !latest.current) return;
      if (event.target instanceof Element && event.target.closest("button, a, input, select, textarea, [role=button], [role=dialog]")) return;
      event.preventDefault();
      latest.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
