import type { NavItem } from "../components/common/layout/top-tabs";

export const NAV_ITEMS = [
  { to: "/", label: "Desk", icon: "home" },
  { to: "/devices", label: "Devices", icon: "devices" },
  { to: "/browse", label: "Browse", icon: "browse" },
  { to: "/transfers", label: "Transfers", icon: "transfers" },
  { to: "/history", label: "History", icon: "history" },
  { to: "/settings", label: "Settings", icon: "settings" },
] as const satisfies readonly NavItem[];
