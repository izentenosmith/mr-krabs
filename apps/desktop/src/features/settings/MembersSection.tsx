import { useId, useLayoutEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { api, type MemberColor, type MemberDto, type MemberUpdateInput } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { bootstrapKey, useBootstrap, usePeople } from "@/features/shell/bootstrap";

import { MemberDialog } from "./MemberDialog";
import { colorOf, MemberDot } from "@/components/MemberDot";

type Open = { mode: "add" } | { mode: "edit"; member: MemberDto };
/** Where focus lands when the dialog closes (settings.md Focus). */
type Landing = { to: "opener" } | { to: "title" } | { to: "member"; id: string };

/**
 * Ajustes → Hogar → Miembros (settings.md "M3: Hogar — miembros", DEC-200 Q1): the
 * household's two members, me first. The partner is added here, with no Mac linked yet;
 * names and colours are edited here; there is no delete in M3. Members come from
 * `app_bootstrap`, refetched after each write; nothing is painted before Rust answers.
 */
export function MembersSection() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const labelId = useId();
  const boot = useBootstrap();
  const [open, setOpen] = useState<Open | null>(null);
  const landing = useRef<Landing>({ to: "opener" });
  const addButton = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);

  // Me first, then the partner, whatever order the household stores (MASTER §5.1).
  const people = usePeople();
  const members = people?.members ?? boot.data?.members ?? [];
  const meId = boot.data?.me?.id;
  const editButton = (id: string) => list.current?.querySelector<HTMLElement>(`[data-member-id="${CSS.escape(id)}"]`);

  // The member just added: focus moves to its "Editar" once the list shows it (a failed
  // refetch never shows it, so focus stays on the opener). If the user moved focus
  // meanwhile, nothing moves (MASTER R10): only from the opener, the closing dialog or
  // nowhere (the opener goes in the render that shows the row).
  const arriving = useRef<string | null>(null);
  useLayoutEffect(() => {
    const id = arriving.current;
    const target = id ? editButton(id) : null;
    if (!target) return;
    arriving.current = null;
    const at = document.activeElement;
    const resting = !at || at === document.body || at === addButton.current || !!at.closest('[role="dialog"]');
    if (resting) target.focus();
  });

  const show = (next: Open) => {
    landing.current = { to: "opener" };
    setOpen(next);
  };
  const saved = (next: Landing) => {
    landing.current = next;
    setOpen(null);
    void qc.invalidateQueries({ queryKey: bootstrapKey });
  };

  const submit = async (target: Open, values: { displayName: string; color: MemberColor }) => {
    if (target.mode === "add") {
      const added = await api.member.add(values);
      // settings.md Focus (DEC-219): focus rests on "Agregar miembro" while the members refetch;
      // it goes with the new row's arrival, and focus moves to that row's "Editar".
      arriving.current = added.id;
      return saved({ to: "member", id: added.id });
    }
    const { member } = target;
    // Only what changed (an omitted field is left unchanged).
    const input: MemberUpdateInput = { id: member.id };
    if (values.displayName !== member.displayName) input.displayName = values.displayName;
    if (values.color !== colorOf(member)) input.color = values.color;
    // Nothing changed: nothing to send (ledger F31).
    if (input.displayName === undefined && input.color === undefined) return saved({ to: "member", id: member.id });
    const answer = await api.member.update(input);
    saved({ to: "member", id: answer.id });
  };

  const onCloseAutoFocus = (e: Event) => {
    if (!open) return;
    e.preventDefault();
    const to = landing.current;
    if (to.to === "title") return focusPageTitle();
    if (to.to === "member") {
      // An added member's row may not be listed yet: until it is, focus rests on the opener.
      const target = editButton(to.id) ?? (open.mode === "add" ? addButton.current : null);
      return target?.isConnected ? target.focus() : focusPageTitle();
    }
    // Cancel: back to the opener (R11 b).
    const opener = open.mode === "add" ? addButton.current : editButton(open.member.id);
    if (opener?.isConnected) opener.focus();
    else focusPageTitle();
  };

  return (
    <div className="flex flex-col gap-2">
      <p id={labelId} className="text-sm font-medium">
        {t("members.title")}
      </p>
      <ul ref={list} aria-labelledby={labelId} className="flex flex-col gap-1">
        {members.map((member) => (
          <li key={member.id} {...CUT_ROW} className="flex h-8 items-center gap-2">
            <MemberDot color={member.color} />
            <CutText className="text-sm">{member.displayName}</CutText>
            <span className="text-muted-foreground shrink-0 text-xs">
              {member.id === meId ? t("members.me") : t("members.noDevice")}
            </span>
            <Button
              variant="outline"
              size="sm"
              className="ml-auto"
              data-member-id={member.id}
              aria-label={t("members.editName", { name: member.displayName })}
              onClick={() => show({ mode: "edit", member })}
            >
              {t("members.edit")}
            </Button>
          </li>
        ))}
      </ul>
      {/* Only while there is one member: two is the household (DEC-200 Q1). */}
      {members.length === 1 && (
        <Button ref={addButton} variant="outline" size="sm" className="self-start" onClick={() => show({ mode: "add" })}>
          <Plus aria-hidden />
          {t("members.add")}
        </Button>
      )}
      {open && (
        <MemberDialog
          member={open.mode === "edit" ? open.member : null}
          other={members.find((m) => (open.mode === "edit" ? m.id !== open.member.id : m.id === meId)) ?? null}
          onOpenChange={(isOpen) => isOpen || setOpen(null)}
          onSubmit={(values) => submit(open, values)}
          onHouseholdFull={() => {
            // Another window or a sync added the partner: the members refetch behind the
            // dialog, "Agregar miembro" goes, and every close lands on the title (R11 d).
            landing.current = { to: "title" };
            void qc.invalidateQueries({ queryKey: bootstrapKey });
          }}
          onCloseAutoFocus={onCloseAutoFocus}
        />
      )}
    </div>
  );
}
