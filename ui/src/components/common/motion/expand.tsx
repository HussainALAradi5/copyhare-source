import { AnimatePresence, motion } from "motion/react";
import type { ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export interface ExpandProps {
  open: boolean;
  children: ReactNode;
  id?: string;
}

/** Shows and hides content: fades and settles 4 px, while neighbours move with layout animation. */
export function Expand({ open, children, id }: ExpandProps) {
  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          id={id}
          layout
          initial={{ opacity: 0, y: -4 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={{ duration: MOTION.duration.base, ease: MOTION.ease.standard }}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
