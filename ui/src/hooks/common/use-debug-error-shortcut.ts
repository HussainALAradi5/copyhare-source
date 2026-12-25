import { useEffect } from "react";
import { appService } from "../../services/common/app-service";
import { toAppError } from "../../services/common/app-error";
import { messageFor, notify } from "../../services/feedback";

/** Development builds only: Ctrl+Shift+E makes the core fail with DATABASE_ERROR and shows its message,
 *  checking the error path from Rust to the toast end to end. */
export function useDebugErrorShortcut(): void {
  useEffect(() => {
    if (!import.meta.env.DEV) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.shiftKey && event.key.toLowerCase() === "e") {
        event.preventDefault();
        appService.debugFail("DATABASE_ERROR").catch((reason: unknown) => notify("error", messageFor(toAppError(reason))));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
