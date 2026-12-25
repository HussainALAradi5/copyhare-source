import { motion } from "motion/react";
import type { ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export interface FadeProps {
  children: ReactNode;
  delay?: number;
  className?: string;
}

export function Fade({ children, delay = 0, className }: FadeProps) {
  return (
    <motion.div
      className={className}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: MOTION.duration.base, ease: MOTION.ease.standard, delay }}
    >
      {children}
    </motion.div>
  );
}
