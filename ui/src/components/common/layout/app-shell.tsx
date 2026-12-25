import { useState, type ReactNode } from "react";
import { useLocation } from "react-router";
import { PaperFall } from "../background/paper-fall";
import { LiveAnnouncer } from "../a11y/live-announcer";
import { SkipLink } from "../a11y/skip-link";
import { ConfirmDialog } from "../feedback/confirm-dialog";
import { ToastHost } from "../feedback/toast-host";
import { PageTransition } from "../motion/page-transition";
import { StatusBar, type StatusBarProps } from "./status-bar";
import { TitleBar } from "./title-bar";
import type { NavItem } from "./top-tabs";

export interface AppShellProps {
  nav: readonly NavItem[];
  status: StatusBarProps;
  /** A line between the title bar and the page. */
  notice?: ReactNode;
  children: ReactNode;
}

const MAIN_ID = "main";

/** Pages that use the whole window width (the two-pane browser); the rest keep a reading width. */
const WIDE_PAGES = ["/browse"];

/** Title bar with the main tabs, page area with transitions, status bar, Paper Fall, and feedback hosts. */
export function AppShell({ nav, status, notice, children }: AppShellProps) {
  const { pathname } = useLocation();
  const order = nav.findIndex((item) => item.to === pathname || (item.to !== "/" && pathname.startsWith(item.to)));
  // Remember the last page's position to slide the way the user moved (state updated during render,
  // the React pattern for values derived from a change).
  const [last, setLast] = useState({ order, direction: 1 as 1 | -1 });
  if (last.order !== order) setLast({ order, direction: order >= last.order ? 1 : -1 });
  const direction = last.order !== order ? (order >= last.order ? 1 : -1) : last.direction;

  return (
    <div className="flex h-full flex-col">
      <SkipLink targetId={MAIN_ID} />
      <PaperFall />
      <TitleBar nav={nav} />
      {notice}
      <main id={MAIN_ID} tabIndex={-1} className={`min-h-0 flex-1 overflow-y-auto outline-none ${WIDE_PAGES.includes(pathname) ? "px-6 py-5" : "px-12 py-9"}`}>
        <div className={WIDE_PAGES.includes(pathname) ? "mx-auto max-w-[1760px]" : "mx-auto max-w-[1180px]"}>
          <PageTransition pageKey={pathname} direction={direction}>
            {children}
          </PageTransition>
        </div>
      </main>
      <StatusBar {...status} />
      <LiveAnnouncer />
      <ToastHost />
      <ConfirmDialog />
    </div>
  );
}
