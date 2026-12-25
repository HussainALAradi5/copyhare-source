import clsx from "clsx";

export interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  /** The id of the text that explains it. */
  describedBy?: string;
  disabled?: boolean;
  title?: string;
  /** Shows the label in front of the switch in wide windows. */
  wideLabel?: boolean;
}

/** On or off, applied at once. */
export function Switch({ checked, onChange, label, describedBy, disabled, title, wideLabel }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      aria-describedby={describedBy}
      disabled={disabled}
      title={title}
      onClick={() => onChange(!checked)}
      className="flex min-h-8 shrink-0 cursor-pointer items-center gap-2.5 self-center rounded-full px-2 text-[13px] font-medium text-text disabled:cursor-default disabled:opacity-60"
    >
      {wideLabel && <span className="hidden whitespace-nowrap min-[1280px]:inline">{label}</span>}
      <span
        aria-hidden
        data-switch={checked ? "on" : "off"}
        className={clsx(
          "relative h-[22px] w-10 rounded-full border transition-colors duration-[var(--hd-duration-base)]",
          checked ? "border-transparent bg-copy-green" : "border-muted bg-line",
        )}
      >
        <span
          className={clsx(
            "absolute left-[3px] top-1/2 size-4 -translate-y-1/2 rounded-full bg-raised shadow transition-transform duration-[var(--hd-duration-base)]",
            checked && "translate-x-[16px]",
          )}
        />
      </span>
    </button>
  );
}
