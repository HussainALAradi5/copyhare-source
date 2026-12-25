import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow, ProgressBarStatus } from "@tauri-apps/api/window";
import { useEffect } from "react";

/** Shows the progress on the window's taskbar button, so it can be followed while minimized. */
export function useTaskbarProgress(done: number, shown: boolean, moving: boolean) {
  const percent = Math.floor(done * 100);
  useEffect(() => {
    if (!isTauri()) return;
    const status = !shown ? ProgressBarStatus.None : moving ? ProgressBarStatus.Normal : ProgressBarStatus.Paused;
    // Only decoration: the window itself says the same.
    void getCurrentWindow().setProgressBar({ status, progress: percent }).catch(() => undefined);
  }, [percent, shown, moving]);
}
