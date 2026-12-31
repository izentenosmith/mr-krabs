import { useId, useLayoutEffect, useRef } from "react";
import { ArchiveIcon, InboxIcon, PencilIcon, PlusIcon, UserIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useLinkProps } from "@tanstack/react-router";
import type { AccountSummaryDto, MemberDto, View } from "@mr-krabs/api-client";

import { RetryButton } from "@/components/RetryButton";
import { Button } from "@/components/ui/button";
import { CUT_ROW, CutText } from "@/components/CutText";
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
  /** With the button pressed: the page returns focus to it. */
  onCreate: (opener: HTMLElement) => void;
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

  // The rows it shows push it down, and Chromium alone follows it: it stays in view while it has focus.
  const archivedButton = useRef<HTMLButtonElement>(null);
  const count = state.status === "ready" ? state.accounts.length : 0;
  useLayoutEffect(() => {
    const button = archivedButton.current;
    if (button && button === document.activeElement) button.scrollIntoView?.({ block: "nearest" });
  }, [count, showArchived]);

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
        <Button variant="ghost" size="icon" className="size-7" aria-label={t("accounts.new")} data-account-new onClick={(e) => onCreate(e.currentTarget)}>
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
          <RetryButton size="sm" focusTitle onClick={onRetry} />
        </div>
      )}
      {state.status === "ready" && state.accounts.length === 0 && (
        <div className="text-muted-foreground flex flex-col items-start gap-2 px-2 text-sm">
          <p className="flex items-center gap-2">
            <InboxIcon className="size-4" aria-hidden />
            {t("accounts.empty")}
          </p>
          <Button variant="outline" size="sm" onClick={(e) => onCreate(e.currentTarget)}>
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
        ref={archivedButton}
        className="text-muted-foreground self-start"
        onClick={onToggleArchived}
      >
        {showArchived ? t("accounts.hideArchived") : t("accounts.showArchived")}
      </Button>
    </section>
  );
}

/**
 * The card page a credit card's row opens (cards.md Layout): its own, or for a linked USD
 * section its CLP card's, unless that card is archived and has no page (X-119). `undefined` for an account that is not a card.
 */
function cardPageOf(id: string, accounts: AccountSummaryDto[]) {
  const account = accounts.find((s) => s.account.id === id)?.account;
  if (account?.kind !== "credit_card") return undefined;
  return accounts.find((s) => s.account.linkedAccountId === id && !s.account.isArchived)?.account.id ?? id;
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
 * in a tooltip on row hover and on focus of the row's controls (DEC-247, `CutText`).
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
  return (
    <li
      {...CUT_ROW}
      // §5's active style while its link is the current page; the marker's room is always kept.
      className="group hover:bg-accent has-[[aria-current=page]]:bg-accent has-[[aria-current=page]]:border-brand flex h-8 items-center gap-2 rounded-md border-l-[3px] border-transparent pr-2 pl-[5px] has-[[aria-current=page]]:font-medium"
    >
      <span className={cn("flex min-w-0 flex-1 items-center gap-1.5 text-sm", account.isArchived && "text-muted-foreground")}>
        {page ? (
          <CardLink page={page} own={page === account.id} name={account.name} />
        ) : (
          <CutText>{account.name}</CutText>
        )}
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
          // No width, nor the row's gap, until the row is hovered or holds focus, still a Tab stop
          // (DEC-250): the name gets that space and every balance ends at the same edge.
          className="-ml-2 h-6 w-0 overflow-hidden opacity-0 group-focus-within:ml-0 group-focus-within:w-6 group-focus-within:opacity-100 group-hover:ml-0 group-hover:w-6 group-hover:opacity-100 focus-visible:opacity-100"
          aria-label={t("accounts.edit", { name: account.name })}
          data-account-edit={account.id}
          onClick={() => onEdit(account.id)}
        >
          <PencilIcon />
        </Button>
      )}
    </li>
  );
}

/**
 * A card's name, a link to its page. The router marks every link to the open page as current; a
 * linked USD section's opens its CLP card's page (not its `own`), so it never is (MASTER §5.1).
 */
function CardLink({ page, own, name }: { page: string; own: boolean; name: string }) {
  const link = useLinkProps({ to: "/cards/$accountId", params: { accountId: page } });
  return (
    <a
      {...link}
      aria-current={own ? link["aria-current"] : undefined}
      className="focus-visible:ring-focus-ring min-w-0 rounded-sm outline-none hover:underline focus-visible:underline focus-visible:ring-[3px]"
    >
      <CutText className="block">{name}</CutText>
    </a>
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
