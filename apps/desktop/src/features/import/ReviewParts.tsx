import type { ReactNode, Ref, RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Info, MoreHorizontal } from "lucide-react";

import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { ConfirmDialog } from "@/features/recurring/ConfirmDialog";

import { useLockedWhileRunning, useRunningImport } from "./ImportProvider";

// What the pages of an open review share.

/** "Más acciones". */
export function ReviewMenu({ button, children }: { button: Ref<HTMLButtonElement>; children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button ref={button} variant="ghost" size="icon" aria-label={t("import.review.more")}>
          <MoreHorizontal aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">{children}</DropdownMenuContent>
    </DropdownMenu>
  );
}

/** Reachable while an import runs, so its reason can be read (MASTER "Disabled with a reason"). */
export function LockedItem({ destructive, onSelect, children }: { destructive?: boolean; onSelect: () => void; children: ReactNode }) {
  const lock = useLockedWhileRunning();
  return (
    <DropdownMenuItem
      variant={destructive ? "destructive" : "default"}
      aria-disabled={lock.locked || undefined}
      aria-describedby={lock["aria-describedby"]}
      className="aria-disabled:opacity-50"
      onSelect={(e) => (lock.locked ? e.preventDefault() : onSelect())}
    >
      {children}
    </DropdownMenuItem>
  );
}

/** The file chosen again was this review's. */
export function AlreadyOpenNote({ batchId }: { batchId: string }) {
  const { t } = useTranslation();
  const { alreadyOpen } = useRunningImport();
  if (alreadyOpen?.batchId !== batchId) return null;
  return (
    <div role="status" className="text-muted-foreground flex items-start gap-2 text-sm">
      <Info aria-hidden className="mt-0.5 size-4 shrink-0" />
      <p>
        <span>{t("import.alreadyOpen")}</span> {alreadyOpen.hasSheets && <span>{t("import.alreadyOpenSheets")}</span>}
      </p>
    </div>
  );
}

/** "Descartar…" of the page it is on; cancelled, focus goes back to its menu. */
export function DiscardReview({ discard, hasEnded, menu, onClose }: { discard: () => Promise<void>; hasEnded: RefObject<boolean>; menu: RefObject<HTMLButtonElement | null>; onClose: () => void }) {
  const { t } = useTranslation();
  const lock = useLockedWhileRunning();
  return (
    <ConfirmDialog
      title={t("import.discard.title")}
      body={t("import.discard.body")}
      cancelLabel={t("import.cancel")}
      submitLabel={t("import.discard.submit")}
      destructive
      lock={lock}
      onCancel={onClose}
      onConfirm={async () => {
        await discard();
        onClose();
      }}
      onCloseAutoFocus={(e) => {
        e.preventDefault();
        if (!hasEnded.current) menu.current?.focus();
      }}
    />
  );
}
