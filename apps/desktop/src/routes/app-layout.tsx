import { useEffect, useRef } from "react";
import { Link, Outlet, useRouterState } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Settings } from "lucide-react";

import { AccountsSidebarContainer } from "@/features/accounts/AccountsSidebarContainer";
import { ImportProvider } from "@/features/import/ImportProvider";
import { LaunchBanner } from "@/features/recurring/LaunchBanner";
import { BackupNotice } from "@/features/settings/BackupNotice";
import { LensSwitcher } from "@/features/lens/LensSwitcher";
import { LanguageToggle } from "@/features/shell/LanguageToggle";
import { useNewTxKey } from "@/features/shell/newTx";
import { SkipLink } from "@/features/shell/SkipLink";
import { useNewDayRefetch } from "@/lib/civilDay";
import { useUndoKey } from "@/lib/undoToast";
import { cn } from "@/lib/utils";
import { useIsGridPage } from "@/routes/grid-page";
import { navItems } from "@/routes/nav";

/** App shell: 240px sidebar (brand, nav, accounts) and the content outlet (MASTER §5). */
export function AppLayout() {
  const { t } = useTranslation();
  useUndoKey();
  useNewTxKey();
  useNewDayRefetch();
  // A grid page is bounded to the window: its grid region scrolls inside itself, the window
  // doesn't (MASTER §5, DEC-48). Other pages keep window scroll.
  const gridPage = useIsGridPage();
  // R13 (MASTER §7.3, DEC-115): navigation that unmounted the focused element (a link or
  // button in the content, Back, Forward) lands on the new page's title, never on the body.
  // Focus that survived (a sidebar link) stays where it is.
  const main = useRef<HTMLElement>(null);
  const path = useRouterState({ select: (s) => s.location.pathname });
  const shown = useRef(path);
  useEffect(() => {
    if (shown.current === path) return; // the first page: nothing was focused
    shown.current = path;
    const box = main.current;
    if (!box) return;
    // Done once focus survived or moved, or the page rendered its title (which takes focus
    // when it is focusable, `tabindex=-1`).
    const land = () => {
      const active = document.activeElement;
      if (active && active !== document.body && active.isConnected) return true;
      const title = box.querySelector<HTMLElement>('h1[tabindex="-1"]');
      title?.focus();
      return !!title || !!box.querySelector("h1");
    };
    // After the new page has rendered; a page still loading renders its title later.
    let observer: MutationObserver | undefined;
    const timer = setTimeout(() => {
      if (land()) return;
      observer = new MutationObserver(() => land() && observer?.disconnect());
      observer.observe(box, { childList: true, subtree: true });
    }, 0);
    return () => {
      clearTimeout(timer);
      observer?.disconnect();
    };
  }, [path]);
  return (
    <div className={cn("bg-background text-foreground flex", gridPage ? "h-screen overflow-hidden" : "min-h-screen")}>
      <SkipLink />
      {/* As tall as the window and always in it, whatever scrolls (MASTER §5, §5.1). */}
      <aside className="bg-muted sticky top-0 z-20 flex h-screen w-60 shrink-0 flex-col border-r p-3">
        <div className="mb-6 flex items-center gap-2 px-2 pt-1">
          <img src="/favicon.png" alt="" className="size-5" />
          <span className="text-sm font-semibold">{t("shell.brand")}</span>
        </div>
        {/* MASTER §5.1: the lens, under the brand and above the nav. */}
        <LensSwitcher />
        {/* The menu and the accounts scroll as one block (Design/DEC-1036). `relative`: the hidden
            (`sr-only`, absolute) texts scroll with it instead of making the window taller. The
            padding keeps focus rings whole and the rest spacing at 24px. */}
        <div
          className="relative -mx-3 flex min-h-0 flex-1 scroll-py-2 flex-col gap-6 overflow-y-auto px-3 py-6"
          // The browser leaves a control with no width at rest (a row's edit button) half under the
          // footer. Keyboard focus only: on a press the control would move from under the pointer.
          // Not for a dialog opened from here, whose focus also bubbles to this element in React.
          onFocus={(e) => {
            if (e.currentTarget.contains(e.target) && e.target.matches(":focus-visible")) e.target.scrollIntoView({ block: "nearest" });
          }}
        >
          <nav aria-label={t("shell.nav")}>
            <ul className="flex flex-col gap-0.5">
              {navItems.map((item) => (
                <li key={item.labelKey}>
                  <Link
                    to={item.to}
                    className="hover:bg-accent flex h-8 items-center gap-2 rounded-md border-l-[3px] px-2 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-focus-ring"
                    activeProps={{ className: "bg-accent border-brand font-medium" }}
                    inactiveProps={{ className: "border-transparent" }}
                    // "/" (Resumen) is a prefix of every path: it is current only on itself.
                    activeOptions={{ exact: item.to === "/" }}
                  >
                    <item.icon className="size-4" aria-hidden />
                    {t(item.labelKey)}
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
          <AccountsSidebarContainer />
        </div>
        {/* MASTER §5.4: Ajustes is a ghost icon button on the footer line, before the language toggle. */}
        <div className="flex items-center justify-end gap-1">
          <Link
            to="/settings"
            aria-label={t("shell.settings")}
            title={t("shell.settings")}
            className="hover:bg-accent inline-flex size-8 items-center justify-center rounded-md outline-none focus-visible:ring-[3px] focus-visible:ring-focus-ring"
            // One text colour per state: two on one element would let CSS order decide.
            activeProps={{ className: "bg-accent text-foreground" }}
            inactiveProps={{ className: "text-muted-foreground" }}
          >
            <Settings aria-hidden className="size-4" />
          </Link>
          <LanguageToggle />
        </div>
      </aside>
      <main
        id="main"
        ref={main}
        data-layout={gridPage ? "grid-page" : "page"}
        // `overflow-auto`, not hidden: in a window smaller than the page needs (Tauri allows
        // 1024×700) the content scrolls here instead of being clipped. The window never scrolls.
        className={cn("flex min-w-0 flex-1 flex-col gap-6 p-8", gridPage && "min-h-0 overflow-auto")}
      >
        {/* Above every page's header row; Recurrentes hides it (pages/recurring.md). */}
        <LaunchBanner />
        {/* After it, one at a time (MASTER §7.2); Ajustes has its own date (pages/settings.md). */}
        <BackupNotice />
        {/* Above the pages: an import goes on wherever the user goes (pages/importar.md). */}
        <ImportProvider>
          <Outlet />
        </ImportProvider>
      </main>
    </div>
  );
}
