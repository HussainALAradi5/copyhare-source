import { useId, type ReactNode } from "react";

export interface Choice<T extends string | number> {
  value: T;
  label: string;
  /** Shown above the label, such as an example. */
  picture?: ReactNode;
}

export interface ChoicesProps<T extends string | number> {
  label: string;
  /** The id of the text that explains them. */
  describedBy?: string;
  choices: readonly Choice<T>[];
  value: T;
  onChange: (value: T) => void;
}

/** A few choices side by side. They are radio buttons, so the arrows change the choice and Tab leaves. */
export function Choices<T extends string | number>({ label, describedBy, choices, value, onChange }: ChoicesProps<T>) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} aria-describedby={describedBy} className="flex flex-wrap gap-1.5">
      {choices.map((choice) => (
        <label
          key={choice.value}
          className="hd-choice relative flex min-h-8 cursor-pointer flex-col items-center justify-center gap-2 rounded-[17px] border border-line px-3.5 text-[13px] font-semibold text-muted hover:text-text has-checked:border-accent has-checked:bg-accent/10 has-checked:text-accent"
        >
          <input
            type="radio"
            name={name}
            value={choice.value}
            checked={choice.value === value}
            onChange={() => onChange(choice.value)}
            className="absolute inset-0 cursor-pointer opacity-0"
          />
          {choice.picture}
          {choice.label}
        </label>
      ))}
    </div>
  );
}
