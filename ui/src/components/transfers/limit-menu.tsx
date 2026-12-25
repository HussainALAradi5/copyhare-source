import clsx from "clsx";
import type { KeyboardEvent } from "react";
import { SPEED_LIMITS } from "../../constants/transfers/speed-limits";
import { limitWords } from "../../utilities/transfers/speed-words";
import { AppIcon } from "../common/icon/app-icon";

export interface LimitMenuProps {
  name: string;
  /** Bytes per second; 0 for no limit. */
  limit: number;
  onLimit: (limit: number) => void;
}

function openOnEnter(event: KeyboardEvent<HTMLSelectElement>) {
  if (event.key !== "Enter") return;
  event.preventDefault();
  event.currentTarget.showPicker?.();
}

/** The speed limit of one copy. A plain select under the icon, so its list may be larger than the small copy window. */
export function LimitMenu({ name, limit, onLimit }: LimitMenuProps) {
  const choices = SPEED_LIMITS.includes(limit) ? SPEED_LIMITS : [...SPEED_LIMITS, limit];
  return (
    <span
      title={`Speed limit: ${limitWords(limit)}`}
      className={clsx(
        "relative grid size-8 shrink-0 place-items-center rounded-md hover:bg-line has-focus-visible:outline-2 has-focus-visible:outline-accent",
        limit > 0 ? "text-accent" : "text-muted hover:text-text",
      )}
    >
      <AppIcon name="limit" size={15} />
      <select
        aria-label={`Speed limit of ${name}`}
        value={limit}
        onChange={(event) => onLimit(Number(event.target.value))}
        onKeyDown={openOnEnter}
        className="absolute inset-0 cursor-pointer bg-surface text-[13px] text-text opacity-0"
      >
        {choices.map((choice) => (
          <option key={choice} value={choice}>{limitWords(choice)}</option>
        ))}
      </select>
    </span>
  );
}
