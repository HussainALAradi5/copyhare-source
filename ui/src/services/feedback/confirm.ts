import { create } from "zustand";

export interface ConfirmOptions {
  title: string;
  /** Names the item: "Delete 12 files from AYN Thor?" */
  message: string;
  confirmLabel: string;
  /** The way out; "Cancel" unless that word could mean the action itself. */
  cancelLabel?: string;
  danger?: boolean;
}

interface ConfirmState {
  request: (ConfirmOptions & { resolve: (ok: boolean) => void }) | null;
  answer: (ok: boolean) => void;
}

export const useConfirmStore = create<ConfirmState>((set, get) => ({
  request: null,
  answer: (ok) => {
    get().request?.resolve(ok);
    set({ request: null });
  },
}));

/** Opens the confirm dialog (Cancel focused first); resolves true only when the user confirms. */
export function confirm(options: ConfirmOptions): Promise<boolean> {
  useConfirmStore.getState().request?.resolve(false);
  return new Promise((resolve) => useConfirmStore.setState({ request: { ...options, resolve } }));
}
