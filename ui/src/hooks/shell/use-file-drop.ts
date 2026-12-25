import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";

export interface FileDrag {
  /** Empty when text or a link is dragged. */
  paths: string[];
  /** Id of the `data-drop-target` under the pointer. */
  over: string | null;
}

function targetAt(position: { x: number; y: number }): string | null {
  const scale = window.devicePixelRatio || 1;
  const element = document.elementFromPoint(position.x / scale, position.y / scale);
  return element?.closest<HTMLElement>("[data-drop-target]")?.dataset.dropTarget ?? null;
}

/** Files dragged from Explorer over the window; `onDrop` gets the target's id, or null for anywhere else. */
export function useFileDrop(onDrop: (paths: string[], target: string | null) => void): FileDrag | null {
  const [drag, setDrag] = useState<FileDrag | null>(null);
  const drop = useRef(onDrop);
  useEffect(() => {
    drop.current = onDrop;
  });
  useEffect(() => {
    if (!isTauri()) return;
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      // A question on screen comes first.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return setDrag(null);
      if (payload.type === "enter") setDrag({ paths: payload.paths, over: targetAt(payload.position) });
      else if (payload.type === "over") {
        const over = targetAt(payload.position);
        setDrag((now) => (now && now.over !== over ? { ...now, over } : now));
      } else {
        setDrag(null);
        if (payload.type === "drop" && payload.paths.length > 0) drop.current(payload.paths, targetAt(payload.position));
      }
    });
    return () => void stop.then((fn) => fn());
  }, []);
  return drag;
}
