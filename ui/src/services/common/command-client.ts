import { invoke } from "@tauri-apps/api/core";
import { toAppError } from "./app-error";

/** Calls a core command (a name from `config/commands.ts`); returns its DTO or throws an `AppError`. */
export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (reason) {
    throw toAppError(reason);
  }
}
