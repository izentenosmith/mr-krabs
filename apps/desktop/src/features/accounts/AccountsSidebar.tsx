import { useId, useLayoutEffect, useRef, useState } from "react";
import { ArchiveIcon, InboxIcon, PencilIcon, PlusIcon, UserIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import type { AccountSummaryDto, MemberDto, View } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { ErrorAlert } from "@/components/ErrorAlert";
import { MemberDot, memberInitials } from "@/components/MemberDot";
import { NotAvailable } from "@/components/NotAvailable";
import { errorCopyKey } from "@/lib/api-errors";
import { focusPageTitle } from "@/lib/page-focus";
import { cn } from "@/lib/utils";

import { groupAccounts, type AccountGroupId } from "./groups";

export type SidebarState =
  | { status: "loading" }
  | { status: "ready"; accounts: AccountSummaryDto[] }
  | { status: "notAvailable" }
  | { status: "error"; code: string };

export interface AccountsSidebarProps {
  state: SidebarState;
  showArchived: boolean;
  onToggleArchived: () => void;
  onCreate: () => void;
  onEdit: (id: string) => void;
  onRetry: () => void;
  /** The household's members: with two, a personal row shows its owner's mark (MASTER §5.1). */
  members?: MemberDto[];
  /**
   * The lens the shown rows belong to. The list keeps its rows through a lens switch until the
   * new lens answers (MASTER §5.1, an R9 exception); when that answer removes the row holding
   * focus, focus moves to the page title.
   */
  shownView?: View;
}

/** Accounts section of the sidebar (MASTER §5.1). Shows `balance.display` as received. */
export function AccountsSidebar({
  state,
  showArchived,
  onToggleArchived,
  onCreate,
  onEdit,
  onRetry,
  members = [],
  shownView,
}: AccountsSidebarProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const section = useRef<HTMLElement>(null);
  // Whether focus is in the list; a removed element moves focus to the body without a target.
  const focusInside = useRef(false);
  const lastView = useRef(shownView);
  useLayoutEffect(() => {
    if (lastView.current === shownView) return;
    lastView.current = shownView;
    if (focusInside.current && !section.current?.contains(document.activeElement)) {
      focusInside.current = false;
      focusPageTitle({ preventScroll: true });
    }
  }, [shownView]);
  const initials = members.length === 2 ? memberInitials(members) : undefined;
  const ownerOf = (id: string): Owner | undefined => {
    const member = members.find((m) => m.id === id);
    return member && initials ? { member, initial: initials.get(id)! } : undefined;
  };

  return (
    <section
      ref={section}
      aria-labelledby={titleId}
      aria-busy={state.status === "loading" || undefined}
      className="flex flex-col gap-2"
      onFocus={() => (focusInside.current = true)}
      onBlur={(e) => {
        if (e.relatedTarget) {
          if (!section.current?.contains(e.relatedTarget)) focusInside.current = false;
          return;
        }
        // To no element: a click on the page's background leaves the row in place (focus left the
        // sidebar); a row the new lens removed is gone by then (focus is still the sidebar's).
        const left = e.target;
        queueMicrotask(() => {
          if (left.isConnected) focusInside.current = false;
        });
      }}
    >
      <div className="flex items-center justify-between px-2">
        <h2 id={titleId} className="text-muted-foreground text-xs font-medium">
          {t("accounts.title")}
        </h2>
        <Button variant="ghost" size="icon" className="size-7" aria-label={t("accounts.new")} onClick={onCreate}>
          <PlusIcon />
        </Button>
      </div>

      {state.status === "loading" && <p className="text-muted-foreground px-2 text-sm">{t("shell.loading")}</p>}
      {state.status === "notAvailable" && <NotAvailable className="px-2" />}
      {state.status === "error" && (
        <div className="flex flex-col items-start gap-2 px-2">
          <ErrorAlert>
            <p>{t(errorCopyKey(state.code))}</p>
          </ErrorAlert>
          <Button variant="ghost" size="sm" onClick={onRetry}>
            {t("shell.retry")}
          </Button>
        </div>
      )}
      {state.status === "ready" && state.accounts.length === 0 && (
        <div className="text-muted-foreground flex flex-col items-start gap-2 px-2 text-sm">
          <p className="flex items-center gap-2">
            <InboxIcon className="size-4" aria-hidden />
            {t("accounts.empty")}
          </p>
          <Button variant="outline" size="sm" onClick={onCreate}>
            {t("accounts.new")}
          </Button>
        </div>
      )}
      {state.status === "ready" &&
        groupAccounts(state.accounts).map((group) => (
          <AccountGroup
            key={group.id}
            id={group.id}
            accounts={group.accounts}
            pageOf={(id) => cardPageOf(id, state.accounts)}
            ownerOf={ownerOf}
            onEdit={onEdit}
          />
        ))}

      <Button
        variant="ghost"
        size="sm"
        className="text-muted-foreground self-start"
        aria-pressed={showArchived}
        onClick={onToggleArchived}
      >
        {showArchived ? t("accounts.hideArchived") : t("accounts.showArchived")}
      </Button>
    </section>
  );
}

/**
 * The card page a credit card's row opens (cards.md Layout): its own, or for a linked USD
 * section its CLP card's. `undefined` for an account that is not a card.
 */
function cardPageOf(id: string, accounts: AccountSummaryDto[]) {
  const account = accounts.find((s) => s.account.id === id)?.account;
  if (account?.kind !== "credit_card") return undefined;
  return accounts.find((s) => s.account.linkedAccountId === id)?.account.id ?? id;
}

function AccountGroup({
  id,
  accounts,
  pageOf,
  ownerOf,
  onEdit,
}: {
  id: AccountGroupId;
  accounts: AccountSummaryDto[];
  pageOf: (id: string) => string | undefined;
  ownerOf: (memberId: string) => Owner | undefined;
  onEdit: (id: string) => void;
}) {
  const { t } = useTranslation();
  const captionId = useId();
  return (
    <div role="group" aria-labelledby={captionId} className="flex flex-col">
      <p id={captionId} className="text-muted-foreground px-2 py-1 text-xs">
        {t(`accounts.group.${id}`)}
      </p>
      <ul>
        {accounts.map(({ account, balance }) => (
          <AccountRow
            key={account.id}
            account={account}
            balance={balance}
            page={pageOf(account.id)}
            ownerOf={ownerOf}
            onEdit={onEdit}
          />
        ))}
      </ul>
    </div>
  );
}

/**
 * One account row (MASTER §5.1). A name that does not fit truncates with "…" and shows in full
 * in a tooltip on row hover and on focus of the row's controls (DEC-247).
 */
function AccountRow({
  account,
  balance,
  page,
  ownerOf,
  onEdit,
}: AccountSummaryDto & {
  page: string | undefined;
  ownerOf: (memberId: string) => Owner | undefined;
  onEdit: (id: string) => void;
}) {
  const { t } = useTranslation();
  const nameRef = useRef<HTMLElement | null>(null);
  const setName = (el: HTMLElement | null) => {
    nameRef.current = el;
  };
  const [hint, setHint] = useState({ hover: false, focus: false, truncated: false });
  // Measured when the row is entered or takes focus: a name only shows in full when it is cut.
  const fits = () => {
    const el = nameRef.current;
    return !el || el.scrollWidth <= el.clientWidth;
  };
  const showFull = (hint.hover || hint.focus) && hint.truncated;
  return (
    <li
      className="group hover:bg-accent flex h-8 items-center gap-2 rounded-md px-2"
      onMouseEnter={() => setHint((h) => ({ ...h, hover: true, truncated: !fits() }))}
      onMouseLeave={() => setHint((h) => ({ ...h, hover: false }))}
      onFocus={() => setHint((h) => ({ ...h, focus: true, truncated: !fits() }))}
      onKeyDown={(e) => {
        if (e.key === "Escape") setHint((h) => ({ ...h, hover: false, focus: false }));
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setHint((h) => ({ ...h, focus: false }));
      }}
    >
      <span className={cn("flex min-w-0 flex-1 items-center gap-1.5 text-sm", account.isArchived && "text-muted-foreground")}>
        {/* Driven by the row alone: Radix's own trigger closes (leaving the name for the balance)
            would hide it while the row is still hovered. */}
        <Tooltip open={showFull}>
          <TooltipTrigger asChild>
            {page ? (
              <Link
                ref={setName}
                to="/cards/$accountId"
                params={{ accountId: page }}
                className="focus-visible:ring-ring/50 truncate rounded-sm outline-none hover:underline focus-visible:ring-[3px]"
              >
                {account.name}
              </Link>
            ) : (
              <span ref={setName} className="truncate">
                {account.name}
              </span>
            )}
          </TooltipTrigger>
          {/* Above the name: to its right it would cover the row's balance (DEC-247). */}
          <TooltipContent side="top" align="start">
            {account.name}
          </TooltipContent>
        </Tooltip>
        {account.scope === "personal" && account.ownerMemberId && (
          <OwnerMark owner={ownerOf(account.ownerMemberId)} />
        )}
        {account.scope === "personal" && (
          <span className="text-scope-personal shrink-0">
            <UserIcon className="size-3.5" aria-hidden />
            <span className="sr-only">{t("accounts.personal")}</span>
          </span>
        )}
        {account.isArchived && (
          <span className="shrink-0">
            <ArchiveIcon className="size-3.5" aria-hidden />
            <span className="sr-only">{t("accounts.archived")}</span>
          </span>
        )}
      </span>
      {/* An amount never truncates (DEC-247): the name gives way. */}
      <span className="shrink-0 text-sm whitespace-nowrap tabular-nums">{balance.display}</span>
      {/* Core creates and names "Por cobrar": it is never edited by hand (DEC-201 Q5). */}
      {account.systemRole !== "receivable" && (
        <Button
          variant="ghost"
          size="icon"
          // No width until the row is hovered or holds focus, still a Tab stop (DEC-250):
          // the name gets that space.
          className="h-6 w-0 overflow-hidden opacity-0 group-focus-within:w-6 group-focus-within:opacity-100 group-hover:w-6 group-hover:opacity-100 focus-visible:opacity-100"
          aria-label={t("accounts.edit", { name: account.name })}
          onClick={() => onEdit(account.id)}
        >
          <PencilIcon />
        </Button>
      )}
    </li>
  );
}

interface Owner {
  member: MemberDto;
  initial: string;
}

/**
 * A personal row's owner (MASTER §5.1): the dot, the initial as text, and "de {nombre}" for
 * assistive tech, so identity is never colour alone (§2). Only with two members.
 */
function OwnerMark({ owner }: { owner: Owner | undefined }) {
  const { t } = useTranslation();
  if (!owner) return null;
  return (
    <span className="flex shrink-0 items-center gap-1">
      <MemberDot color={owner.member.color} />
      <span aria-hidden className="text-muted-foreground text-xs font-medium">
        {owner.initial}
      </span>
      <span className="sr-only">{t("accounts.ownedBy", { name: owner.member.displayName })}</span>
    </span>
  );
}
