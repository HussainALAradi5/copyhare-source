import { motion, useReducedMotion } from "motion/react";
import { Children, type ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export interface StaggerListProps {
  children: ReactNode;
  className?: string;
  /** "list" for rows read in order; "none" for a grid of cards. */
  role?: "list" | "none";
}

/** Rows rise 12 px, 30 ms apart; only the first ten wait their turn. */
export function StaggerList({ children, className, role = "list" }: StaggerListProps) {
  const reduce = useReducedMotion();
  return (
    <div className={className} role={role}>
      {Children.map(children, (child, index) => (
        <motion.div
          role={role === "list" ? "listitem" : undefined}
          initial={{ opacity: 0, y: reduce ? 0 : MOTION.distance.slide }}
          animate={{ opacity: 1, y: 0 }}
          transition={{
            duration: MOTION.duration.slow,
            ease: MOTION.ease.enter,
            delay: Math.min(index, MOTION.staggerLimit) * MOTION.stagger.list,
          }}
        >
          {child}
        </motion.div>
      ))}
    </div>
  );
}
