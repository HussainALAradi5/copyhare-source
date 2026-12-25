import { ICONS, type IconName } from "../../../constants/ui/icons";

export interface AppIconProps {
  name: IconName;
  /** Give a label only when the icon stands alone (an icon-only button names itself instead). */
  label?: string;
  size?: number;
  className?: string;
}

/** The one icon component: line icons at 1.6 px, hidden from screen readers unless labelled. */
export function AppIcon({ name, label, size = 18, className }: AppIconProps) {
  const Icon = ICONS[name];
  return (
    <Icon
      size={size}
      strokeWidth={1.6}
      className={className}
      aria-hidden={label ? undefined : true}
      aria-label={label}
      role={label ? "img" : undefined}
      focusable={false}
    />
  );
}
