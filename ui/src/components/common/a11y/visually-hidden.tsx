import type { ReactNode } from "react";

export interface VisuallyHiddenProps {
  children: ReactNode;
}

/** Read by screen readers, invisible on screen. */
export function VisuallyHidden({ children }: VisuallyHiddenProps) {
  return <span className="sr-only">{children}</span>;
}
