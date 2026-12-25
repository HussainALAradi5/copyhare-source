import { AppIcon, type AppIconProps } from "../common/icon/app-icon";

export interface WindowButtonProps {
  icon: AppIconProps["name"];
  /** The accessible name. */
  label: string;
  /** Shown on hover when it differs from the name. */
  title?: string;
  onClick: () => void;
}

/** A small icon button of the copy window. */
export function WindowButton({ icon, label, title = label, onClick }: WindowButtonProps) {
  return (
    <button type="button" aria-label={label} title={title} onClick={onClick} className="grid size-8 shrink-0 place-items-center rounded-md text-muted hover:bg-line hover:text-text">
      <AppIcon name={icon} size={15} />
    </button>
  );
}
