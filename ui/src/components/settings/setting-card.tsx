import { useId, type ReactNode } from "react";

export interface SettingCardProps {
  title: string;
  children: ReactNode;
  /** Starts closed; its title opens it. */
  closed?: boolean;
}

/** One group of settings. */
export function SettingCard({ title, children, closed = false }: SettingCardProps) {
  const id = useId();
  const heading = "font-display text-[18px] font-bold";
  const rows = <div className="mt-1 divide-y divide-line">{children}</div>;
  return (
    <section aria-labelledby={id} className="sheet rounded-lg px-5 py-4">
      {closed ? (
        <details>
          <summary className="cursor-pointer">
            <h2 id={id} className={`${heading} inline`}>{title}</h2>
          </summary>
          {rows}
        </details>
      ) : (
        <>
          <h2 id={id} className={heading}>{title}</h2>
          {rows}
        </>
      )}
    </section>
  );
}
