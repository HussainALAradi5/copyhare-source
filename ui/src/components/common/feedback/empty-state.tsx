import type { ReactNode } from "react";
import { Slide } from "../motion/slide";

export interface EmptyStateProps {
  title: string;
  text: string;
  /** An illustration or the emblem. */
  art?: ReactNode;
  /** One next action. */
  action?: ReactNode;
}

/** Nothing here yet: one sentence and the next step. */
export function EmptyState({ title, text, art, action }: EmptyStateProps) {
  return (
    <Slide className="flex flex-col items-center gap-3 px-6 py-10 text-center">
      {art}
      <h2 className="font-display text-[28px] font-bold leading-tight">{title}</h2>
      <p className="max-w-md text-muted">{text}</p>
      {action && <div className="mt-2">{action}</div>}
    </Slide>
  );
}
