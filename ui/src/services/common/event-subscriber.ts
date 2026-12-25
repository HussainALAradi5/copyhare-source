import { listen } from "@tauri-apps/api/event";
import type { Envelope } from "../../interfaces/dtos/common/envelope";

/** Listens to a core event (a name from `config/events.ts`), unwrapping the envelope; resolves to unsubscribe. */
export async function subscribe<T>(event: string, handler: (data: T, envelope: Envelope<T>) => void): Promise<() => void> {
  return listen<Envelope<T>>(event, (message) => handler(message.payload.data, message.payload));
}
