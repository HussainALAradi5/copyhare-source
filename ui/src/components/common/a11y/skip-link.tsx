export interface SkipLinkProps {
  targetId: string;
}

/** The first Tab stop: jumps past the title bar and tabs to the page. */
export function SkipLink({ targetId }: SkipLinkProps) {
  return (
    <a
      href={`#${targetId}`}
      className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-12 focus:z-50 focus:rounded-md focus:bg-raised focus:px-4 focus:py-2 focus:text-text focus:shadow-card"
    >
      Skip to content
    </a>
  );
}
