import { motion, useReducedMotion } from "motion/react";
import type { TransferMode } from "../../interfaces/enums/transfers/transfer-enums";
import { AppIcon } from "../common/icon/app-icon";

export interface WaitingForDeviceCardProps {
  device: string;
  mode: TransferMode;
  /** Still plugged in, but it does not answer. */
  silent?: boolean;
}

/** The device went away: the copy waits and continues by itself when it is back. */
export function WaitingForDeviceCard({ device, mode, silent = false }: WaitingForDeviceCardProps) {
  const reduced = useReducedMotion();
  return (
    <div role="status" className="flex items-center gap-4 rounded-lg border border-warning/40 p-4">
      <motion.span
        className="grid size-12 place-items-center rounded-full bg-[color-mix(in_srgb,var(--hd-warning)_20%,transparent)] text-warning"
        animate={reduced ? undefined : { scale: [1, 1.08, 1] }}
        transition={{ duration: 2, repeat: Infinity, ease: "easeInOut" }}
      >
        <AppIcon name="plug" size={22} />
      </motion.span>
      <div>
        <p className="font-medium">{silent ? `${device} does not answer.` : `Waiting for ${device}.`}</p>
        <p className="text-[13px] text-muted">
          {silent ? "If it stays like this, unplug it and plug it back in" : "Plug it back in"}; the {mode === "move" ? "move" : "copy"} continues by itself.
          {mode === "move" ? " Originals not yet checked stay where they are." : ""}
        </p>
      </div>
    </div>
  );
}
