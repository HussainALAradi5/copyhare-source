import clsx from "clsx";

export interface SkeletonProps {
  /** Size it like the content it stands for, so nothing jumps when it arrives. */
  className?: string;
}

export function Skeleton({ className }: SkeletonProps) {
  return <div className={clsx("shimmer rounded-md", className)} aria-hidden />;
}
