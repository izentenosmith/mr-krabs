import {
  ArrowLeftRight,
  CalendarDays,
  Coins,
  FileInput,
  FolderTree,
  HandCoins,
  Landmark,
  LayoutDashboard,
  Repeat,
  Table2,
  type LucideIcon,
} from "lucide-react";
import type { LinkProps } from "@tanstack/react-router";

import type { esCL } from "@/i18n/es-CL";

export interface NavItem {
  to: LinkProps["to"];
  /** Key under `shell` in the i18n messages. */
  labelKey: `shell.${keyof (typeof esCL)["shell"]}`;
  icon: LucideIcon;
}

/**
 * Sidebar navigation, in MASTER §5 order. Screens add themselves here with their route
 * (ui-transactions adds "Transacciones").
 */
export const navItems: NavItem[] = [
  { to: "/", labelKey: "shell.dashboard", icon: LayoutDashboard },
  { to: "/transactions", labelKey: "shell.transactions", icon: ArrowLeftRight },
  { to: "/budget", labelKey: "shell.budget", icon: Table2 },
  { to: "/calendar", labelKey: "shell.calendar", icon: CalendarDays },
  { to: "/categories", labelKey: "shell.categories", icon: FolderTree },
  { to: "/import", labelKey: "shell.import", icon: FileInput },
  { to: "/recurring", labelKey: "shell.recurring", icon: Repeat },
  { to: "/net-worth", labelKey: "shell.netWorth", icon: Landmark },
  { to: "/settle-up", labelKey: "shell.settleUp", icon: HandCoins },
  { to: "/rates", labelKey: "shell.rates", icon: Coins },
];
