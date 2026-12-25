/** Every core event name. Each payload is the envelope `{ type, at, data }`. */
export const EVENTS = {
  devices: { changed: "devices://changed", adbStatus: "devices://adb-status" },
  transfers: { progress: "transfers://progress", status: "transfers://status", queue: "transfers://queue" },
  updates: { state: "updates://state", progress: "updates://progress" },
  shell: {
    explorerPaste: "shell://explorer-paste",
    paste: "shell://paste",
    openRequest: "shell://open-request",
    /** From the window code: its payload is the transfer id, without an envelope. */
    openTransfer: "shell://open-transfer",
  },
} as const;
