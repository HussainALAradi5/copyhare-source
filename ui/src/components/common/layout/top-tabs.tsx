import { motion } from "motion/react";
import { NavLink } from "react-router";
import type { IconName } from "../../../constants/ui/icons";
import { MOTION } from "../../../constants/ui/motion";
import { AppIcon } from "../icon/app-icon";

export interface NavItem {
  to: string;
  label: string;
  icon: IconName;
}

export interface TopTabsProps {
  items: readonly NavItem[];
}

/** The main navigation as tabs along the top; the tomato underline slides to the current page. */
export function TopTabs({ items }: TopTabsProps) {
  return (
    <nav aria-label="Main" className="flex h-full items-end">
      <ul className="flex h-full items-end gap-1">
        {items.map((item) => (
          <li key={item.to} className="h-full">
            <NavLink
              to={item.to}
              end={item.to === "/"}
              title={item.label}
              aria-label={item.label}
              className={({ isActive }) =>
                `relative flex h-full items-center gap-2 rounded-t-[10px] px-2.5 min-[700px]:px-3.5 text-[13px] font-semibold transition-colors duration-[var(--hd-duration-fast)] ${isActive ? "bg-surface text-text" : "text-muted hover:bg-line hover:text-text"}`
              }
            >
              {({ isActive }) => (
                <>
                  <AppIcon name={item.icon} size={16} />
                  {/* In half a screen the icons stand alone; the tooltip names them. */}
                  <span className="hidden min-[1120px]:inline">{item.label}</span>
                  {isActive && (
                    <motion.span layoutId="tab-underline" className="brand-bg absolute inset-x-2 bottom-0 h-[3px] rounded-full" transition={MOTION.spring.gentle} />
                  )}
                </>
              )}
            </NavLink>
          </li>
        ))}
      </ul>
    </nav>
  );
}
