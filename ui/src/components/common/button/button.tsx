import { motion } from "motion/react";
import clsx from "clsx";
import type { ReactNode } from "react";
import { MOTION } from "../../../constants/ui/motion";

export type ButtonVariant = "primary" | "solid" | "secondary" | "ghost" | "danger";

export interface ButtonProps {
  children: ReactNode;
  onClick?: () => void;
  variant?: ButtonVariant;
  /** Keeps the width and shows a spinner in place of the label. */
  working?: boolean;
  disabled?: boolean;
  /** For icon-only buttons. */
  label?: string;
  /** The id of words that say more, such as why it is off. */
  describedBy?: string;
  type?: "button" | "submit";
  className?: string;
  autoFocus?: boolean;
}

const VARIANTS: Record<ButtonVariant, string> = {
  primary: "brand-bg carbon relative border-0 [--hd-copy-tint:var(--hd-copy-yellow)]",
  solid: "bg-accent text-ground border-0 forced-colors:border",
  secondary: "sheet text-text",
  ghost: "bg-transparent text-muted hover:text-text border border-transparent",
  danger: "bg-error text-ground border-0 forced-colors:border",
};

/** The one button: lifts 2 px on hover, presses to 0.97, primary in tomato with its carbon copy behind, solid in plain blue. */
export function Button({
  children,
  onClick,
  variant = "secondary",
  working = false,
  disabled = false,
  label,
  describedBy,
  type = "button",
  className,
  autoFocus,
}: ButtonProps) {
  const inactive = disabled || working;
  return (
    <motion.button
      type={type}
      onClick={onClick}
      disabled={inactive}
      aria-busy={working || undefined}
      aria-label={label}
      aria-describedby={describedBy}
      autoFocus={autoFocus}
      whileHover={inactive ? undefined : { y: -MOTION.distance.lift }}
      whileTap={inactive ? undefined : { scale: 0.97 }}
      transition={MOTION.spring.press}
      className={clsx(
        "relative inline-flex h-10 min-w-10 cursor-pointer items-center justify-center gap-2 rounded-full px-[18px] text-[13px] font-semibold",
        "disabled:cursor-not-allowed disabled:opacity-50",
        VARIANTS[variant],
        className,
      )}
    >
      <span className={clsx("inline-flex items-center gap-2", working && "invisible")}>{children}</span>
      {working && (
        <span className="absolute inset-0 grid place-items-center" aria-hidden>
          <span className="size-4 animate-spin rounded-full border-2 border-current border-t-transparent" />
        </span>
      )}
    </motion.button>
  );
}
