import { useEffect, useRef, useState, useSyncExternalStore, type FocusEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { DatabaseBackup, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useLaunchBanner } from "@/features/recurring/bannerState";
import { RECURRING_PATH } from "@/features/recurring/LaunchBanner";
import { sinceLastRunQuery } from "@/features/recurring/queries";
import { focusPageTitle } from "@/lib/page-focus";

import { backupStatusQuery } from "./backupStatus";

const SETTINGS_PATH = "/settings";

// "Ocultar aviso" and the one announcement last for this launch: in memory only, never stored.
let hidden = false;
let announced = false;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};
function hideForThisLaunch() {
  hidden = true;
  listeners.forEach((l) => l());
}

/** One notice at a time (MASTER §7.2): the launch banner shows, or may still show. */
function useLaunchBannerComesFirst(path: string) {
  const { dismissed } = useLaunchBanner();
  const since = useQuery(sinceLastRunQuery);
  if (dismissed || path === RECURRING_PATH) return false;
  // A failed read is "no banner".
  return since.isPending || (since.data?.length ?? 0) > 0;
}

/**
 * Says the notice once per launch, when it first appears, and stops once what it says (`subject`)
 * changes: another date is only shown. An open dialog hides
 * the page from screen readers, so the announcement waits until the dialog closes.
 */
function useAnnouncedOnce(shown: boolean, subject: string | null) {
  const region = useRef<HTMLDivElement>(null);
  const [said, setSaid] = useState<string | null>(null);
  useEffect(() => {
    if (!shown || announced) return;
    const announce = () => {
      if (region.current?.closest('[aria-hidden="true"]')) return false;
      announced = true;
      setSaid(subject);
      return true;
    };
    if (announce()) return;
    const uncovered = new MutationObserver(() => announce() && uncovered.disconnect());
    uncovered.observe(document.body, { attributes: true, attributeFilter: ["aria-hidden"], subtree: true });
    return () => uncovered.disconnect();
  }, [shown, subject]);
  useEffect(() => setSaid((s) => (s === subject ? s : null)), [subject]);
  return { region, isSaid: said !== null && said === subject };
}

/** The notice went away while focus was inside: the page title takes it (R11 d). Ajustes places its own. */
function useTitleFocusWhenGone(shown: boolean, path: string) {
  const focusInside = useRef(false);
  useEffect(() => {
    if (shown || !focusInside.current) return;
    focusInside.current = false;
    if (path !== SETTINGS_PATH) focusPageTitle();
  }, [shown, path]);
  return {
    onFocus: () => void (focusInside.current = true),
    onBlur: (e: FocusEvent<HTMLElement>) => {
      // Switching to another app also blurs, but the element stays the focused one (R10).
      if (document.activeElement !== e.target && !e.currentTarget.contains(e.relatedTarget)) focusInside.current = false;
    },
  };
}

/**
 * settings.md "The backup notice" (REQ-910): above the header row of every page but Ajustes while
 * Rust says a backup is due. Information only: it never shows an error and never takes focus.
 */
export function BackupNotice() {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const isHidden = useSyncExternalStore(subscribe, () => hidden);
  const status = useQuery(backupStatusQuery);
  const waits = useLaunchBannerComesFirst(path);
  // A failed read shows no notice: what an earlier one said may no longer be true.
  const due = !isHidden && !status.isError && (status.data?.reminderDue ?? false);
  const shown = due && !waits && path !== SETTINGS_PATH;
  const lastBackup = status.data?.lastBackup;
  const text = lastBackup ? t("backup.notice.old", { date: names.dayInText(lastBackup) }) : t("backup.notice.none");

  const announcement = useAnnouncedOnce(shown, due ? (lastBackup ?? "none") : null);
  const focus = useTitleFocusWhenGone(shown, path);

  return (
    <>
      <div ref={announcement.region} role="status" className="sr-only">
        {announcement.isSaid ? text : ""}
      </div>
      {shown && (
        <div {...focus} className="bg-card flex items-center gap-2 rounded-lg border p-3 text-sm">
          <DatabaseBackup aria-hidden className="text-muted-foreground size-4 shrink-0" />
          <p className="min-w-0 flex-1">{text}</p>
          <Button asChild variant="link" size="sm">
            <Link to={SETTINGS_PATH} search={{ section: "respaldo" }}>
              {t("backup.notice.open")}
            </Link>
          </Button>
          <Button variant="ghost" size="icon" className="size-8" aria-label={t("backup.notice.hide")} onClick={hideAndFocusTitle}>
            <X aria-hidden />
          </Button>
        </div>
      )}
    </>
  );
}

function hideAndFocusTitle() {
  hideForThisLaunch();
  focusPageTitle();
}
