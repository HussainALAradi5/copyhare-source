import { motion, useReducedMotion } from "motion/react";
import type { ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export interface PageTransitionProps {
  /** Changes with the page, starting the transition. */
  pageKey: string;
  /** 1 forward, -1 back: the slide follows the navigation direction. */
  direction: 1 | -1;
  children: ReactNode;
}

/**
 * The new page fades in with a 16 px slide in the navigation direction; only a fade when motion is
 * reduced. No exit animation: the routes inside already show the new page, so waiting for an exit
 * would fade out the page the user is going to.
 */
export function PageTransition({ pageKey, direction, children }: PageTransitionProps) {
  const reduce = useReducedMotion();
  return (
    <motion.div
      key={pageKey}
      className="h-full"
      initial={{ opacity: 0, x: reduce ? 0 : MOTION.distance.page * direction }}
      animate={{ opacity: 1, x: 0 }}
      transition={{ duration: MOTION.duration.page / 2, ease: MOTION.ease.enter }}
    >
      {children}
    </motion.div>
  );
}
