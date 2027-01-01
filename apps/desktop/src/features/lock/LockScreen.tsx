import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import type { LockStatusDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { LockedButton } from "@/components/LockedButton";
import { BrandCard } from "@/features/shell/BrandCard";
import { StartError } from "@/features/shell/StartError";
import { coverPage } from "@/lib/cover";

interface LockScreenProps {
  status: LockStatusDto;
  onUnlock: () => void;
}

/** Takes the place of the whole window while it is mounted (MASTER §5.7). */
export function LockScreen(props: LockScreenProps) {
  const [over] = useState(() => document.createElement("div"));
  useLayoutEffect(() => coverPage(over), [over]);
  const hasNoData = props.status.state === "locked" && props.status.problem === "openFailed";
  return createPortal(hasNoData ? <OpenFailed onRetry={props.onUnlock} /> : <LockCard {...props} />, over);
}

function OpenFailed({ onRetry }: { onRetry: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => button.current?.focus(), []);
  return <StartError code="INTERNAL" buttonRef={button} onRetry={onRetry} />;
}

/** Said in the line's place, and read aloud. */
const NEWS = ["asking", "opening", "cancelled"] as const;
const FAILURES = ["notAnswering", "tooNew", "cannotOpen"] as const;

/** pages/lock.md. Each state says one thing, in the place of the line. */
function LockCard({ status: { state, problem }, onUnlock }: LockScreenProps) {
  const { t } = useTranslation();
  const button = useRef<HTMLButtonElement>(null);
  // Once, when it appears: an answer never moves it (MASTER §7.3 R4).
  useEffect(() => button.current?.focus(), []);

  const said = state === "locked" ? problem : state;
  const news = NEWS.find((n) => n === said);
  const failure = FAILURES.find((f) => f === said);
  return (
    <BrandCard title={t("lock.title")} titleId="lock-title">
      {/* Room for two lines, so the button stays where it is. */}
      <div className="text-muted-foreground mt-1 min-h-10 text-sm">
        {!news && !failure && <p id="lock-line">{t("lock.line")}</p>}
        <div aria-live="polite">{news && <p>{t(`lock.${news}`)}</p>}</div>
        {failure && (
          <ErrorAlert>
            <p>{t(`lock.${failure}`)}</p>
          </ErrorAlert>
        )}
      </div>
      <LockedButton ref={button} className="mt-6 w-full" locked={state !== "locked"} aria-describedby="lock-title lock-line" onClick={onUnlock}>
        {t("lock.unlock")}
      </LockedButton>
    </BrandCard>
  );
}
