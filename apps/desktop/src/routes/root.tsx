import { useEffect, useRef } from "react";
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
  // takes its focus too, never the body (MASTER §7.3 R11 d). A plain start moves nothing.
  const acted = useRef(false);
  const retry = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!acted.current || document.activeElement !== document.body) return;
    if (retry.current) retry.current.focus();
    else focusPageTitle();
  }, [bootstrap.status]);

  if (bootstrap.isPending) {
    return (
      <StatusScreen busy>
        <p className="text-muted-foreground text-sm">{t("shell.loading")}</p>
      </StatusScreen>
    );
  }
  if (bootstrap.isError) {
    const failure = failureState(bootstrap.error);
    if (failure.status === "notAvailable") {
      return (
        <StatusScreen>
          <NotAvailable />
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
          ref={retry}
          variant="outline"
          size="sm"
          className="mt-4"
          onClick={() => {
            acted.current = true;
            void bootstrap.refetch();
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
        }}
      />
    );
  }
  return <Outlet />;
}
