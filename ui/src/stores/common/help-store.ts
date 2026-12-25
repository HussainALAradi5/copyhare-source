import { create } from "zustand";

/** Whether the list of keyboard shortcuts is open. */
export const useHelpStore = create<{ open: boolean; show: () => void; hide: () => void }>((set) => ({
  open: false,
  show: () => set({ open: true }),
  hide: () => set({ open: false }),
}));
