import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ReactNode } from "react";
import emblem from "../../assets/emblem.svg";
import { closeWindow } from "../../hooks/copy-window/use-pastes";
import { WindowButton } from "./window-button";

function minimizeWindow() {
  if (isTauri()) void getCurrentWindow().minimize();
}

export interface WindowHeaderProps {
  /** The heading. */
  children: ReactNode;
  /** Something is still copying: closing only hides it. */
  running: boolean;
  /** Before the heading, instead of the emblem. */
  start?: ReactNode;
  /** Between the heading and Minimize. */
  tools?: ReactNode;
  /** Between Minimize and Close. */
  extra?: ReactNode;
}

/** The copy window's top line; dragging it moves the window. */
export function WindowHeader({ children, running, start, tools, extra }: WindowHeaderProps) {
  return (
    <header data-tauri-drag-region className="flex h-10 shrink-0 items-center gap-2.5">
      {start ?? <img src={emblem} alt="" className="pointer-events-none size-5" />}
      <h1 data-tauri-drag-region className="min-w-0 flex-1 truncate text-[14px] font-medium">{children}</h1>
      {tools}
      <WindowButton icon="minimize" label="Minimize" onClick={minimizeWindow} />
      {extra}
      <WindowButton icon="close" label={running ? "Hide. The copy goes on" : "Close"} title={running ? "Hide (the copy goes on)" : "Close"} onClick={closeWindow} />
    </header>
  );
}
