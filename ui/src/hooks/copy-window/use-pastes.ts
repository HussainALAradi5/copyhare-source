import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState } from "react";
import { EVENTS } from "../../config/events";
import type { PasteDto } from "../../interfaces/dtos/shell/shell-dtos";
import { subscribe } from "../../services/common/event-subscriber";
import { shellService } from "../../services/shell/shell-service";

export function closeWindow() {
  if (isTauri()) void getCurrentWindow().close();
}

/** The pastes the window shows, oldest first; `null` until they are loaded. */
export function usePastes() {
  const [ids, setIds] = useState<string[] | null>(null);
  const shown = useRef<string[]>([]);
  useEffect(() => {
    shown.current = ids ?? [];
  }, [ids]);

  useEffect(() => {
    let active = true;
    // The ids grow with time, so sorting them gives the order of the pastes.
    const add = (more: string[]) => active && setIds((all) => [...new Set([...(all ?? []), ...more])].sort());
    const stop = subscribe<PasteDto>(EVENTS.shell.paste, (paste) => add([paste.id]));
    void stop
      .then(() => shellService.listPastes())
      .then(
        (pastes) => add(pastes.map((paste) => paste.id)),
        () => add([]),
      );
    return () => {
      active = false;
      void stop.then((fn) => fn());
    };
  }, []);

  /** Takes one paste away; the window closes with the last one. */
  const leave = useCallback((id: string) => {
    if (shown.current.every((other) => other === id)) return closeWindow();
    void shellService.closePaste(id).catch(() => undefined);
    setIds((all) => all && all.filter((other) => other !== id));
  }, []);

  return { ids, leave };
}
