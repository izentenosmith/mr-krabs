import { useEffect, useRef, useState } from "react";
import { Outlet } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { ErrorAlert } from "@/components/ErrorAlert";
import { NotAvailable } from "@/components/NotAvailable";
import { OnboardingForm } from "@/features/onboarding/OnboardingForm";
import { bootstrapKey, useBootstrap } from "@/features/shell/bootstrap";
import { StatusScreen } from "@/features/shell/StatusScreen";
import { errorCopyKey, failureState } from "@/lib/api-errors";
import { focusPageTitle } from "@/lib/page-focus";

/**
 * Root: gates the app on `app_bootstrap`. No household → onboarding; otherwise the layout
 * route (sidebar + content) renders through the outlet.
 */
export function RootLayout() {
  return (
    <>
      <BootstrapGate />
      <Toaster />
    </>
  );
}

function BootstrapGate() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const bootstrap = useBootstrap();

  // Once the user has acted here (Comenzar, Reintentar), the screen that takes this one's place
  // takes its focus too, never the body (MASTER §7.3 R11). A plain start moves nothing.
  const hasHousehold = !!bootstrap.data?.household;
  // A re-read that fails keeps what is on screen, and what was typed in it. Only a first read has
  // nothing to keep, as has the one after Comenzar: its last answer, "no household", is out of date.
  const [isOutdated, setIsOutdated] = useState(false);
  const hasFailed = bootstrap.isError && (!bootstrap.data || (isOutdated && !hasHousehold));
  const acted = useRef(false);
  const target = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!acted.current) return;
    if (bootstrap.status === "success") acted.current = false; // answered: a later read is not the user's doing
    if (document.activeElement !== document.body) return;
    if (target.current) target.current.focus();
    else if (hasHousehold) focusPageTitle();
    else document.querySelector<HTMLElement>("main [type=submit]")?.focus(); // the first screen's primary button (R11 c)
  }, [bootstrap.status, bootstrap.error, hasFailed, hasHousehold]); // a quick second failure never shows the loading status

  if (bootstrap.isPending) {
    return (
      <StatusScreen busy>
        <p className="text-muted-foreground text-sm">{t("shell.loading")}</p>
      </StatusScreen>
    );
  }
  if (hasFailed) {
    const failure = failureState(bootstrap.error);
    if (failure.status === "notAvailable") {
      return (
        <StatusScreen>
          <div ref={(el) => void (target.current = el)} tabIndex={-1} className="outline-none">
            <NotAvailable />
          </div>
        </StatusScreen>
      );
    }
    return (
      <StatusScreen>
        <ErrorAlert>
          <p className="font-medium">{t("shell.bootstrapError")}</p>
          <p>{t(errorCopyKey(failure.code))}</p>
        </ErrorAlert>
        <Button
          ref={(el) => void (target.current = el)}
          variant="outline"
          size="sm"
          className="mt-4"
          onClick={() => {
            acted.current = true;
            void bootstrap.refetch().then((read) => read.isSuccess && setIsOutdated(false));
          }}
        >
          {t("shell.retry")}
        </Button>
      </StatusScreen>
    );
  }
  if (!bootstrap.data.household) {
    return (
      <OnboardingForm
        onSubmit={async (input) => {
          await api.household.create(input);
          acted.current = true;
          await qc.invalidateQueries({ queryKey: bootstrapKey });
          setIsOutdated(qc.getQueryState(bootstrapKey)?.status === "error");
        }}
      />
    );
  }
  return <Outlet />;
}
