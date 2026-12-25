import { motion, useReducedMotion } from "motion/react";
import type { ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export type SlideFrom = "up" | "down" | "left" | "right";

export interface SlideProps {
  children: ReactNode;
  from?: SlideFrom;
  delay?: number;
  className?: string;
}

const OFFSETS: Record<SlideFrom, { x?: number; y?: number }> = {
  up: { y: MOTION.distance.slide },
  down: { y: -MOTION.distance.slide },
  left: { x: -MOTION.distance.slide },
  right: { x: MOTION.distance.slide },
};

/** Slides in a short way while fading; only fades when motion is reduced. */
export function Slide({ children, from = "up", delay = 0, className }: SlideProps) {
  const reduce = useReducedMotion();
  const offset = reduce ? {} : OFFSETS[from];
  return (
    <motion.div
      className={className}
      initial={{ opacity: 0, ...offset }}
      animate={{ opacity: 1, x: 0, y: 0 }}
      exit={{ opacity: 0, ...offset }}
      transition={{ duration: MOTION.duration.slow, ease: MOTION.ease.enter, delay }}
    >
      {children}
    </motion.div>
  );
}
