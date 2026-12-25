import { useId, type ReactNode } from "react";

export interface SettingRowProps {
  label: string;
  help?: string;
  /** The control; it gets the id of the help text when there is one. */
  children: (helpId: string | undefined) => ReactNode;
}

/** What a setting does, and its control; the control goes under the words when there is no room beside them. */
export function SettingRow({ label, help, children }: SettingRowProps) {
  const id = useId();
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-3">
      <div className="min-w-[220px] flex-1">
        <p className="font-medium">{label}</p>
        {help && <p id={id} className="mt-0.5 text-[13px] text-muted">{help}</p>}
      </div>
      <div className="max-w-full">{children(help ? id : undefined)}</div>
    </div>
  );
}
