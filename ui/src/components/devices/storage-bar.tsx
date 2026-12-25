import { motion, useReducedMotion } from "motion/react";
import type { StorageRootDto } from "../../interfaces/dtos/devices/device-dto";
import { MOTION } from "../../constants/ui/motion";
import { formatBytes } from "../../utilities/common/format-bytes";

/** One storage area: its numbers in text, and a used-space bar in the device's colour that fills once
 *  (still with reduced motion). */
export function StorageBar({ root, compact = false }: { root: StorageRootDto; compact?: boolean }) {
  const reduce = useReducedMotion();
  const used = root.totalBytes > 0 ? Math.min(1, (root.totalBytes - root.freeBytes) / root.totalBytes) : 0;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3 text-[12px]">
        {!compact && <span className="font-medium text-text">{root.label}</span>}
        <span className="text-muted">
          {formatBytes(root.freeBytes)} free of {formatBytes(root.totalBytes)}
          {root.isRestricted && " · read-only"}
        </span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-line" aria-hidden>
        <motion.div
          className="h-full rounded-full bg-[var(--hd-copy-tint,var(--hd-brand-fill))]"
          initial={{ width: reduce ? `${used * 100}%` : 0 }}
          animate={{ width: `${used * 100}%` }}
          transition={{ duration: MOTION.duration.slow * 2, ease: MOTION.ease.enter }}
        />
      </div>
    </div>
  );
}
