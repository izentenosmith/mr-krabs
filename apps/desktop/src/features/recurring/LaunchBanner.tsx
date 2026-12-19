import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Repeat, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { focusPageTitle, requestTitleFocusOnArrival } from "@/lib/page-focus";

import { launchBanner, useLaunchBanner } from "./bannerState";
import { sinceLastRunQuery } from "./queries";

export const RECURRING_PATH = "/recurring";

/**
 * pages/recurring.md "Launch banner": once per launch, above the header row of every page but
 * Recurrentes, while `recurring_since_last_run` has pending occurrences. Information only: it
 * never shows an error or NOT_IMPLEMENTED, and never takes focus.
 */
export function LaunchBanner() {
  const { t } = useTranslation();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const { dismissed, announced } = useLaunchBanner();
  const since = useQuery(sinceLastRunQuery);
  const count = since.data?.length ?? 0;
  const shown = !dismissed && path !== RECURRING_PATH && count > 0;
  const text = t("recurring.banner.text", { count });
  // The status region is filled once, when the banner first appears in a launch.
  const [announcement, setAnnouncement] = useState("");
  useEffect(() => {
    if (shown && !announced) {
      setAnnouncement(text);
      launchBanner.markAnnounced();
    }
  }, [shown, announced, text]);
  // The count reaching 0 while focus is in the banner: the page title takes it (R11 d).
  const box = useRef<HTMLDivElement>(null);
  const focusInside = useRef(false);
  useEffect(() => {
    if (!shown && focusInside.current) {
      focusInside.current = false;
      focusPageTitle();
    }
  }, [shown]);

  return (
    <>
      <div role="status" className="sr-only">
        {announcement}
      </div>
      {shown && (
        <div
          ref={box}
          onFocus={() => (focusInside.current = true)}
          onBlur={(e) => {
            if (!box.current?.contains(e.relatedTarget as Node | null)) focusInside.current = false;
          }}
          className="bg-card flex items-center gap-2 rounded-lg border p-3 text-sm"
        >
          <Repeat aria-hidden className="text-muted-foreground size-4 shrink-0" />
          <p className="min-w-0 flex-1">{text}</p>
          <Button asChild variant="link" size="sm">
            <Link to={RECURRING_PATH} onClick={(e) => requestTitleFocusOnArrival(e)}>
              {t("recurring.banner.review")}
            </Link>
          </Button>
          <Button
            variant="ghost"
            size="icon"
            className="size-8"
            aria-label={t("recurring.banner.hide")}
            onClick={() => {
              focusInside.current = false;
              launchBanner.dismiss();
              focusPageTitle();
            }}
          >
            <X aria-hidden />
          </Button>
        </div>
      )}
    </>
  );
}
