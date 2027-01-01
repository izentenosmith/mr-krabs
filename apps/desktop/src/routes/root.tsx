import { useEffect, useRef, useState } from "react";
import { Outlet } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@mr-krabs/api-client";

import { NotAvailable } from "@/components/NotAvailable";
import { LockGate } from "@/features/lock/LockGate";
import { OnboardingForm } from "@/features/onboarding/OnboardingForm";
import { bootstrapKey, useBootstrap } from "@/features/shell/bootstrap";
import { StartError } from "@/features/shell/StartError";
import { StatusScreen } from "@/features/shell/StatusScreen";
import { failureState } from "@/lib/api-errors";
import { wasPageCovered } from "@/lib/cover";
import { focusPageTitle } from "@/lib/page-focus";

/**
 * Root: the app behind its lock, gated on `app_bootstrap`. No household → onboarding; otherwise the layout
 * route (sidebar + content) renders through the outlet.
 */
export function RootLayout() {
  return (
    <LockGate>
      <BootstrapGate />
    </LockGate>
  );
}

function BootstrapGate() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const bootstrap = useBootstrap();

  // Once the user has acted here (Comenzar, Reintentar) or on the lock screen, the screen that takes this one's place
  // takes its focus too, never the body (MASTER §7.3 R11). A plain start moves nothing.
  const hasHousehold = !!bootstrap.data?.household;
  // A re-read that fails keeps what is on screen, and what was typed in it. Only a first read has
  // nothing to keep, as has the one after Comenzar: its last answer, "no household", is out of date.
  const [isOutdated, setIsOutdated] = useState(false);
  const hasFailed = bootstrap.isError && (!bootstrap.data || (isOutdated && !hasHousehold));
  const acted = useRef(wasPageCovered());
  const target = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!acted.current) return;
    if (bootstrap.status === "success") acted.current = false; // answered: a later read is not the user's doing
    // The first screen leaves it on the title, which a start error has too; there, "Reintentar" takes it.
    const focused = document.activeElement;
    if (focused !== document.body && !focused?.matches("main h1")) return;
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
      <StartError
        code={failure.code}
        buttonRef={(el) => void (target.current = el)}
        onRetry={() => {
          acted.current = true;
          void bootstrap.refetch().then((read) => read.isSuccess && setIsOutdated(false));
        }}
      />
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
