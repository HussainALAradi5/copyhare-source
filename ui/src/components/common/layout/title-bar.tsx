import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { setTheme, useTheme, type Theme } from "../../../services/theme/theme-service";
import { setBackgroundMotion, useBackgroundMotion } from "../../../services/theme/background-service";
import type { IconName } from "../../../constants/ui/icons";
import emblem from "../../../assets/emblem.svg";
import { ReplaceCopySwitch } from "../../shell/replace-copy-switch";
import { AppIcon } from "../icon/app-icon";
import { TopTabs, type NavItem } from "./top-tabs";

const OTHER: Record<Theme, Theme> = { light: "dark", dark: "light" };
const THEME_ICON: Record<Theme, IconName> = { light: "themeLight", dark: "themeDark" };

function WindowButton({ icon, label, onClick, danger }: { icon: IconName; label: string; onClick: () => void; danger?: boolean }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={`grid w-11 place-items-center text-muted transition-colors duration-[var(--hd-duration-fast)] hover:text-text ${danger ? "hover:bg-error hover:text-ground" : "hover:bg-line"}`}
    >
      <AppIcon name={icon} size={15} />
    </button>
  );
}

export interface TitleBarProps {
  nav: readonly NavItem[];
}

/** The custom title bar: brand, the main tabs, theme switch, window buttons; drag the empty space to move. */
export function TitleBar({ nav }: TitleBarProps) {
  const theme = useTheme();
  const background = useBackgroundMotion();
  const inApp = isTauri();
  const window = inApp ? getCurrentWindow() : null;
  return (
    <header data-tauri-drag-region className="relative z-20 flex h-[52px] shrink-0 items-stretch gap-2 border-b border-line bg-ground pl-3 min-[700px]:gap-4 min-[700px]:pl-5">
      <div data-tauri-drag-region className="flex shrink-0 items-center gap-2.5">
        <img src={emblem} alt="" className="pointer-events-none size-7" />
        <span data-tauri-drag-region className="hidden font-display text-[16px] font-bold min-[820px]:inline">
          CopyHare
        </span>
      </div>
      <TopTabs items={nav} />
      <div data-tauri-drag-region className="flex-1" />
      {/* A narrow window (or large text) keeps the pages and the window buttons; Settings has the rest. */}
      <div className="hidden shrink-0 items-center gap-4 min-[700px]:flex">
        <ReplaceCopySwitch />
        <div className="flex">
          <button
            type="button"
            onClick={() => setBackgroundMotion(background === "moving" ? "still" : "moving")}
            aria-label={background === "moving" ? "Background: moving. Make it still" : "Background: still. Make it move"}
            aria-pressed={background === "still"}
            title={background === "moving" ? "Make the background still" : "Make the background move"}
            className="grid w-11 place-items-center self-center rounded-md py-2 text-muted hover:text-text"
          >
            <AppIcon name={background === "moving" ? "backgroundStill" : "backgroundMoving"} size={15} />
          </button>
          <button
            type="button"
            onClick={() => setTheme(OTHER[theme])}
            aria-label={`Theme: ${theme}. Switch to ${OTHER[theme]}`}
            title={`Switch to ${OTHER[theme]}`}
            className="mr-1 grid w-11 place-items-center self-center rounded-md py-2 text-muted hover:text-text"
          >
            <AppIcon name={THEME_ICON[theme]} size={15} />
          </button>
        </div>
      </div>
      <div className="flex shrink-0">
        {window && (
          <>
            <WindowButton icon="minimize" label="Minimize" onClick={() => void window.minimize()} />
            <WindowButton icon="maximize" label="Maximize or restore" onClick={() => void window.toggleMaximize()} />
            <WindowButton icon="close" label="Close" onClick={() => void window.close()} danger />
          </>
        )}
      </div>
    </header>
  );
}
