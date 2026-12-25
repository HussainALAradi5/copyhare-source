import { AppIcon } from "../icon/app-icon";
import { Button } from "../button/button";

export interface ErrorStateProps {
  message: string;
  onRetry?: () => void;
  retrying?: boolean;
}

/** A failed load, said plainly, with Retry. */
export function ErrorState({ message, onRetry, retrying = false }: ErrorStateProps) {
  return (
    <div role="alert" className="sheet flex items-start gap-3 rounded-lg p-4">
      <AppIcon name="error" className="mt-0.5 shrink-0 text-error" />
      <p className="flex-1">{message}</p>
      {onRetry && (
        <Button onClick={onRetry} working={retrying}>
          <AppIcon name="retry" size={16} />
          Retry
        </Button>
      )}
    </div>
  );
}
