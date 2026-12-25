import clsx from "clsx";
import { AppIcon } from "../common/icon/app-icon";

export interface FirstButtonProps {
  name: string;
  first: boolean;
  onFirst: (first: boolean) => void;
}

/** Gives one copy most of the speed; pressed again, all are equal. */
export function FirstButton({ name, first, onFirst }: FirstButtonProps) {
  return (
    <button
      type="button"
      aria-pressed={first}
      aria-label={`${name} goes first`}
      title={first ? "Share the speed equally" : "Go first: gets most of the speed"}
      onClick={() => onFirst(!first)}
      className={clsx("grid size-8 shrink-0 place-items-center rounded-md hover:bg-line", first ? "text-accent" : "text-muted hover:text-text")}
    >
      <AppIcon name="first" size={15} />
    </button>
  );
}
