import { useTranslation } from "react-i18next";
import type { ImportRowDto } from "@mr-krabs/api-client";

import { controlClass, Field } from "@/components/form/Field";
import { groupAccounts } from "@/features/accounts/groups";
import { usePeople } from "@/features/shell/bootstrap";

import { useFileAccounts } from "../AccountField";
import { Group, Hint, Option } from "./RadioList";
import { sidesOf, type Problems, type RowForm } from "./rowForm";
import type { AnswerWords } from "./words";

/** "Otra cuenta" or "Cuenta que pagó", and the other side when Rust found it in a review. */
export function TransferFields({
  row,
  form,
  problems,
  label,
  accountLabel,
  group,
  currency,
  isWorkbook,
  words,
  set,
}: {
  row: ImportRowDto;
  form: RowForm;
  problems: Problems;
  label: string;
  accountLabel: string;
  group: string;
  currency?: string;
  isWorkbook: boolean;
  words: AnswerWords;
  set: (patch: Partial<RowForm>) => void;
}) {
  const { t } = useTranslation();
  const people = usePeople();
  const { offered } = useFileAccounts(form.accountId, undefined, isWorkbook);
  const live = offered.filter((a) => a.account.currency === currency && a.account.id !== row.accountId);
  const chosen = live.find((a) => a.account.id === form.accountId)?.account;
  const isPartners = !!people && !!chosen?.ownerMemberId && chosen.ownerMemberId !== people.meId;
  const sides = sidesOf(row);
  // A cuota is not a transfer, unless the other side says so.
  const needsSide = sides.length > 0 && !row.options.includes("create");
  const refusal = problems.sideId ?? (needsSide ? problems.accountId : undefined);
  return (
    <>
      {sides.length > 0 && (
        <Group label={label} error={refusal} isScrolled>
          {sides.map((c) => (
            <Option
              key={c.rowId}
              group={group}
              isChosen={form.sideId === c.rowId}
              reason={words.takenBy(c)}
              onChoose={() => set({ sideId: c.rowId, accountId: c.accountId ?? "" })}
            >
              {words.sideOf(c)}
            </Option>
          ))}
        </Group>
      )}
      {!needsSide && (
        <Field label={accountLabel} error={problems.accountId}>
          <select value={chosen?.id ?? ""} onChange={(e) => set({ accountId: e.target.value, sideId: null })} className={controlClass}>
            <option value="">{t("import.review.row.choose")}</option>
            {groupAccounts(live).map((g) => (
              <optgroup key={g.id} label={t(`accounts.group.${g.id}`)}>
                {g.accounts.map((a) => (
                  <option key={a.account.id} value={a.account.id}>
                    {a.account.name}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </Field>
      )}
      {isPartners && <Hint>{t("import.review.row.partner")}</Hint>}
    </>
  );
}
