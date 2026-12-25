import { create } from "zustand";

export type Politeness = "polite" | "assertive";

interface AnnouncerState {
  polite: string;
  assertive: string;
}

export const useAnnouncerStore = create<AnnouncerState>(() => ({ polite: "", assertive: "" }));

/** Says `message` in the live region; clearing first makes a repeated message speak again. */
export function announce(message: string, politeness: Politeness = "polite"): void {
  useAnnouncerStore.setState({ [politeness]: "" });
  queueMicrotask(() => useAnnouncerStore.setState({ [politeness]: message }));
}
