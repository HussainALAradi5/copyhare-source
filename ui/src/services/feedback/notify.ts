import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { COMMANDS } from "../../config/commands";
import { announce } from "../../stores/common/announcer-store";
import { UNKNOWN_ERROR_MESSAGE } from "./messages";

export type NotifyKind = "success" | "error" | "info";

export interface ToastAction {
  label: string;
  onClick: () => void;
}

const SUCCESS_MS = 5000;

/** An error whose words send the reader to the log opens it with one press. */
const OPEN_LOG: ToastAction = { label: "Open log folder", onClick: () => void invoke(COMMANDS.settings.openFolder, { folder: "logs" }).catch(() => undefined) };

/** A toast from the bottom right, also announced to screen readers. Errors stay until closed. */
export function notify(kind: NotifyKind, message: string, given?: ToastAction): void {
  const action = given ?? (kind === "error" && message === UNKNOWN_ERROR_MESSAGE ? OPEN_LOG : undefined);
  const options = {
    duration: kind === "error" ? Infinity : SUCCESS_MS,
    action: action ? { label: action.label, onClick: action.onClick } : undefined,
  };
  if (kind === "success") toast.success(message, options);
  else if (kind === "error") toast.error(message, options);
  else toast(message, options);
  announce(message, kind === "error" ? "assertive" : "polite");
}
